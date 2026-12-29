//! Scene and cell launching, adapted from bramble-apps/echoes-pro-studio (GPL-3.0-only).

use crate::engine_sync::{region_notes, EngineSync};
use crate::i18n::{tr, trf};
use crate::model::{Project, Region, TrackKind};
use crate::theme;
use egui::{pos2, vec2, Align2, FontId, Rect, Sense, Ui};
use prowave_engine::{Command, ControlEvent, LiveCell, LiveCellStatus, MAX_TRACKS};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

pub(crate) const SCENES: usize = 8;
const INITIAL_SCENES: usize = 4;

#[derive(Clone)]
pub(crate) struct Cells {
    id: u64,
    regions: [Option<Arc<Region>>; SCENES],
}

impl Default for Cells {
    fn default() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            regions: Default::default(),
        }
    }
}

impl Cells {
    pub(crate) fn id(&self) -> u64 {
        self.id
    }
    pub(crate) fn get(&self, scene: u8) -> Option<&Arc<Region>> {
        self.regions.get(usize::from(scene))?.as_ref()
    }
    pub(crate) fn put(&mut self, scene: u8, region: Option<Arc<Region>>) {
        self.regions[usize::from(scene)] = region;
    }
    pub(crate) fn iter(&self) -> impl Iterator<Item = (u8, &Arc<Region>)> {
        self.regions
            .iter()
            .enumerate()
            .filter_map(|(i, r)| Some((i as u8, r.as_ref()?)))
    }
}

fn supported(kind: TrackKind) -> bool {
    matches!(
        kind,
        TrackKind::Audio | TrackKind::Instrument | TrackKind::Drummer | TrackKind::ExternalMidi
    )
}

#[derive(Clone)]
struct Source {
    scene: u8,
    region: Arc<Region>,
}

impl Source {
    fn unchanged(&self, p: &Project, track: usize) -> bool {
        p.tracks
            .get(track)
            .and_then(|t| t.live_cells.get(self.scene))
            .is_some_and(|r| Arc::ptr_eq(r, &self.region))
    }
}

#[derive(Clone)]
struct Request {
    track: usize,
    source: Option<Source>,
    ticket: u64,
    quantize: bool,
}

struct Ready {
    request: Request,
    cell: Option<LiveCell>,
}

struct Job {
    recv: mpsc::Receiver<Result<Vec<Ready>, String>>,
    requests: Vec<Request>,
    cancel: Arc<AtomicBool>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

enum Action {
    Cell(usize, Option<u8>),
    Scene(Option<u8>),
}

#[derive(Default)]
pub(crate) struct Grid {
    actions: Vec<Action>,
    cuts: BTreeSet<usize>,
    jobs: Vec<Job>,
    ready: VecDeque<Ready>,
    latest: BTreeMap<usize, Request>,
    submitted: BTreeMap<(usize, u8), Source>,
    states: Vec<LiveCellStatus>,
    owners: Vec<u64>,
    ticket: u64,
    was_playing: bool,
}

impl Grid {
    pub(crate) fn launch_for_capture(
        &self,
        p: &Project,
        sync: &mut EngineSync,
        scene: u8,
    ) -> Result<(), String> {
        let mut budget = u64::from(sync.engine.sample_rate()) * 120;
        let cancel = AtomicBool::new(false);
        for (track, row) in p.tracks.iter().enumerate().take(MAX_TRACKS) {
            let Some(region) = row.live_cells.get(scene) else {
                continue;
            };
            let source = Source {
                scene,
                region: region.clone(),
            };
            let cell = prepare(
                p,
                track,
                &source,
                sync.engine.sample_rate(),
                &mut budget,
                &cancel,
            )?;
            if !sync.engine.send(Command::QueueLiveCell {
                track: track as u16,
                cell: Some(Box::new(cell)),
                quantize: false,
            }) {
                return Err("engine queue filled while staging Live Loops".into());
            }
        }
        Ok(())
    }

    fn state(&self, track: usize) -> LiveCellStatus {
        let mut state = self.states.get(track).copied().unwrap_or_default();
        if let Some(req) = self.latest.get(&track) {
            state.queued = req.source.as_ref().map(|r| r.scene);
            state.stopping = req.source.is_none();
        }
        state
    }

    fn cut(&mut self, track: usize) {
        self.latest.remove(&track);
        self.submitted.retain(|(t, _), _| *t != track);
        self.cuts.insert(track);
    }

    fn request(&mut self, p: &Project, track: usize, scene: Option<u8>) -> Request {
        self.ticket = self.ticket.wrapping_add(1);
        let req = Request {
            track,
            source: scene.and_then(|scene| {
                Some(Source {
                    scene,
                    region: p.tracks.get(track)?.live_cells.get(scene)?.clone(),
                })
            }),
            ticket: self.ticket,
            quantize: p.playing,
        };
        self.latest.insert(track, req.clone());
        req
    }

    fn submit(
        &mut self,
        p: &Project,
        requests: Vec<Request>,
        rate: u32,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        if requests.iter().all(|r| r.source.is_none()) {
            self.ready.extend(requests.into_iter().map(|request| Ready {
                request,
                cell: None,
            }));
            return Ok(());
        }
        if self.jobs.len() >= 4 {
            return Err(tr("Live Loops is still preparing audio").into());
        }
        let (send, recv) = mpsc::channel();
        let work = p.clone();
        let entries = requests.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("live-cells".into())
            .spawn(move || {
                let mut budget = u64::from(rate) * 120;
                let result = entries
                    .into_iter()
                    .map(|request| {
                        let cell = request
                            .source
                            .as_ref()
                            .map(|source| {
                                prepare(&work, request.track, source, rate, &mut budget, &stop)
                            })
                            .transpose()?;
                        Ok(Ready { request, cell })
                    })
                    .collect();
                let _ = send.send(result);
                ctx.request_repaint();
            })
            .map_err(|e| e.to_string())?;
        self.jobs.push(Job {
            recv,
            requests,
            cancel,
        });
        Ok(())
    }

    fn current(&self, p: &Project, req: &Request) -> bool {
        self.latest
            .get(&req.track)
            .is_some_and(|old| old.ticket == req.ticket)
            && req
                .source
                .as_ref()
                .is_none_or(|source| source.unchanged(p, req.track))
    }

    fn forget(&mut self, request: &Request) {
        if self
            .latest
            .get(&request.track)
            .is_some_and(|old| old.ticket == request.ticket)
        {
            self.latest.remove(&request.track);
        }
    }

    pub(crate) fn tick(
        &mut self,
        p: &mut Project,
        sync: Option<&mut EngineSync>,
        ctx: &egui::Context,
    ) -> Option<String> {
        let actions = std::mem::take(&mut self.actions);
        let Some(sync) = sync else {
            self.jobs.clear();
            self.ready.clear();
            self.latest.clear();
            self.states.clear();
            return (!actions.is_empty()).then(|| tr("Audio output is unavailable").into());
        };
        let mut message = None;
        if self.owners.iter().copied().ne(p
            .tracks
            .iter()
            .take(MAX_TRACKS)
            .map(|t| t.live_cells.id()))
        {
            self.owners = p
                .tracks
                .iter()
                .take(MAX_TRACKS)
                .map(|t| t.live_cells.id())
                .collect();
            self.jobs.clear();
            self.ready.clear();
            self.latest.clear();
            self.states.clear();
            self.submitted.clear();
            self.cuts.clear();
        } else if self.was_playing && !p.playing {
            self.jobs.clear();
            self.ready.clear();
            self.latest.clear();
            self.submitted.clear();
        }
        self.was_playing = p.playing;
        let snapshot = sync.engine.state();
        let engine_playing = snapshot.playing;
        self.states.clear();
        self.states
            .extend_from_slice(&snapshot.live_cells[..self.owners.len()]);
        let changed = self
            .submitted
            .iter()
            .filter_map(|(&(t, _), source)| (!source.unchanged(p, t)).then_some(t))
            .collect::<Vec<_>>();
        for t in changed {
            self.cut(t);
        }
        self.cuts
            .retain(|&t| !sync.engine.send(Command::ClearLiveRow(t as u16)));

        for action in actions {
            let requests = match action {
                Action::Cell(t, scene) if self.owners.get(t).is_some() => {
                    vec![self.request(p, t, scene)]
                }
                Action::Cell(_, _) => continue,
                Action::Scene(scene) => (0..self.owners.len())
                    .filter_map(|t| {
                        let exists = scene.is_some_and(|n| {
                            supported(p.tracks[t].kind) && p.tracks[t].live_cells.get(n).is_some()
                        });
                        let state = self.state(t);
                        (exists || state.active.is_some() || state.queued.is_some())
                            .then(|| self.request(p, t, if exists { scene } else { None }))
                    })
                    .collect(),
            };
            if !requests.is_empty() {
                if let Err(error) = self.submit(p, requests.clone(), sync.engine.sample_rate(), ctx)
                {
                    for request in &requests {
                        self.forget(request);
                    }
                    message = Some(trf("Cannot launch cell: {}", &[&error]));
                }
            }
        }
        let mut i = 0;
        while i < self.jobs.len() {
            let result = match self.jobs[i].recv.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Err(tr("Live Loops preparation stopped").into())
                }
                Err(mpsc::TryRecvError::Empty) => {
                    i += 1;
                    continue;
                }
            };
            let job = self.jobs.swap_remove(i);
            match result {
                Ok(ready) => self.ready.extend(ready),
                Err(error) => {
                    if job.requests.iter().any(|req| self.current(p, req)) {
                        message = Some(trf("Cannot launch cell: {}", &[&error]));
                    }
                    for req in &job.requests {
                        self.forget(req);
                    }
                }
            }
        }

        while !sync.needs_retry() && self.cuts.is_empty() {
            let Some(ready) = self.ready.pop_front() else {
                break;
            };
            let req = &ready.request;
            if !self.current(p, req) {
                self.forget(req);
                continue;
            }
            if !sync.engine.send(Command::QueueLiveCell {
                track: req.track as u16,
                cell: ready.cell.clone().map(Box::new),
                quantize: req.quantize,
            }) {
                self.ready.push_front(ready);
                break;
            }
            if let Some(src) = &req.source {
                self.submitted.insert((req.track, src.scene), src.clone());
                p.playing = true;
                self.was_playing = true;
            }
            self.forget(req);
        }
        if !self.ready.is_empty() || !self.cuts.is_empty() || (p.playing && !engine_playing) {
            ctx.request_repaint_after(Duration::from_millis(12));
        }
        message
    }
}

fn prepare(
    p: &Project,
    index: usize,
    source: &Source,
    rate: u32,
    budget: &mut u64,
    cancel: &AtomicBool,
) -> Result<LiveCell, String> {
    let r = &source.region;
    let length = p.region_len_beats(r);
    let t = &p.tracks[index];
    let mut audio = Vec::new();
    let mut notes = Vec::new();
    let mut controls = Vec::new();
    if r.is_audio() {
        if r.missing.is_some() {
            return Err(tr("Missing audio file").into());
        }
        let start = p.region_start_beats(r);
        let frames = crate::bounce::frames_between(p, start, start + length, rate);
        *budget = budget
            .checked_sub(frames)
            .ok_or_else(|| tr("Live Loops audio is too long").to_owned())?;
        if frames == 0 || frames > u64::from(rate) * 60 {
            return Err(tr("Live Loops audio is too long").into());
        }
        let mut work = crate::bounce::isolated_track(p, index, vec![r.as_ref().clone()], start);
        let t = &mut work.tracks[0];
        t.inserts.clear();
        t.au_effects.clear();
        t.auto.fx.clear();
        let frames = crate::bounce::render(work, rate, frames, &AtomicU64::new(0), cancel)?
            .ok_or_else(|| tr("Cancelled").to_owned())?;
        audio = frames.as_chunks::<2>().0.to_vec();
    } else {
        notes = region_notes(t, r, 0.0, length, 0);
        controls.extend(r.controls.iter().map(|c| ControlEvent {
            beat: f64::from(c.start),
            track: 0,
            number: c.num,
            value: c.val,
        }));
    }
    LiveCell::new(source.scene, length, notes, controls, audio)
        .ok_or_else(|| tr("Live cell has no playable length").into())
}

fn copy_selected(p: &mut Project, selection: Option<(usize, usize)>, t: usize, scene: u8) -> bool {
    let Some((ti, ri)) = selection.filter(|&(ti, _)| ti == t) else {
        return false;
    };
    let track = &mut p.tracks[ti];
    let Some(region) = track.regions.get(ri) else {
        return false;
    };
    let mut region = region.clone();
    region.params.loop_beats = 0.0;
    region.params.mute = false;
    region.generated = None;
    track.live_cells.put(scene, Some(Arc::new(region)));
    true
}

pub(crate) fn show(
    ui: &mut Ui,
    p: &mut Project,
    grid: &mut Grid,
    (header, area): (Rect, Rect),
    rows: &[(f32, f32)],
    scroll: f32,
    selection: Option<(usize, usize)>,
) {
    let g = ui.painter_at(header);
    g.rect_filled(header, 0, theme::active_tokens().chrome_bg);
    g.line_segment(
        [header.left_bottom(), header.right_bottom()],
        theme::BORDER_STROKE,
    );
    let scenes = p
        .tracks
        .iter()
        .filter_map(|t| t.live_cells.iter().last())
        .map(|(scene, _)| usize::from(scene) + 1)
        .fold(INITIAL_SCENES, usize::max);
    let scene_w = (header.width() - 26.0) / scenes as f32;
    for scene in 0..scenes as u8 {
        let r = Rect::from_min_size(
            header.min + vec2(f32::from(scene) * scene_w, 0.0),
            vec2(scene_w, header.height()),
        );
        let resp = ui.interact(
            r,
            ui.scope_id().with(("launch_scene", scene)),
            Sense::click(),
        );
        if resp.hovered() {
            g.rect_filled(r, 0, theme::active_tokens().card_hover);
        }

        #[cfg(test)]
        mod tests {
            use super::*;
            use crate::model::Note;

            #[test]
            fn cell_media_and_chords_survive_save_after_arrangement_regions_are_deleted() {
                let dir = tempfile::tempdir().unwrap();
                let media = dir.path().join("source.wav");
                crate::project_io::tests::write_wav(&media);
                let ctx = egui::Context::default();
                let mut p = Project::empty();
                p.chords = crate::session_player::default_chords();
                let midi = p.add_midi_region(0, 1.0, 1.0).unwrap();
                p.tracks[0].regions[midi].notes = vec![Note {
                    pitch: 65,
                    len: 1.0,
                    vel: 100,
                    ..Default::default()
                }];
                let audio = p.add_track(TrackKind::Audio);
                let audio_region = Region {
                    audio: Some(crate::import::audio_region(
                        prowave_engine::AudioFile::open(&media).unwrap(),
                        &ctx,
                    )),
                    notes: Vec::new(),
                    ..p.tracks[0].regions[midi].clone()
                };
                p.tracks[audio].regions.push(audio_region);
                assert!(copy_selected(&mut p, Some((0, midi)), 0, 3));
                assert!(copy_selected(&mut p, Some((audio, 0)), audio, 7));
                p.tracks[0].regions.clear();
                p.tracks[audio].regions.clear();
                let (doc, files) = crate::project_io::to_doc(&p);
                assert_eq!(files.len(), 1);
                let package = dir.path().join("performance.douri");
                let extracted = dir.path().join("extracted");
                prowave_project::save(&package, &doc, &files).unwrap();
                let doc = prowave_project::load(&package, &extracted).unwrap();
                let (p, warnings) = crate::project_io::from_doc(&doc, &extracted, &ctx);
                assert!(warnings.is_empty(), "{warnings:?}");
                assert_eq!(p.chords, crate::session_player::default_chords());
                assert!(p.tracks[0].regions.is_empty() && p.tracks[audio].regions.is_empty());
                assert_eq!(p.tracks[0].live_cells.get(3).unwrap().notes[0].pitch, 65);
                let audio = p.tracks[audio]
                    .live_cells
                    .get(7)
                    .unwrap()
                    .audio
                    .as_ref()
                    .unwrap();
                assert!(audio.file.path.starts_with(extracted));
            }
        }
        g.text(
            r.center(),
            Align2::CENTER_CENTER,
            trf("Scene {}", &[&(scene + 1)]),
            FontId::proportional(11.0),
            theme::TEXT,
        );
        if resp.on_hover_text(tr("Launch Scene")).clicked() {
            grid.actions.push(Action::Scene(Some(scene)));
        }
    }
    let stop = Rect::from_min_max(pos2(header.right() - 26.0, header.top()), header.max);
    let response = ui.interact(stop, ui.scope_id().with("stop_all_cells"), Sense::click());
    if response.hovered() {
        g.rect_filled(stop, 0, theme::active_tokens().card_hover);
    }
    g.rect_filled(
        Rect::from_center_size(stop.center(), vec2(8.0, 8.0)),
        1,
        theme::TEXT,
    );
    if response.on_hover_text(tr("Stop All Cells")).clicked() {
        grid.actions.push(Action::Scene(None));
    }

    let g = ui.painter_at(area);
    g.rect_filled(area, 0, theme::active_tokens().canvas_bg);
    for (track, &(top, height)) in rows.iter().take(MAX_TRACKS).enumerate() {
        if height <= 0.0 || p.tracks.get(track).is_none_or(|t| !supported(t.kind)) {
            continue;
        }
        let y = area.top() + top - scroll;
        let row =
            Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), height)).intersect(area);
        if !row.is_positive() {
            continue;
        }
        g.line_segment(
            [row.left_bottom(), row.right_bottom()],
            theme::BORDER_STROKE,
        );
        let state = grid.state(track);
        for scene in 0..scenes as u8 {
            let r = Rect::from_min_size(
                pos2(area.left() + f32::from(scene) * scene_w, y),
                vec2(scene_w, height),
            )
            .shrink(3.0)
            .intersect(area);
            if r.width() < 8.0 || r.height() < 8.0 {
                continue;
            }
            let resp = ui.interact(
                r,
                ui.scope_id().with(("live_cell", track, scene)),
                Sense::click(),
            );
            let cell = p.tracks[track].live_cells.get(scene);
            let active = state.active == Some(scene);
            let queued = state.queued == Some(scene) || (active && state.stopping);
            let color = if queued {
                theme::ACCENT_AMBER
            } else if active {
                theme::ACCENT_EMERALD
            } else {
                theme::active_tokens().border
            };
            let g = ui.painter_at(r);
            let tint = cell.map(|cell| cell.params.color.unwrap_or(p.tracks[track].color));
            g.rect_filled(
                r,
                4,
                if resp.hovered() {
                    theme::active_tokens().card_hover
                } else {
                    theme::active_tokens().well_bg
                },
            );
            if let Some(tint) = tint {
                g.rect_filled(r, 4, tint.gamma_multiply(if active { 0.40 } else { 0.25 }));
            }
            g.rect_stroke(
                r,
                4,
                egui::Stroke::new(1.0, color),
                egui::StrokeKind::Inside,
            );
            if let Some(cell) = cell {
                let font = FontId::proportional(11.0);
                let label = if active && r.height() >= 44.0 && r.width() >= 24.0 {
                    paint_progress(&g, r.center() - vec2(0.0, 10.0), state.progress_percent);
                    r.center() + vec2(0.0, 12.0)
                } else {
                    r.center()
                };
                g.text(
                    label,
                    Align2::CENTER_CENTER,
                    crate::mixer::elide(&g, &cell.name, &font, (r.width() - 8.0).max(0.0)),
                    font,
                    theme::TEXT,
                );
                if resp.clicked() {
                    grid.actions.push(Action::Cell(
                        track,
                        if active || queued { None } else { Some(scene) },
                    ));
                }
            } else if resp.clicked() && copy_selected(p, selection, track, scene) {
                grid.cut(track);
            }
            resp.context_menu(|ui| {
                if ui
                    .add_enabled(
                        selection.is_some_and(|(t, _)| t == track),
                        egui::Button::new(tr("Copy Selected Region to Cell")),
                    )
                    .clicked()
                    && copy_selected(p, selection, track, scene)
                {
                    grid.cut(track);
                    ui.close();
                }
                if p.tracks[track].live_cells.get(scene).is_some()
                    && ui.button(tr("Clear Cell")).clicked()
                {
                    p.tracks[track].live_cells.put(scene, None);
                    grid.cut(track);
                    ui.close();
                }
            });
        }
    }
}

fn paint_progress(g: &egui::Painter, center: egui::Pos2, percent: u8) {
    const SEGMENTS: u8 = 24;
    let radius = 9.0;
    g.circle_stroke(center, radius, egui::Stroke::new(1.5, theme::active_tokens().border));
    if percent == 0 {
        return;
    }
    let sweep = f32::from(percent) * std::f32::consts::TAU / 100.0;
    let points = (0..=SEGMENTS)
        .map(|segment| {
            let angle =
                f32::from(segment) * sweep / f32::from(SEGMENTS) - std::f32::consts::FRAC_PI_2;
            center + vec2(angle.cos(), angle.sin()) * radius
        })
        .collect();
    g.add(egui::Shape::line(
        points,
        egui::Stroke::new(2.0, theme::ACCENT_EMERALD),
    ));
}

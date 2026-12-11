//! Project media, filesystem browsing, and the loop-library entry point.

mod catalog;
mod media;
mod panel;
mod preview;
mod table;

use self::catalog::{
    Bookmarks, History, Key, Kind, Listing, Place, Request, Row, Search, Sort, Source, Worker,
};
use self::preview::Preview;
use crate::i18n::{tr, trf};
use crate::model::Project;
use crate::piano_roll::Audition;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const WIDTH: f32 = 556.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Loops,
    Files,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Mode {
    Project,
    #[default]
    Files,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Layout {
    #[default]
    List,
    Columns,
}

enum Media {
    File(PathBuf, Kind),
    MidiRegion(usize, usize),
}

impl Media {
    fn can_open(row: &Row) -> bool {
        !row.missing
            && (row.kind != Kind::Other
                || row
                    .key
                    .path()
                    .is_some_and(crate::score_import::is_supported_path))
    }

    fn from_row(row: &Row) -> Option<Self> {
        if row.kind == Kind::Folder || !Self::can_open(row) {
            return None;
        }
        Some(match &row.key {
            Key::Path(path) => Self::File(path.clone(), row.kind),
            Key::Midi(t, r) => Self::MidiRegion(*t, *r),
        })
    }

    fn can_drag(row: &Row) -> bool {
        !row.missing
            && matches!(
                row.kind,
                Kind::Audio | Kind::Midi | Kind::Instrument | Kind::Loop | Kind::PackedSample
            )
    }
}

#[derive(Default)]
pub struct BrowserView {
    pub open: Option<Tab>,
    navigation: Option<History>,
    loop_navigation: Option<History>,
    home: PathBuf,
    loops_dir: PathBuf,
    bookmark_file: Option<PathBuf>,
    loop_folder_file: Option<PathBuf>,
    bookmarks: Bookmarks,
    active: Option<Tab>,
    mode: Mode,
    layout: Layout,
    files_search: Search,
    project_search: Search,
    loop_search: Search,
    hidden: bool,
    sort: Sort,
    table: table::TableState,
    listing: Listing,
    selected: Option<Key>,
    project_rev: Option<u64>,
    loop_library_rev: u64,
    project_refresh: Option<Instant>,
    worker: Option<Worker>,
    submit_at: Option<Instant>,
    loading: bool,
    scroll_columns: bool,
    scroll_breadcrumb: bool,
    conditions_open: bool,
    capture_tags: Vec<String>,
    notice: Option<String>,
    preview: Preview,
    manage_bookmarks: bool,
    new_folder: Option<String>,
    activate: Option<Media>,
    dragging: Option<Media>,
    drag_name: String,
}

impl BrowserView {
    pub(crate) fn open_for_capture(
        &mut self,
        project: &Project,
        folder: PathBuf,
        selected: PathBuf,
    ) -> Result<(), String> {
        self.load_preferences();
        self.open = Some(Tab::Loops);
        self.active = self.open;
        self.loop_library_rev = crate::user_loops::library_revision();
        self.loop_navigation = Some(History::new(Place::folder(folder)));
        self.listing = catalog::scan(self.request(project), || false);
        self.table.capture = true;
        self.capture_tags = self
            .listing
            .columns
            .iter()
            .flat_map(|(_, rows)| rows)
            .filter_map(|row| Some(row.tags.as_ref()?.category.clone()))
            .filter(|tag| !tag.is_empty())
            .collect();
        self.capture_tags.sort_unstable();
        self.capture_tags.dedup();
        self.select(Key::Path(selected));
        let path = self
            .play_path()
            .ok_or("cannot find the tagged loop for preview")?;
        self.preview.load_for_capture(&path)
    }

    pub fn toggle(&mut self, tab: Tab) {
        self.open = (self.open != Some(tab)).then_some(tab);
    }

    fn is_project(&self) -> bool {
        self.open == Some(Tab::Files) && self.mode == Mode::Project
    }

    fn project_changed(&mut self) {
        self.project_rev = None;
        self.project_refresh = None;
        self.selected = None;
        self.dragging = None;
        self.activate = None;
    }

    pub(crate) fn reset_project(&mut self, events: &mut Vec<Audition>) {
        self.project_changed();
        self.preview.clear(events);
    }

    pub(crate) fn stop_preview(&mut self, events: &mut Vec<Audition>) {
        self.preview.stop(events);
    }

    pub(crate) fn is_dragging(&self) -> bool {
        self.dragging.is_some()
    }

    pub(crate) fn accepts_drop_on(&self, kind: crate::model::TrackKind) -> bool {
        self.dragging
            .as_ref()
            .is_some_and(|media| media.accepts_track(kind))
    }

    fn search(&self) -> &Search {
        if self.is_project() {
            &self.project_search
        } else if self.open == Some(Tab::Loops) {
            &self.loop_search
        } else {
            &self.files_search
        }
    }

    fn search_mut(&mut self) -> &mut Search {
        if self.is_project() {
            &mut self.project_search
        } else if self.open == Some(Tab::Loops) {
            &mut self.loop_search
        } else {
            &mut self.files_search
        }
    }

    fn history(&self) -> Option<&History> {
        if self.open == Some(Tab::Loops) {
            self.loop_navigation.as_ref()
        } else {
            self.navigation.as_ref()
        }
    }

    fn history_mut(&mut self) -> Option<&mut History> {
        if self.open == Some(Tab::Loops) {
            self.loop_navigation.as_mut()
        } else {
            self.navigation.as_mut()
        }
    }

    fn place(&self) -> &Place {
        self.history().map_or(&Place::Computer, History::place)
    }

    fn go(&mut self, place: Place) {
        if self.place() != &place {
            if let Some(history) = self.history_mut() {
                history.visit(place);
            }
            self.navigation_changed();
        }
    }

    fn drill(&mut self, path: PathBuf) {
        let root = match self.place() {
            Place::Folder { root, .. } if path.starts_with(root) => root.clone(),
            _ => path.clone(),
        };
        self.go(Place::Folder { path, root });
    }

    fn step(&mut self, delta: isize) {
        if let Some(history) = self.history_mut().filter(|history| history.can_step(delta)) {
            history.step(delta);
            self.navigation_changed();
        }
    }

    fn navigation_changed(&mut self) {
        self.selected = None;
        self.notice = None;
        self.scroll_columns = true;
        self.scroll_breadcrumb = true;
        self.rescan(false, true);
    }

    fn rescan(&mut self, debounce: bool, clear: bool) {
        if let Some(worker) = &self.worker {
            worker.cancel();
        }
        self.loading = true;
        if clear {
            self.listing = Listing::default();
        }
        let delay = if debounce {
            Duration::from_millis(150)
        } else {
            Duration::ZERO
        };
        self.submit_at = Some(Instant::now() + delay);
    }

    fn column_view(&self) -> bool {
        self.layout == Layout::Columns
            && !self.is_project()
            && !self.search().active()
            && matches!(self.place(), Place::Folder { .. })
    }

    fn load_preferences(&mut self) {
        self.home = std::env::home_dir().unwrap_or_else(|| PathBuf::from("."));
        self.loops_dir = crate::user_loops::user_loops_dir();
        let config = crate::recent_files::config_dir();
        self.bookmark_file = config
            .as_ref()
            .map(|dir| dir.join("browser-bookmarks.json"));
        self.loop_folder_file = config.map(|dir| dir.join("loop-folder"));
        if let Some(file) = &self.bookmark_file {
            match Bookmarks::load(file) {
                Ok(bookmarks) => self.bookmarks = bookmarks,
                Err(e) => self.notice = Some(trf("Cannot read {}: {}", &[&file.display(), &e])),
            }
        }
        self.navigation = Some(History::new(Place::folder(self.home.clone())));
        let music = self.home.join("Music");
        let initial = self
            .loop_folder_file
            .as_deref()
            .and_then(|path| match std::fs::read_to_string(path) {
                Ok(text) => Some(PathBuf::from(text.trim())),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => {
                    tracing::warn!(%e, "could not read the loop folder");
                    None
                }
            })
            .filter(|path| path.is_dir())
            .unwrap_or_else(|| {
                if music.is_dir() {
                    music
                } else {
                    self.home.clone()
                }
            });
        self.loop_navigation = Some(History::new(Place::folder(initial)));
    }

    fn request(&self, project: &Project) -> Request {
        let source = if self.is_project() {
            Source::Project(project_rows(project))
        } else {
            match self.place() {
                Place::Computer => Source::Computer,
                Place::Bookmarks => Source::Bookmarks(self.bookmarks.0.clone()),
                Place::Folder { root, path } if self.column_view() => {
                    let mut parents: Vec<_> = path
                        .ancestors()
                        .take_while(|dir| dir.starts_with(root))
                        .map(Path::to_owned)
                        .collect();
                    parents.reverse();
                    Source::Directories(parents)
                }
                Place::Folder { path, .. } => Source::Directories(vec![path.clone()]),
            }
        };
        Request {
            source,
            search: self.search().clone(),
            sort: if self.column_view() {
                Sort::default()
            } else {
                self.sort
            },
            hidden: self.hidden,
            loops_only: self.open == Some(Tab::Loops),
            loops_dir: self.loops_dir.clone(),
        }
    }

    fn update_catalog(&mut self, ctx: &egui::Context, project: &Project) {
        if self.navigation.is_none() {
            self.load_preferences();
        }
        if self.active != self.open {
            self.active = self.open;
            self.sort = Sort::default();
            self.navigation_changed();
        }
        let library_rev = crate::user_loops::library_revision();
        if self.loop_library_rev != library_rev {
            self.loop_library_rev = library_rev;
            if !self.is_project() {
                self.rescan(false, false);
            }
        }
        if self.is_project()
            && (self.project_rev != Some(project.song_rev)
                || self
                    .project_refresh
                    .is_none_or(|until| Instant::now() >= until && !self.loading))
        {
            let new_revision = self.project_rev != Some(project.song_rev);
            self.project_rev = Some(project.song_rev);
            self.project_refresh = Some(Instant::now() + Duration::from_secs(2));
            if new_revision {
                if matches!(self.selected, Some(Key::Midi(..))) {
                    self.selected = None;
                }
                if matches!(self.dragging, Some(Media::MidiRegion(..))) {
                    self.dragging = None;
                }
                self.rescan(false, true);
            }
            if self.submit_at.is_none() {
                self.rescan(false, false);
            }
        }
        if self.is_project() {
            ctx.request_repaint_after(Duration::from_secs(2));
        }
        if let Some(due) = self.submit_at {
            let now = Instant::now();
            if due <= now {
                self.submit_at = None;
                let outcome = (|| {
                    if self.worker.is_none() {
                        self.worker = Some(Worker::new(ctx)?);
                    }
                    self.worker
                        .as_ref()
                        .map_or(Ok(()), |worker| worker.submit(self.request(project)))
                })();
                if let Err(e) = outcome {
                    self.notice = Some(trf("Cannot load browser: {}", &[&e]));
                    self.loading = false;
                    self.worker = None;
                }
            } else {
                ctx.request_repaint_after(due - now);
            }
        }
        if let Some(listing) = self.worker.as_ref().and_then(Worker::poll) {
            self.loading = false;
            if self.selected.as_ref().is_some_and(|key| {
                !listing
                    .columns
                    .iter()
                    .any(|(_, rows)| rows.iter().any(|row| &row.key == key))
            }) {
                self.selected = None;
            }
            self.listing = listing;
        }
    }

    fn update_bookmarks(&mut self, mut change: impl FnMut(&mut Bookmarks) -> bool) {
        let old = self.bookmarks.clone();
        if !change(&mut self.bookmarks) {
            return;
        }
        let result = self
            .bookmark_file
            .as_deref()
            .ok_or_else(|| std::io::Error::other(tr("No configuration directory").to_owned()))
            .and_then(|path| self.bookmarks.save(path));
        if let Err(e) = result {
            self.bookmarks = old;
            self.notice = Some(trf("Cannot save bookmarks: {}", &[&e]));
        } else {
            self.rescan(false, false);
        }
    }

    fn choose_loop_folder(&mut self) {
        let mut dialog = rfd::FileDialog::new();
        if let Some(dir) = self.place().directory() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(folder) = dialog.pick_folder() {
            if let Some(file) = &self.loop_folder_file {
                let result = file
                    .parent()
                    .map_or(Ok(()), std::fs::create_dir_all)
                    .and_then(|()| std::fs::write(file, folder.to_string_lossy().as_bytes()));
                if let Err(e) = result {
                    self.notice = Some(trf("Cannot write {}: {}", &[&file.display(), &e]));
                }
            }
            self.go(Place::folder(folder));
        }
    }

    fn create_folder(&mut self, name: &str) {
        let mut components = Path::new(name).components();
        if !matches!(components.next(), Some(std::path::Component::Normal(c)) if c == name)
            || components.next().is_some()
        {
            self.notice = Some(tr("Enter a single folder name").to_owned());
            return;
        }
        if let Some(parent) = self.place().directory() {
            let dir = parent.join(name);
            let result = if parent == self.loops_dir {
                std::fs::create_dir_all(parent)
            } else {
                Ok(())
            }
            .and_then(|()| std::fs::create_dir(&dir));
            match result {
                Ok(()) => self.drill(dir),
                Err(e) => self.notice = Some(trf("Cannot create folder: {}", &[&e])),
            }
        }
    }

    fn remove_unused(&mut self, project: &mut Project) {
        let count = crate::project_media::remove_unused(project);
        self.notice = Some(trf("Removed unused entries: {}", &[&count]));
        self.rescan(false, false);
    }

    fn row(&self, key: &Key) -> Option<&Row> {
        // Folder keys in the parent column describe the navigation path, not selected media.
        self.listing
            .columns
            .iter()
            .find_map(|(_, rows)| rows.iter().find(|row| &row.key == key))
    }

    fn selected(&self) -> Option<&Row> {
        self.selected.as_ref().and_then(|key| self.row(key))
    }

    fn play_path(&self) -> Option<PathBuf> {
        let row = self.selected()?;
        if let Some(path) = &row.audition {
            return Some(path.clone());
        }
        let path = row.key.path()?;
        (!row.missing && row.kind == Kind::Audio && crate::import::is_audio_path(path))
            .then(|| path.to_owned())
    }

    pub(crate) fn tagged_packs_changed(&mut self) {
        if self.open.is_some() {
            self.rescan(false, false);
        }
    }

    fn select(&mut self, key: Key) {
        self.selected = Some(key);
        self.notice = None;
    }

    fn open_row(&mut self, key: Key) {
        let Some(row) = self.row(&key) else { return };
        if row.kind == Kind::Folder && !row.missing {
            if let Some(path) = key.path() {
                self.drill(path.to_path_buf());
            }
        } else {
            self.activate = Media::from_row(row);
            self.select(key);
        }
    }

    fn drag_row(&mut self, key: Key) {
        if let Some(row) = self.row(&key).filter(|row| Media::can_drag(row)) {
            let media = Media::from_row(row);
            self.drag_name = row.name.clone();
            self.dragging = media;
        }
    }

    pub(crate) fn close_if_hidden(&mut self, events: &mut Vec<Audition>) {
        if self.open.is_none() && self.active.take().is_some() {
            if let Some(worker) = &self.worker {
                worker.cancel();
            }
            self.dragging = None;
            self.submit_at = None;
            self.loading = false;
            self.preview.clear(events);
        }
    }
}

fn project_rows(project: &Project) -> Vec<Row> {
    let refs = crate::project_media::references(project);
    let mut rows = Vec::new();
    for (path, reference) in &refs {
        let kind = Kind::of(path, false).unwrap_or(Kind::Other);
        let mut row = Row::file(path.to_path_buf(), kind);
        row.uses = Some(reference.uses);
        row.missing = reference.missing;
        rows.push(row);
    }
    for path in &project.media_pool {
        if !refs.contains_key(path.as_path()) {
            let kind = Kind::of(path, false).unwrap_or(Kind::Other);
            let mut row = Row::file(path.clone(), kind);
            row.uses = Some(0);
            rows.push(row);
        }
    }
    for (ti, track) in project.tracks.iter().enumerate() {
        for (ri, region) in track.regions.iter().enumerate() {
            if !region.is_audio() {
                let kind = if region.aria.is_some() {
                    Kind::Vocal
                } else {
                    Kind::Midi
                };
                let mut row = Row::new(
                    Key::Midi(ti, ri),
                    region.name.clone(),
                    track.name.clone(),
                    kind,
                );
                row.uses = Some(1);
                rows.push(row);
            }
        }
    }
    rows
}

pub fn show(
    ui: &mut egui::Ui,
    p: &mut Project,
    s: &mut crate::UiState,
    project_folder: Option<&Path>,
    audio_available: bool,
) {
    let v = &mut s.browser;
    v.update_catalog(ui.ctx(), p);
    if let Some(error) = v.preview.update(ui.ctx(), &mut s.audition) {
        v.notice = Some(error);
    }
    panel::show(ui, v, p, project_folder, &mut s.audition, audio_available);
    let preview_path = v.play_path();
    if let Some(error) = v.preview.select(
        preview_path.as_deref(),
        ui.ctx(),
        &mut s.audition,
        audio_available,
    ) {
        v.notice = Some(error);
    }
    if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
        v.dragging = None;
    } else if v.dragging.is_some() && ui.ctx().input(|i| i.pointer.primary_down()) {
        panel::drag_badge(ui.ctx(), &v.drag_name);
    }
    if let Some(due) = v.submit_at {
        ui.ctx()
            .request_repaint_after(due.saturating_duration_since(Instant::now()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_and_loops_buttons_keep_their_own_navigation() {
        let mut v = BrowserView {
            navigation: Some(History::new(Place::Computer)),
            loop_navigation: Some(History::new(Place::folder("Loops".into()))),
            ..Default::default()
        };
        v.toggle(Tab::Loops);
        assert_eq!(v.place().directory(), Some(Path::new("Loops")));
        v.toggle(Tab::Files);
        assert_eq!(v.place(), &Place::Computer);
        v.toggle(Tab::Files);
        assert_eq!(v.open, None);
    }

    #[test]
    fn project_inventory_counts_shared_audio_and_keeps_inline_midi_selectable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("asset.wav");
        crate::project_io::tests::write_wav(&path);
        let mut p = Project::empty();
        let ctx = egui::Context::default();
        crate::import::import_audio(&mut p, &path, &ctx).unwrap();
        let ti = p.selected_track;
        crate::import::import_audio_at(&mut p, &path, Some(ti), Some(4.0), &ctx).unwrap();
        let midi = p.add_track(crate::model::TrackKind::Instrument);
        p.tracks[midi]
            .regions
            .push(crate::model::Region::new_midi("Lead", 1.0, 1.0));
        let rows = project_rows(&p);
        assert!(rows
            .iter()
            .any(|row| row.key.path() == Some(&path) && row.uses == Some(2)));
        assert!(rows
            .iter()
            .any(|row| row.key == Key::Midi(midi, 0) && row.uses == Some(1)));
    }
}

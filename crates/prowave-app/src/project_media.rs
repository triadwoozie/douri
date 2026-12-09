//! The project owns its media catalog, independent of whether the browser is open.

use crate::model::Project;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(crate) struct Reference {
    pub uses: usize,
    pub missing: bool,
}

fn arrangement_audio(project: &Project) -> impl Iterator<Item = (&Path, bool)> {
    project
        .tracks
        .iter()
        .flat_map(|t| &t.regions)
        .filter_map(|r| {
            if !r.is_audio() {
                return None;
            }
            if let Some(audio) = &r.audio {
                let file = audio
                    .flex
                    .as_ref()
                    .map_or(&audio.file, |flex| &flex.original);
                Some((file.path.as_path(), false))
            } else {
                r.missing
                    .as_ref()
                    .map(|missing| (missing.source.as_path(), true))
            }
        })
}

pub(crate) fn references(project: &Project) -> BTreeMap<&Path, Reference> {
    let mut refs = BTreeMap::<&Path, Reference>::new();
    for (path, missing) in arrangement_audio(project) {
        let entry = refs.entry(path).or_default();
        entry.uses += 1;
        entry.missing |= missing;
    }
    let mut link = |path| refs.entry(path).or_default().uses += 1;
    for track in &project.tracks {
        if let Some(sampler) = &track.sampler {
            link(sampler.source.path());
        }
        if let Some(sf) = &track.soundfont {
            link(Path::new(&sf.path));
        }
        if let Some(path) = track.deepwater.as_ref().and_then(|d| d.sample.as_deref()) {
            link(Path::new(path));
        }
        if let Some(drums) = &track.drums {
            for path in drums.pads.iter().filter_map(|pad| pad.sample.as_deref()) {
                link(path);
            }
        }
    }
    refs
}

pub(crate) fn remember(project: &mut Project) {
    if project.media_pool_revision == Some(project.song_rev) {
        return;
    }
    let mut seen: HashSet<&Path> = project.media_pool.iter().map(PathBuf::as_path).collect();
    let mut added = Vec::new();
    for (path, _) in arrangement_audio(project) {
        if seen.insert(path) {
            added.push(path.to_owned());
        }
    }
    project.media_pool.extend(added);
    project.media_pool_revision = Some(project.song_rev);
}

pub(crate) fn remove_unused(project: &mut Project) -> usize {
    // Re-check live references, not the potentially older background listing.
    let live: HashSet<_> = references(project)
        .into_keys()
        .map(Path::to_owned)
        .collect();
    let before = project.media_pool.len();
    project.media_pool.retain(|p| live.contains(p));
    before - project.media_pool.len()
}

pub(crate) fn unused(project: &Project) -> Vec<&Path> {
    if project.media_pool.is_empty() {
        return Vec::new();
    }
    let live = references(project);
    project
        .media_pool
        .iter()
        .map(PathBuf::as_path)
        .filter(|p| !live.contains_key(p))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removing_unused_media_does_not_remove_live_links_or_delete_files() {
        let dir = tempfile::tempdir().unwrap();
        let used = dir.path().join("used.wav");
        let idle = dir.path().join("idle.wav");
        std::fs::write(&idle, []).unwrap();
        let mut p = Project::empty();
        let track = p.add_track(crate::model::TrackKind::Instrument);
        p.tracks[track].sampler = Some(crate::model::SamplerUse::new(
            crate::sampler_load::SamplerSource::Audio {
                path: used.clone(),
                root: 60,
                looped: false,
            },
        ));
        p.media_pool = vec![used.clone(), idle.clone()];
        assert_eq!(unused(&p), [idle.as_path()]);
        assert_eq!(remove_unused(&mut p), 1);
        assert_eq!(p.media_pool, [used]);
        assert!(idle.is_file());
    }
}

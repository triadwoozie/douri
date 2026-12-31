//! Project templates (File > New from Template…).

use crate::model::{Insert, Project, SendSlot, Track, TrackKind};
use crate::track_icons::IconKind;
use prowave_engine::{studio_instrument::Kind, FxKind};

/// A project to start from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Template {
    /// One software instrument track (File > New).
    Empty,
    HipHop,
    Electronic,
    Songwriter,
    Orchestral,
}

impl Template {
    pub const ALL: [Template; 5] = [
        Template::Empty,
        Template::HipHop,
        Template::Electronic,
        Template::Songwriter,
        Template::Orchestral,
    ];

    pub const FACTORY: [Template; 4] = [
        Template::HipHop,
        Template::Electronic,
        Template::Songwriter,
        Template::Orchestral,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Template::Empty => crate::i18n::tr("New Project"),
            Template::HipHop => "Hip Hop",
            Template::Electronic => "Electronic",
            Template::Songwriter => "Songwriter",
            Template::Orchestral => "Orchestral",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Template::Empty => "One software instrument track.",
            Template::HipHop => "808 bass, drum machine and synth lead.",
            Template::Electronic => "Synths, drum machine and a reverb aux.",
            Template::Songwriter => "Piano, drummer, bass and vocal tracks.",
            Template::Orchestral => "Strings, brass, woodwinds and percussion.",
        }
    }

    pub fn icon(self) -> IconKind {
        match self {
            Template::Empty => IconKind::Note,
            Template::HipHop => IconKind::Synth,
            Template::Electronic => IconKind::Synth,
            Template::Songwriter => IconKind::Piano,
            Template::Orchestral => IconKind::Strings,
        }
    }

    /// The new, untitled project this template starts.
    pub fn project(self) -> Project {
        let studio = |kind| {
            let mut t = Track::new(crate::studio_ui::name(kind), TrackKind::Instrument);
            crate::studio_ui::select(&mut t, kind);
            t
        };
        let drums = || {
            let mut t = Track::new(crate::i18n::tr("Drum Machine"), TrackKind::Instrument);
            t.drums = Some(crate::drum_kit::DrumsUse::default_for_user());
            t.instrument = Some("Drum Machine");
            t.icon = Some(IconKind::DrumKit);
            t
        };
        let sub = || {
            let mut t = Track::new(crate::i18n::tr("Bass"), TrackKind::Instrument);
            t.instrument = None;
            t.bass808 = Some(prowave_engine::Bass808Spec::default());
            t
        };
        let mut p = Project::empty();
        match self {
            Template::Empty => p,
            Template::HipHop => {
                p.tempo = 140.0;
                p.tracks = vec![
                    sub(),
                    drums(),
                    studio(Kind::ElectricKeys),
                    studio(Kind::Alchemist),
                ];
                p
            }
            Template::Electronic => {
                p.tempo = 124.0;
                let mut lead = studio(Kind::RetroPoly);
                lead.sends.push(SendSlot {
                    bus: Some(1),
                    level: 0.35,
                    pre: false,
                });
                let mut reverb = Track::new(crate::i18n::tr("Reverb"), TrackKind::Aux);
                reverb.aux_bus = 1;
                let mut effect = Insert::new(FxKind::LemonReverb);
                if let Some(i) = effect.kind.params().iter().position(|p| p.name == "Mix") {
                    effect.params[i] = effect.kind.params()[i].max;
                }
                reverb.inserts.push(effect);
                p.tracks = vec![drums(), studio(Kind::BassMono), lead, reverb];
                p
            }
            Template::Songwriter => {
                p.tempo = 100.0;
                p.tracks = vec![
                    studio(Kind::Piano),
                    Track::new(crate::i18n::tr("Drummer"), TrackKind::Drummer),
                    studio(Kind::Bass),
                    Track::new(crate::i18n::tr("Vocal"), TrackKind::Audio),
                ];
                p
            }
            Template::Orchestral => {
                p.tempo = 90.0;
                p.tracks = vec![
                    studio(Kind::Strings),
                    studio(Kind::Horns),
                    studio(Kind::Piano),
                    drums(),
                ];
                p
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_builds_a_valid_project() {
        for t in Template::ALL {
            let p = t.project();
            assert!(!p.tracks.is_empty());
        }
    }

    #[test]
    fn starters_load_real_instruments_and_electronic_routes_to_a_wet_return() {
        let hip_hop = Template::HipHop.project();
        assert!(hip_hop.tracks[0].bass808.is_some());
        assert!(hip_hop.tracks[1].drums.is_some());
        assert_eq!(
            crate::studio_ui::kind(&hip_hop.tracks[3]),
            Some(Kind::Alchemist)
        );
        let electronic = Template::Electronic.project();
        let bus = electronic.tracks[2].sends[0].bus.unwrap();
        assert_eq!(electronic.aux_bus_of(3), bus);
        assert_eq!(electronic.tracks[3].inserts[0].kind, FxKind::LemonReverb);
    }
}

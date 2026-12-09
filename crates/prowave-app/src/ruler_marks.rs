//! Shared bar spacing for the arrangement and note editors, and the arrangement ruler's marks.
//!
//! Zoomed out, the grid and ruler progressively skip bars. Zoomed in, the ruler draws beats
//! and then numbers: first short ("2", "3", "4") and, when there is room, in full ("5.2",
//! "5.3", "5.4"). Zoomed in further, eighth and sixteenth notes get lines, then numbers
//! ("5.2.3"). Label widths constrain when each layer is numbered.
//!
//! The tiering (a finer row of headings that appears when the zoom gives its measured labels
//! room, in a short form first and in full when there is more) is adapted from the decade and
//! year headings of the OpenTimeline renderer (`open-timeline-renderer`, `Engine::update_headings`
//! and `Engine::update_measured_layout_params`), which is under the MIT licence:
//!
//! Copyright 2025 Harry Hudson
//!
//! Permission is hereby granted, free of charge, to any person obtaining a copy of this software
//! and associated documentation files (the "Software"), to deal in the Software without
//! restriction, including without limitation the rights to use, copy, modify, merge, publish,
//! distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the
//! Software is furnished to do so, subject to the following conditions:
//!
//! The above copyright notice and this permission notice shall be included in all copies or
//! substantial portions of the Software.
//!
//! THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING
//! BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
//! NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM,
//! DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
//! OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

use crate::model::{BarInfo, SigRef};

/// What a mark of the ruler stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MarkLevel {
    Bar,
    Beat,
    Division,
}

/// One line of the ruler, with its number when it has one.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RulerMark {
    /// Where it is, in quarter notes.
    pub beat: f64,
    pub level: MarkLevel,
    pub label: Option<String>,
}

/// Font sizes of the numbers of bars, beats and divisions, in points.
pub(crate) const BAR_FONT: f32 = 11.5;
pub(crate) const BEAT_FONT: f32 = 10.0;
pub(crate) const DIVISION_FONT: f32 = 9.0;

/// Quarter notes in one division: a 16th note, Logic's default Division.
const DIVISION_QN: f64 = 0.25;
/// Room kept on each side of a number, in points.
const LABEL_PAD: f32 = 7.0;
const MIN_GRID_BAR_PX: f64 = 28.0;
const MIN_RULER_BAR_PX: f64 = 48.0;
/// Least room between two beat lines, and between two division lines, for them to be drawn.
const MIN_BEAT_LINE_PX: f32 = 10.0;
const MIN_DIVISION_LINE_PX: f32 = 8.0;

/// Display-only bar positions. Ruler bars are a subset of the lane grid, anchored at bar 1.
pub(crate) struct BarLayout {
    pub grid_bars: Vec<BarInfo>,
    grid_stride: u64,
    ruler_stride: u64,
}

impl BarLayout {
    pub(crate) fn new(
        sigs: SigRef<'_>,
        from: f64,
        to: f64,
        beat_px: f32,
        width: &dyn Fn(&str, f32) -> f32,
    ) -> Self {
        if !from.is_finite()
            || !to.is_finite()
            || from >= to
            || !beat_px.is_finite()
            || beat_px <= 0.0
        {
            return Self {
                grid_bars: Vec::new(),
                grid_stride: 1,
                ruler_stride: 1,
            };
        }
        let bar_at = |beat| (sigs.beats_to_bar(beat) as u32).min(u32::MAX - 1);
        let (first, last) = (bar_at(from), bar_at(to));
        let changes = &sigs.changes[sigs.changes.partition_point(|c| c.bar <= first + 1)..];
        let shortest = changes
            .iter()
            .take_while(|c| c.bar <= last + 1)
            .map(|c| sigs.bar_len(c.bar - 1))
            .fold(sigs.bar_len(first), f64::min);
        let bar_px = shortest * f64::from(beat_px);
        let number_width = width(&(last + 1).to_string(), BAR_FONT) + 2.0 * LABEL_PAD;
        let grid_stride = bar_stride(bar_px, MIN_GRID_BAR_PX);
        let ruler_stride = bar_stride(bar_px, MIN_RULER_BAR_PX.max(f64::from(number_width)));

        // Jump straight to the displayed bars, even if the viewport spans thousands of them.
        let mut index = u64::from(first).div_ceil(grid_stride) * grid_stride;
        let mut grid_bars = Vec::new();
        while index <= u64::from(last) {
            grid_bars.push(sigs.bar_info(index as u32));
            index += grid_stride;
        }
        Self {
            grid_bars,
            grid_stride,
            ruler_stride,
        }
    }

    pub(crate) fn has_subdivisions(&self) -> bool {
        self.grid_stride == 1
    }

    pub(crate) fn has_ruler_subdivisions(&self) -> bool {
        self.ruler_stride == 1
    }

    pub(crate) fn is_ruler_bar(&self, bar0: u32) -> bool {
        u64::from(bar0).is_multiple_of(self.ruler_stride)
    }

    pub(crate) fn ruler_bars(&self) -> impl Iterator<Item = &BarInfo> {
        self.grid_bars
            .iter()
            .filter(|bar| self.is_ruler_bar(bar.bar0))
    }
}

fn bar_stride(bar_px: f64, minimum_px: f64) -> u64 {
    let mut stride = 1u64;
    // Beyond the bar-number range, bar 1 is the only possible multiple.
    while stride <= u64::from(u32::MAX) && (stride as f64) * bar_px < minimum_px {
        stride *= 2;
    }
    stride
}

/// The marks for the bars in view at `beat_px` points per quarter note.
/// `width(text, font_size)` measures a label, in points.
pub(crate) fn ruler_marks(
    layout: &BarLayout,
    beat_px: f32,
    width: &dyn Fn(&str, f32) -> f32,
) -> Vec<RulerMark> {
    let bars = &layout.grid_bars;
    let Some(last) = bars.last() else {
        return Vec::new();
    };
    let fits = |space: f32, probe: &str, font: f32| space >= width(probe, font) + 2.0 * LABEL_PAD;
    // The widest numbers in view: the last bar's number, with the most beats any bar has.
    let last_bar = last.bar0 + 1;
    let most_beats = bars.iter().map(|b| b.num).max().unwrap_or(4).max(1);
    let most_divs = bars.iter().map(divisions_per_beat).max().unwrap_or(0);

    // Beats: numbered in full ("5.2") when it fits, else short ("2"), else not at all.
    let shortest_beat = bars
        .iter()
        .map(|b| b.unit as f32 * beat_px)
        .fold(f32::INFINITY, f32::min);
    let beat_lines = layout.has_ruler_subdivisions() && shortest_beat >= MIN_BEAT_LINE_PX;
    let beat_full = beat_lines
        && fits(
            shortest_beat,
            &format!("{last_bar}.{most_beats}"),
            BEAT_FONT,
        );
    let beat_short =
        beat_lines && !beat_full && fits(shortest_beat, &most_beats.to_string(), BEAT_FONT);

    // Divisions: lines when they have room, numbers ("5.2.3") only beside full beat numbers.
    let div_px = DIVISION_QN as f32 * beat_px;
    let div_stride = if beat_lines && most_divs > 0 && div_px >= MIN_DIVISION_LINE_PX {
        1
    } else if beat_lines && most_divs > 2 && 2.0 * div_px >= MIN_DIVISION_LINE_PX {
        2
    } else {
        0
    };
    let div_full = div_stride > 0
        && beat_full
        && fits(
            div_px * div_stride as f32,
            &format!("{last_bar}.{most_beats}.{most_divs}"),
            DIVISION_FONT,
        );

    let mut out = Vec::new();
    for bar in layout.ruler_bars() {
        let number = bar.bar0 + 1;
        out.push(RulerMark {
            beat: bar.start,
            level: MarkLevel::Bar,
            label: Some(number.to_string()),
        });
        if !beat_lines {
            continue;
        }
        let divs = divisions_per_beat(bar);
        for beat in 0..bar.num.max(1) {
            let beat_start = bar.start + beat as f64 * bar.unit;
            if beat > 0 {
                let label = if beat_full {
                    Some(format!("{number}.{}", beat + 1))
                } else if beat_short {
                    Some((beat + 1).to_string())
                } else {
                    None
                };
                out.push(RulerMark {
                    beat: beat_start,
                    level: MarkLevel::Beat,
                    label,
                });
            }
            if div_stride > 0 {
                for div in (div_stride..divs).step_by(div_stride as usize) {
                    out.push(RulerMark {
                        beat: beat_start + div as f64 * DIVISION_QN,
                        level: MarkLevel::Division,
                        label: div_full.then(|| format!("{number}.{}.{}", beat + 1, div + 1)),
                    });
                }
            }
        }
    }
    out
}

/// Divisions in one beat of `bar`: 4 in a quarter-note beat, 2 in an eighth-note beat, none
/// when a beat is a division or shorter.
fn divisions_per_beat(bar: &BarInfo) -> u32 {
    let n = (bar.unit / DIVISION_QN).round();
    if n >= 2.0 {
        n as u32
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every character is 0.6 em wide.
    fn width(text: &str, font: f32) -> f32 {
        text.chars().count() as f32 * font * 0.6
    }

    fn uniform(num: u8, den: u8) -> SigRef<'static> {
        SigRef {
            first: (num, den),
            changes: &[],
        }
    }

    fn marks(count: u32, num: u8, den: u8, beat_px: f32) -> Vec<RulerMark> {
        let sigs = uniform(num, den);
        let end = sigs.bar_to_beats(f64::from(count)) - 0.01;
        ruler_marks(
            &BarLayout::new(sigs, 0.0, end, beat_px, &width),
            beat_px,
            &width,
        )
    }

    fn labels(marks: &[RulerMark], level: MarkLevel) -> Vec<String> {
        marks
            .iter()
            .filter(|m| m.level == level)
            .filter_map(|m| m.label.clone())
            .collect()
    }

    fn count(marks: &[RulerMark], level: MarkLevel) -> usize {
        marks.iter().filter(|m| m.level == level).count()
    }

    #[test]
    fn no_width_no_marks() {
        assert!(marks(0, 4, 4, 20.0).is_empty());
    }

    #[test]
    fn a_four_minute_timeline_fitted_to_the_view_uses_multi_bar_lines() {
        let beats = 120.0 * 4.0;
        let beat_px = 1200.0 / beats as f32;
        let layout = BarLayout::new(uniform(4, 4), 0.0, beats, beat_px, &width);
        let grid: Vec<_> = layout
            .grid_bars
            .iter()
            .take(4)
            .map(|b| b.bar0 + 1)
            .collect();
        assert_eq!(grid, [1, 5, 9, 13]);
        assert!(layout
            .grid_bars
            .windows(2)
            .all(|pair| (pair[1].start - pair[0].start) * f64::from(beat_px) >= 28.0));

        let marks = ruler_marks(&layout, beat_px, &width);
        assert_eq!(&labels(&marks, MarkLevel::Bar)[..3], ["1", "9", "17"]);
        assert!(marks
            .iter()
            .all(|mark| mark.level == MarkLevel::Bar && mark.label.is_some()));
        assert!(marks
            .windows(2)
            .all(|pair| (pair[1].beat - pair[0].beat) * f64::from(beat_px) >= 48.0));
    }

    #[test]
    fn extreme_zoom_covers_the_scrolled_view_beyond_thousands_of_bars() {
        let sigs = uniform(4, 4);
        let beat_px = 1.0 / 1024.0;
        let from = sigs.bar_to_beats(10_501.0);
        let to = from + 1200.0 / f64::from(beat_px);
        let layout = BarLayout::new(sigs, from, to, beat_px, &width);
        assert_eq!(layout.grid_stride, 8192);
        assert_eq!(layout.ruler_stride, 16384);
        let marks = ruler_marks(&layout, beat_px, &width);
        assert_eq!(&labels(&marks, MarkLevel::Bar)[..2], ["16385", "32769"]);
        let right_margin = (to - marks.last().unwrap().beat) * f64::from(beat_px);
        assert!((0.0..64.0).contains(&right_margin), "{right_margin}");
    }

    #[test]
    fn wide_label_width_can_require_a_larger_ruler_interval() {
        let layout = BarLayout::new(uniform(4, 4), 0.0, 96.0, 2.5, &|_, _| 80.0);
        assert_eq!(layout.grid_stride, 4);
        assert_eq!(layout.ruler_stride, 16);
    }

    #[test]
    fn every_bar_numbered_with_plain_beat_lines() {
        // Beats 12 points apart: lines, but "4" needs 6 + 14 = 20 points.
        let marks = marks(4, 4, 4, 12.0);
        assert_eq!(labels(&marks, MarkLevel::Bar), ["1", "2", "3", "4"]);
        assert_eq!(count(&marks, MarkLevel::Beat), 12);
        assert!(labels(&marks, MarkLevel::Beat).is_empty());
        assert_eq!(count(&marks, MarkLevel::Division), 0);
    }

    #[test]
    fn short_then_full_beat_numbers() {
        // 22 points: "4" fits (20), "4.4" does not (32).
        let short = marks(4, 4, 4, 22.0);
        assert_eq!(&labels(&short, MarkLevel::Beat)[..3], ["2", "3", "4"]);
        // 34 points: "4.4" fits.
        let marks = marks(4, 4, 4, 34.0);
        assert_eq!(
            &labels(&marks, MarkLevel::Beat)[..4],
            ["1.2", "1.3", "1.4", "2.2"]
        );
    }

    #[test]
    fn divisions_get_lines_then_numbers() {
        let eighths = marks(2, 4, 4, 20.0);
        let beats: Vec<_> = eighths
            .iter()
            .filter(|m| m.level == MarkLevel::Division)
            .take(4)
            .map(|m| m.beat)
            .collect();
        assert_eq!(beats, [0.5, 1.5, 2.5, 3.5]);
        // Divisions 9 points apart: lines (3 per quarter-note beat), no numbers.
        let sixteenths = marks(2, 4, 4, 36.0);
        assert_eq!(count(&sixteenths, MarkLevel::Division), 2 * 4 * 3);
        assert!(labels(&sixteenths, MarkLevel::Division).is_empty());
        // "2.4.4" needs 5 × 5.4 + 14 = 41 points; divisions 45 points apart fit it.
        let marks = marks(2, 4, 4, 180.0);
        let divs = labels(&marks, MarkLevel::Division);
        assert_eq!(&divs[..4], ["1.1.2", "1.1.3", "1.1.4", "1.2.2"]);
        let at = marks
            .iter()
            .find(|m| m.label.as_deref() == Some("1.2.3"))
            .map(|m| m.beat);
        assert_eq!(at, Some(1.5));
    }

    #[test]
    fn eighth_note_beats_have_two_divisions() {
        // 6/8: six beats of an eighth note, each split in two 16ths.
        let marks = marks(1, 6, 8, 200.0);
        assert_eq!(count(&marks, MarkLevel::Beat), 5);
        assert_eq!(count(&marks, MarkLevel::Division), 6);
        assert_eq!(labels(&marks, MarkLevel::Beat)[4], "1.6");
    }

    #[test]
    fn sixteenth_note_beats_have_no_divisions() {
        let marks = marks(1, 7, 16, 400.0);
        assert_eq!(count(&marks, MarkLevel::Beat), 6);
        assert_eq!(count(&marks, MarkLevel::Division), 0);
    }

    #[test]
    fn mixed_signatures_follow_each_bar() {
        // A 4/4 bar, then a 3/4 bar: the second has two beat lines after its bar line.
        let sigs = SigRef {
            first: (4, 4),
            changes: &[crate::model::SigChange {
                bar: 2,
                num: 3,
                den: 4,
                key_root: None,
                key_scale: None,
            }],
        };
        let layout = BarLayout::new(sigs, 0.0, 6.99, 40.0, &width);
        let marks = ruler_marks(&layout, 40.0, &width);
        let beats: Vec<f64> = marks
            .iter()
            .filter(|m| m.level == MarkLevel::Beat)
            .map(|m| m.beat)
            .collect();
        assert_eq!(beats, [1.0, 2.0, 3.0, 5.0, 6.0]);
        assert_eq!(labels(&marks, MarkLevel::Beat)[3], "2.2");
    }

    #[test]
    fn short_meter_in_the_view_controls_spacing_without_shifting_bar_anchors() {
        let sigs = SigRef {
            first: (4, 4),
            changes: &[crate::model::SigChange {
                bar: 5,
                num: 1,
                den: 8,
                key_root: None,
                key_scale: None,
            }],
        };
        let layout = BarLayout::new(sigs, 3.0, 28.0, 12.0, &width);
        assert_eq!(layout.grid_stride, 8);
        let bars: Vec<_> = layout
            .ruler_bars()
            .map(|bar| (bar.bar0 + 1, bar.start))
            .collect();
        assert_eq!(&bars[..3], [(1, 0.0), (9, 18.0), (17, 22.0)]);
    }
}

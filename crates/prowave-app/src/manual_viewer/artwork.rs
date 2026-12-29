use super::document::Page;
use crate::theme;
use egui::{pos2, vec2, Color32, Context, Painter, Rect, Shape, Stroke, TextureHandle};
use std::collections::HashMap;

macro_rules! screenshots {
    ($($file:literal),+ $(,)?) => {
        const SCREENSHOTS: &[(&str, &[u8])] = &[
            $((concat!("screenshots/", $file), include_bytes!(concat!("../../../../docs/screenshots/", $file)))),+
        ];
    };
}

screenshots! {
    "aria-editor.webp", "arrangement.webp", "channel-eq.webp", "media-browser.webp",
    "mixer.webp", "piano-roll.webp", "plugin-manager.webp", "smart-tempo.webp",
    "start-screen.webp", "step-sequencer.webp",
}

#[derive(Default)]
pub(super) struct Images {
    textures: HashMap<String, Option<TextureHandle>>,
}

impl Images {
    pub(super) fn bytes(name: &str) -> Option<&'static [u8]> {
        if name == "mark" {
            Some(crate::APP_ICON_PNG)
        } else {
            SCREENSHOTS
                .iter()
                .find(|(path, _)| *path == name)
                .map(|(_, bytes)| *bytes)
        }
    }

    pub(super) fn texture(&mut self, ctx: &Context, name: &str) -> Option<&TextureHandle> {
        if !self.textures.contains_key(name) {
            let texture = match Self::bytes(name).map(image::load_from_memory) {
                Some(Ok(image)) => {
                    let rgba = image.into_rgba8();
                    let pixels = egui::ColorImage::from_rgba_unmultiplied(
                        [rgba.width() as usize, rgba.height() as usize],
                        &rgba,
                    );
                    Some(ctx.load_texture(
                        format!("manual/{name}"),
                        pixels,
                        egui::TextureOptions::LINEAR,
                    ))
                }
                Some(Err(error)) => {
                    tracing::warn!(name, %error, "cannot decode bundled manual image");
                    None
                }
                None => {
                    tracing::warn!(name, "missing bundled manual image");
                    None
                }
            };
            self.textures.insert(name.to_owned(), texture);
        }
        self.textures.get(name).and_then(Option::as_ref)
    }
}

#[allow(dead_code)]
pub(super) fn thumbnail(p: &Painter, rect: Rect, page: Page) {
    p.rect_filled(rect, 6, theme::active_tokens().canvas_bg);
    p.rect_stroke(rect, 6, theme::BORDER_STROKE, egui::StrokeKind::Inside);
    let rect = rect.shrink(7.0);
    let at = |x: f32, y: f32| {
        pos2(
            rect.left() + x * rect.width(),
            rect.top() + y * rect.height(),
        )
    };
    let line = |a: (f32, f32), b: (f32, f32), hue: Color32| {
        p.line_segment([at(a.0, a.1), at(b.0, b.1)], Stroke::new(1.0, hue));
    };
    let block = |x: f32, y: f32, w: f32, h: f32, hue: Color32| {
        p.rect_filled(Rect::from_min_max(at(x, y), at(x + w, y + h)), 2, hue);
    };
    let curve = |points: &[(f32, f32)], hue| {
        p.add(Shape::line(
            points.iter().map(|&(x, y)| at(x, y)).collect(),
            Stroke::new(1.5, hue),
        ));
    };

    match page {
        Page::Recording => {
            for y in [0.28, 0.62] {
                line((0.0, y), (1.0, y), theme::active_tokens().grid_line);
            }
            for x in [0.18, 0.43, 0.68, 0.93] {
                line((x, 0.0), (x, 1.0), theme::active_tokens().grid_line);
            }
            for (y, hue) in [
                (0.08, theme::ACCENT_CYAN),
                (0.42, theme::accent()),
                (0.76, theme::ACCENT_VIOLET),
            ] {
                block(0.0, y, 0.12, 0.16, hue);
            }
            block(0.20, 0.06, 0.48, 0.20, theme::TRACK_TEAL);
            block(0.72, 0.06, 0.24, 0.20, theme::TRACK_TEAL);
            block(0.36, 0.40, 0.53, 0.20, theme::ALLOY_BLUE);
            block(0.22, 0.74, 0.28, 0.20, theme::TRACK_VIOLET);
            block(0.55, 0.74, 0.41, 0.20, theme::TRACK_VIOLET);
            line((0.53, 0.0), (0.53, 1.0), theme::ACCENT_AMBER);
        }
        Page::Midi => {
            for i in 0..6 {
                let y = i as f32 / 6.0;
                line((0.0, y), (1.0, y), theme::active_tokens().grid_line);
                block(
                    0.0,
                    y + 0.016,
                    if i % 3 == 1 { 0.08 } else { 0.15 },
                    0.13,
                    theme::TEXT_MUTED,
                );
            }
            for x in [0.20, 0.40, 0.60, 0.80, 1.0] {
                line((x, 0.0), (x, 1.0), theme::active_tokens().grid_line);
            }
            for (x, y, w) in [
                (0.23, 0.69, 0.16),
                (0.34, 0.53, 0.19),
                (0.48, 0.36, 0.19),
                (0.61, 0.20, 0.14),
                (0.77, 0.36, 0.19),
                (0.77, 0.70, 0.14),
            ] {
                block(x, y, w, 0.105, theme::accent());
            }
        }
        Page::Aria => {
            for y in [0.2, 0.4, 0.6, 0.8] {
                line((0.0, y), (1.0, y), theme::active_tokens().grid_line);
            }
            for (x, y, w) in [(0.04, 0.64, 0.24), (0.32, 0.43, 0.30), (0.65, 0.18, 0.31)] {
                block(x, y, w, 0.14, theme::TRACK_VIOLET);
            }
            curve(
                &[
                    (0.04, 0.80),
                    (0.12, 0.64),
                    (0.23, 0.70),
                    (0.31, 0.58),
                    (0.36, 0.46),
                    (0.45, 0.49),
                    (0.51, 0.42),
                    (0.59, 0.52),
                    (0.69, 0.26),
                    (0.76, 0.27),
                    (0.82, 0.18),
                    (0.87, 0.28),
                    (0.92, 0.20),
                    (0.97, 0.24),
                ],
                theme::ALLOY_CYAN,
            );
        }
        Page::Mixing => {
            for (x, y, meter) in [(0.08, 0.38, 0.64), (0.20, 0.22, 0.45), (0.32, 0.58, 0.70)] {
                block(x, 0.05, 0.025, 0.90, theme::active_tokens().border);
                block(x - 0.03, y, 0.085, 0.11, theme::TEXT_MUTED);
                block(x + 0.04, meter, 0.025, 0.95 - meter, theme::ACCENT_EMERALD);
            }
            block(0.44, 0.08, 0.56, 0.85, theme::active_tokens().chrome_bg);
            line((0.44, 0.55), (1.0, 0.55), theme::active_tokens().border);
            curve(
                &[
                    (0.45, 0.70),
                    (0.52, 0.55),
                    (0.62, 0.55),
                    (0.70, 0.34),
                    (0.76, 0.28),
                    (0.86, 0.49),
                    (0.98, 0.55),
                ],
                theme::ACCENT_AMBER,
            );
            p.circle_filled(at(0.76, 0.28), 2.2, theme::ACCENT_AMBER);
        }
        Page::Plugins => {
            for (y, hue) in [
                (0.02, theme::ACCENT_CYAN),
                (0.35, theme::ACCENT_VIOLET),
                (0.68, theme::ACCENT_EMERALD),
            ] {
                block(0.02, y, 0.96, 0.28, theme::active_tokens().well_bg);
                p.circle_filled(at(0.12, y + 0.14), 2.1, hue);
                block(0.22, y + 0.11, 0.34, 0.06, theme::TEXT_MUTED);
                for x in [0.72, 0.85] {
                    p.circle_stroke(at(x, y + 0.14), 3.2, Stroke::new(1.0, theme::TEXT_MUTED));
                }
            }
        }
        Page::Files => {
            for (col, rows) in [(0.01, 3), (0.35, 4), (0.70, 3)] {
                if col > 0.02 {
                    line((col - 0.035, 0.0), (col - 0.035, 1.0), theme::active_tokens().border);
                }
                for row in 0..rows {
                    let y = 0.05 + row as f32 * 0.24;
                    if row == 1 {
                        block(col, y - 0.035, 0.29, 0.19, theme::TRACK_COBALT);
                    }
                    block(
                        col + 0.025,
                        y,
                        0.055,
                        0.105,
                        if row == 1 {
                            theme::MIDI_OUT_ARROW
                        } else {
                            theme::TEXT_MUTED
                        },
                    );
                    block(
                        col + 0.105,
                        y + 0.038,
                        0.15 - 0.018 * row as f32,
                        0.045,
                        theme::TEXT_MUTED,
                    );
                }
            }
        }
        _ => {
            p.line_segment(
                [
                    rect.left_center(),
                    rect.left_center() + vec2(rect.width(), 0.0),
                ],
                theme::BORDER_STROKE,
            );
        }
    }
}

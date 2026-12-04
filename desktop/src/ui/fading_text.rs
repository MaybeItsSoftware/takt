//! Single-line text that fades out on its right edge when constrained, rather
//! than clipping sharply mid-glyph.
//!
//! Because fading is painted per glyph via alpha on the already-shaped
//! `ShapedLine`, it blends cleanly over any row background (normal, selected,
//! hovered, translucent, or dark/light themes) with native kerning intact.

use crate::ui::zoom::px;
use gpui::{
    App, AvailableSpace, Bounds, ContentMask, Element, ElementId, GlobalElementId, Hsla,
    InspectorElementId, IntoElement, LayoutId, Pixels, ShapedLine, SharedString,
    StrikethroughStyle, Style, Window, point, size,
};

const DEFAULT_FADE_WIDTH: f32 = 32.;
const FADE_CURVE_EXPONENT: f32 = 1.35;

/// Single-line text that renders at full opacity when it fits and fades out
/// smoothly on the right edge when its layout box is narrower than its shaped
/// width.
pub(super) struct FadingText {
    text: SharedString,
    fade_width: Pixels,
    keep_start_crisp: bool,
}

impl FadingText {
    /// Primary text (e.g. a task title): keeps the leading half crisp even in
    /// a very narrow container while fading smoothly on the right.
    pub(super) fn primary(text: impl Into<SharedString>) -> Self {
        Self::new(text, true)
    }

    /// Secondary text (e.g. parent trail, list, or reason): as available width
    /// shrinks below the fade ramp, the whole stub dissolves smoothly to zero
    /// opacity rather than leaving a stark orphaned character.
    pub(super) fn secondary(text: impl Into<SharedString>) -> Self {
        Self::new(text, false)
    }

    fn new(text: impl Into<SharedString>, keep_start_crisp: bool) -> Self {
        let raw: SharedString = text.into();
        let text = if raw.contains(['\n', '\r']) {
            raw.replace(['\n', '\r'], " ").into()
        } else {
            raw
        };
        Self {
            text,
            fade_width: px(DEFAULT_FADE_WIDTH),
            keep_start_crisp,
        }
    }
}

pub(super) struct FadingTextState {
    shaped: ShapedLine,
    line_height: Pixels,
    color: Hsla,
    strikethrough: Option<StrikethroughStyle>,
}

impl Element for FadingText {
    type RequestLayoutState = FadingTextState;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        _cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let text_style = window.text_style();
        let font_size = text_style.font_size.to_pixels(window.rem_size());
        let line_height = text_style
            .line_height
            .to_pixels(font_size.into(), window.rem_size());
        let run = text_style.to_run(self.text.len());
        let color = run.color;
        let strikethrough = run.strikethrough;
        let shaped = window
            .text_system()
            .shape_line(self.text.clone(), font_size, &[run], None);
        let natural_width = shaped.width.ceil();

        let layout_id = window.request_measured_layout(
            Style::default(),
            move |known_dimensions, available_space, _, _| {
                let width = known_dimensions
                    .width
                    .unwrap_or_else(|| match available_space.width {
                        AvailableSpace::Definite(w) => natural_width.min(w.max(gpui::px(0.))),
                        AvailableSpace::MinContent => gpui::px(0.),
                        AvailableSpace::MaxContent => natural_width,
                    });
                let height = known_dimensions.height.unwrap_or(line_height);
                size(width, height)
            },
        );

        (
            layout_id,
            FadingTextState {
                shaped,
                line_height,
                color,
                strikethrough,
            },
        )
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let available = bounds.size.width;
        if state.shaped.text.is_empty() || available <= gpui::px(0.5) {
            return;
        }
        // Small slack absorbs subpixel rounding and the negligible shrink
        // ratio from high-priority flex siblings so fitting text stays crisp.
        if state.shaped.width <= available + gpui::px(0.5) {
            let _ = state
                .shaped
                .paint(bounds.origin, state.line_height, window, cx);
            return;
        }

        let avail_f = f32::from(available);
        let fade_w_f = f32::from(self.fade_width);
        let padding_top = (state.line_height - state.shaped.ascent - state.shaped.descent) / 2.;
        let baseline_offset = point(gpui::px(0.), padding_top + state.shaped.ascent);
        let mask_bounds = Bounds::new(
            point(bounds.origin.x, bounds.origin.y - px(4.)),
            size(available, bounds.size.height + px(8.)),
        );

        window.with_content_mask(
            Some(ContentMask {
                bounds: mask_bounds,
            }),
            |window| {
                let runs = &state.shaped.runs;
                for (run_ix, run) in runs.iter().enumerate() {
                    for (glyph_ix, glyph) in run.glyphs.iter().enumerate() {
                        let gx = glyph.position.x;
                        if gx >= available {
                            break;
                        }
                        let next_x = run
                            .glyphs
                            .get(glyph_ix + 1)
                            .map(|g| g.position.x)
                            .or_else(|| {
                                runs[run_ix + 1..]
                                    .iter()
                                    .find_map(|r| r.glyphs.first().map(|g| g.position.x))
                            })
                            .unwrap_or(state.shaped.width);
                        let gw = (next_x - gx).max(gpui::px(0.));
                        let mid = f32::from(gx + gw * 0.5);
                        let alpha = fade_alpha(mid, avail_f, fade_w_f, self.keep_start_crisp);
                        if alpha <= 0.005 {
                            continue;
                        }
                        if glyph.is_emoji {
                            if alpha > 0.25 && gx + gw <= available + gpui::px(2.) {
                                let _ = window.paint_emoji(
                                    bounds.origin + glyph.position + baseline_offset,
                                    run.font_id,
                                    glyph.id,
                                    state.shaped.font_size,
                                );
                            }
                        } else {
                            let _ = window.paint_glyph(
                                bounds.origin + glyph.position + baseline_offset,
                                run.font_id,
                                glyph.id,
                                state.shaped.font_size,
                                state.color.opacity(alpha),
                            );
                        }
                    }
                }

                if let Some(strike) = state.strikethrough {
                    let strike_color = strike.color.unwrap_or(state.color);
                    let strike_y =
                        bounds.origin.y + (((state.shaped.ascent * 0.5) + baseline_offset.y) * 0.5);
                    let eff_fade = if self.keep_start_crisp {
                        fade_w_f.min(avail_f * 0.5)
                    } else {
                        fade_w_f
                    };
                    let solid_end = (avail_f - eff_fade).clamp(0.0, avail_f);
                    if solid_end > 0.5 {
                        window.paint_strikethrough(
                            point(bounds.origin.x, strike_y),
                            gpui::px(solid_end),
                            &StrikethroughStyle {
                                color: Some(strike_color),
                                thickness: strike.thickness,
                            },
                        );
                    }
                    let fade_span = avail_f - solid_end;
                    if fade_span > 0.5 {
                        const SEGMENTS: usize = 8;
                        let step = fade_span / SEGMENTS as f32;
                        for i in 0..SEGMENTS {
                            let x0 = solid_end + step * i as f32;
                            let alpha = fade_alpha(
                                x0 + step * 0.5,
                                avail_f,
                                fade_w_f,
                                self.keep_start_crisp,
                            );
                            if alpha <= 0.005 {
                                continue;
                            }
                            window.paint_strikethrough(
                                point(bounds.origin.x + gpui::px(x0), strike_y),
                                gpui::px(step),
                                &StrikethroughStyle {
                                    color: Some(strike_color.opacity(alpha)),
                                    thickness: strike.thickness,
                                },
                            );
                        }
                    }
                }
            },
        );
    }
}

impl IntoElement for FadingText {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

/// Opacity multiplier in `[0.0, 1.0]` for a glyph centered at `x` inside a
/// container of width `available` with a right-edge fade ramp of `fade_width`.
fn fade_alpha(x: f32, available: f32, fade_width: f32, keep_start_crisp: bool) -> f32 {
    if available <= 0.0 || x >= available {
        return 0.0;
    }
    let eff_fade = if keep_start_crisp {
        fade_width.min(available * 0.5)
    } else {
        fade_width
    };
    if eff_fade <= 0.01 {
        return 0.0;
    }
    let fade_start = available - eff_fade;
    if x <= fade_start {
        return 1.0;
    }
    let progress = ((x - fade_start) / eff_fade).clamp(0.0, 1.0);
    (1.0 - progress).powf(FADE_CURVE_EXPONENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fade_stays_solid_before_ramp_and_reaches_zero_at_edge() {
        assert_eq!(fade_alpha(10.0, 100.0, 32.0, true), 1.0);
        assert_eq!(fade_alpha(68.0, 100.0, 32.0, true), 1.0);
        let mid = fade_alpha(84.0, 100.0, 32.0, true);
        assert!(mid > 0.3 && mid < 0.5, "mid fade was {mid}");
        assert_eq!(fade_alpha(100.0, 100.0, 32.0, true), 0.0);
        assert_eq!(fade_alpha(105.0, 100.0, 32.0, true), 0.0);
    }

    #[test]
    fn primary_keeps_leading_half_crisp_when_narrow() {
        // 20px box with 32px default fade -> clamps fade to 10px so 0..10 stays crisp.
        assert_eq!(fade_alpha(5.0, 20.0, 32.0, true), 1.0);
        assert_eq!(fade_alpha(10.0, 20.0, 32.0, true), 1.0);
        assert!(fade_alpha(15.0, 20.0, 32.0, true) < 0.5);
    }

    #[test]
    fn secondary_dissolves_smoothly_when_squeezed_narrow() {
        // 16px box with 32px fade -> fade_start is -16, so even x=0 is dimmed.
        let at_start = fade_alpha(0.0, 16.0, 32.0, false);
        assert!(at_start > 0.3 && at_start < 0.5, "at_start was {at_start}");
        // Almost gone at 2px available.
        let tiny = fade_alpha(1.0, 2.0, 32.0, false);
        assert!(tiny < 0.02, "tiny stub was {tiny}");
    }
}

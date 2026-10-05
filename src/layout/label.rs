//! Labels: compositor-drawn strips along the edges of a tile.
//!
//! Labels take space from the window the way the border does. Everything that converts between
//! window and tile sizes goes through [`Insets`].

use std::cell::RefCell;
use std::collections::BTreeMap;

use anyhow::Result;
use niri_config::{
    Color, CornerRadius, GradientInterpolation, Label, LabelSide, Labels, VerticalText,
};
use pango::FontDescription;
use pangocairo::cairo::{Context, Format, ImageSurface};
use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::element::Kind;
use smithay::backend::renderer::gles::{GlesRenderer, GlesTexture};
use smithay::utils::{Logical, Point, Rectangle, Size, Transform};

use super::collapsed_column::visible_graphemes;
use crate::niri_render_elements;
use crate::render_helpers::border::BorderRenderElement;
use crate::render_helpers::primary_gpu_texture::PrimaryGpuTextureRenderElement;
use crate::render_helpers::renderer::NiriRenderer;
use crate::render_helpers::solid_color::{SolidColorBuffer, SolidColorRenderElement};
use crate::render_helpers::texture::{TextureBuffer, TextureRenderElement};
use crate::render_helpers::RenderCtx;
use crate::utils::{round_logical_in_physical, round_logical_in_physical_max1};

/// Space before and after a label's text, along the strip.
const TEXT_PADDING: f64 = 6.;

/// Length of a color-only label, in multiples of the color-only strip thickness.
const COLOR_ONLY_LENGTH_FACTOR: f64 = 4.;

/// Space between the tile edges and the window, per side.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Insets {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

impl Insets {
    pub fn horizontal(&self) -> f64 {
        self.left + self.right
    }

    pub fn vertical(&self) -> f64 {
        self.top + self.bottom
    }

    pub fn is_zero(&self) -> bool {
        *self == Self::default()
    }

    pub fn side(&self, side: LabelSide) -> f64 {
        match side {
            LabelSide::Top => self.top,
            LabelSide::Bottom => self.bottom,
            LabelSide::Left => self.left,
            LabelSide::Right => self.right,
        }
    }

    pub fn side_mut(&mut self, side: LabelSide) -> &mut f64 {
        match side {
            LabelSide::Top => &mut self.top,
            LabelSide::Bottom => &mut self.bottom,
            LabelSide::Left => &mut self.left,
            LabelSide::Right => &mut self.right,
        }
    }
}

/// Border width as tiles use it: zero when off, otherwise rounded to physical pixels.
pub fn border_width(border: &niri_config::Border, scale: f64) -> f64 {
    if border.off {
        0.
    } else {
        round_logical_in_physical_max1(scale, border.width)
    }
}

/// Insets of a tile in normal sizing mode: the border on all sides, plus one label strip per edge
/// that has labels.
///
/// `border_width` is zero when the border is off, and already rounded to physical pixels. Labels
/// on `skip_side` are left out: a tab strip shows them instead.
pub fn normal_insets(
    config: &Labels,
    border_width: f64,
    labels: &[Label],
    skip_side: Option<LabelSide>,
    scale: f64,
) -> Insets {
    let mut strips = strip_insets(config, labels, scale);
    if let Some(side) = skip_side {
        *strips.side_mut(side) = 0.;
    }
    Insets {
        top: border_width + strips.top,
        right: border_width + strips.right,
        bottom: border_width + strips.bottom,
        left: border_width + strips.left,
    }
}

/// Thickness of the label strip along each edge, rounded to physical pixels.
pub fn strip_insets(config: &Labels, labels: &[Label], scale: f64) -> Insets {
    let strip = |side| round_logical_in_physical_max1(scale, strip_thickness(config, labels, side));
    Insets {
        top: strip(LabelSide::Top),
        right: strip(LabelSide::Right),
        bottom: strip(LabelSide::Bottom),
        left: strip(LabelSide::Left),
    }
}

/// Unrounded thickness of the strip along `side`.
///
/// Zero without labels, the text height if any label on the edge has text, and the color-only
/// height otherwise.
pub fn strip_thickness(config: &Labels, labels: &[Label], side: LabelSide) -> f64 {
    let mut on_side = labels.iter().filter(|label| label.side == side).peekable();
    if on_side.peek().is_none() {
        0.
    } else if on_side.any(has_text) {
        config.text_height
    } else {
        config.color_only_height
    }
}

/// Whether the label shows text. Empty text counts as none.
pub fn has_text(label: &Label) -> bool {
    label.text.as_deref().is_some_and(|text| !text.is_empty())
}

/// Effective labels: `rule_labels` overridden by `ipc_labels` with the same key, sorted by side,
/// priority and key.
pub fn effective_labels(rule_labels: &[Label], ipc_labels: &BTreeMap<String, Label>) -> Vec<Label> {
    let mut labels: Vec<Label> = rule_labels
        .iter()
        .filter(|label| !ipc_labels.contains_key(&label.key))
        .cloned()
        .chain(ipc_labels.values().cloned())
        .collect();
    labels.sort_by(|a, b| (a.side, a.priority, &a.key).cmp(&(b.side, b.priority, &b.key)));
    labels
}

niri_render_elements! {
    LabelRenderElement => {
        SolidColor = SolidColorRenderElement,
        Gradient = BorderRenderElement,
        Text = PrimaryGpuTextureRenderElement,
    }
}

/// Where and how to draw the label strips of a tile.
#[derive(Debug)]
pub struct StripsParams<'a> {
    pub config: &'a Labels,
    pub labels: &'a [Label],
    /// Side whose labels aren't drawn here, because a tab strip shows them.
    pub skip_side: Option<LabelSide>,
    /// Animated tile size.
    pub tile_size: Size<f64, Logical>,
    /// Width of the visible border, zero if none.
    pub border_width: f64,
    /// Corner radius of the window, as currently drawn.
    pub window_radius: CornerRadius,
    pub is_active: bool,
    pub scale: f64,
}

/// Labels of one tab in a tab strip.
#[derive(Debug)]
pub struct TabLabels<'a> {
    /// Labels of the tab's window; those on the strip's side show.
    pub labels: &'a [Label],
    /// Color of a tab without labels on the strip's side, as the tab indicator would draw it.
    pub fallback: Color,
    /// How many times the inactive-window transformation applies to the tab's colors.
    pub dim_level: u8,
}

/// Where and how to draw a tab strip: the labels of each tab's window on one side, one equal
/// segment per tab, in place of the tab indicator.
#[derive(Debug)]
pub struct TabStripParams<'a> {
    pub config: &'a Labels,
    pub side: LabelSide,
    /// The whole strip.
    pub strip: Rectangle<f64, Logical>,
    /// Space between tabs.
    pub gap: f64,
    pub scale: f64,
}

/// Thickness of a tab strip along `side` for tabs with these labels, rounded to physical pixels;
/// zero if no tab has labels on that side.
pub fn tab_strip_thickness<'a>(
    config: &Labels,
    tab_labels: impl IntoIterator<Item = &'a [Label]>,
    side: LabelSide,
    scale: f64,
) -> f64 {
    let mut thickness = 0.;
    for labels in tab_labels {
        let mut on_side = labels.iter().filter(|label| label.side == side).peekable();
        if on_side.peek().is_none() {
            continue;
        }
        if on_side.any(has_text) {
            thickness = config.text_height;
            break;
        }
        thickness = config.color_only_height;
    }
    round_logical_in_physical_max1(scale, thickness)
}

/// Splits a tab strip into `count` tabs of equal length with `gap` between them. Boundaries fall
/// on physical pixels.
pub fn tab_rects(
    strip: Rectangle<f64, Logical>,
    side: LabelSide,
    count: usize,
    gap: f64,
    scale: f64,
) -> Vec<Rectangle<f64, Logical>> {
    let vertical = matches!(side, LabelSide::Left | LabelSide::Right);
    let (start, length) = if vertical {
        (strip.loc.y, strip.size.h)
    } else {
        (strip.loc.x, strip.size.w)
    };
    let gap = round_logical_in_physical(scale, gap);
    let tab_len = ((length - gap * (count as f64 - 1.)) / count as f64).max(0.);

    (0..count)
        .map(|idx| {
            let from = start + idx as f64 * (tab_len + gap);
            let a = if idx == 0 {
                start
            } else {
                round_logical_in_physical(scale, from)
            };
            let b = if idx + 1 == count {
                start + length
            } else {
                round_logical_in_physical(scale, from + tab_len)
            };
            span_rect(strip, vertical, a, b.max(a))
        })
        .collect()
}

/// The part of `strip` from `a` to `b` along it.
fn span_rect(
    strip: Rectangle<f64, Logical>,
    vertical: bool,
    a: f64,
    b: f64,
) -> Rectangle<f64, Logical> {
    if vertical {
        Rectangle::new(
            Point::from((strip.loc.x, a)),
            Size::from((strip.size.w, b - a)),
        )
    } else {
        Rectangle::new(
            Point::from((a, strip.loc.y)),
            Size::from((b - a, strip.size.h)),
        )
    }
}

/// Render state of a tile's label strips.
///
/// Segment elements persist between frames, so that unchanged strips cause no damage. Text is
/// rendered once per label into a texture at its natural length, and cropped to its segment.
#[derive(Debug, Default)]
pub struct LabelStrips {
    segments: RefCell<Vec<Segment>>,
    texts: RefCell<Vec<CachedText>>,
}

#[derive(Debug)]
struct Segment {
    buffer: SolidColorBuffer,
    border: BorderRenderElement,
}

/// How text runs along a strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TextOrientation {
    Horizontal,
    /// Upright graphemes, one per row.
    Stacked,
    /// Turned counterclockwise: reads bottom to top, letter tops facing left.
    RotatedLeft,
    /// Turned clockwise: reads top to bottom, letter tops facing right.
    RotatedRight,
}

impl TextOrientation {
    fn new(side: LabelSide, vertical_text: VerticalText) -> Self {
        match (side, vertical_text) {
            (LabelSide::Top | LabelSide::Bottom, _) => Self::Horizontal,
            (_, VerticalText::Stacked) => Self::Stacked,
            (LabelSide::Left, VerticalText::Rotated) => Self::RotatedLeft,
            (LabelSide::Right, VerticalText::Rotated) => Self::RotatedRight,
        }
    }

    fn is_vertical(self) -> bool {
        self != Self::Horizontal
    }
}

#[derive(Debug, Clone, PartialEq)]
struct TextKey {
    text: String,
    font: String,
    /// Strip thickness: the texture's height, or its width for vertical text.
    thickness: f64,
    orientation: TextOrientation,
    scale: f64,
    dark_text: bool,
}

#[derive(Debug)]
struct CachedText {
    key: TextKey,
    texture: TextureBuffer<GlesTexture>,
    used: bool,
}

/// One label's share of a strip, relative to the tile.
#[derive(Debug, PartialEq)]
struct SegmentLayout {
    /// The visible part, where the text goes.
    strip: Rectangle<f64, Logical>,
    /// Area of the element: the strip, extended under the window by the window's corner radius.
    rect: Rectangle<f64, Logical>,
}

impl LabelStrips {
    /// Renders the strips at `location`, the tile's top-left corner.
    pub fn render<R: NiriRenderer>(
        &self,
        mut ctx: RenderCtx<R>,
        location: Point<f64, Logical>,
        params: &StripsParams,
        push: &mut dyn FnMut(LabelRenderElement),
    ) {
        let StripsParams {
            config,
            labels,
            tile_size,
            border_width,
            window_radius,
            scale,
            ..
        } = *params;

        let has_border_shader = BorderRenderElement::has_shader(ctx.renderer);
        let mut segments = self.segments.borrow_mut();
        let mut texts = self.texts.borrow_mut();
        for text in texts.iter_mut() {
            text.used = false;
        }

        // Rounded segments are clipped to the area inside the border, with the window's corner
        // radius, so that they meet the border's inner corners exactly.
        let inner = inner_rect(tile_size, border_width);

        let mut strips = strip_insets(config, labels, scale);
        if let Some(side) = params.skip_side {
            *strips.side_mut(side) = 0.;
        }
        let mut segment_idx = 0;
        // Elements pushed first draw on top. Vertical strips go on top of the horizontal strips'
        // extension under the window, which would otherwise show next to the window.
        for side in [
            LabelSide::Left,
            LabelSide::Right,
            LabelSide::Top,
            LabelSide::Bottom,
        ] {
            let thickness = strips.side(side);
            if thickness == 0. {
                continue;
            }

            let orientation = TextOrientation::new(side, config.vertical_text);
            let on_side = labels.iter().filter(|l| l.side == side);
            let transform = |color| transform_color(config, color, params.is_active);
            let items = resolve_items(
                config,
                on_side,
                transform,
                thickness,
                orientation,
                scale,
                &mut texts,
                ctx.as_gles().renderer,
            );
            let mins = item_mins(config, &items, orientation);

            let layouts = layout_segments(params, strips, side, &mins);
            for (layout, (color, texture)) in layouts.into_iter().zip(items) {
                let segment = next_segment(&mut segments, &mut segment_idx);

                // Text goes on top of its segment, so push it first.
                if let Some(texture) = texture {
                    push_text(texture, location, &layout, orientation, scale, push);
                }

                let rect = layout.rect;
                let elem =
                    if has_border_shader && touches_rounded_corner(rect, inner, window_radius) {
                        let geometry = Rectangle::new(inner.loc - rect.loc, inner.size);
                        segment.border.update(
                            rect.size,
                            geometry,
                            GradientInterpolation::default(),
                            color,
                            color,
                            0.,
                            geometry,
                            0.,
                            window_radius,
                            scale as f32,
                            1.,
                        );
                        LabelRenderElement::from(
                            segment.border.clone().with_location(location + rect.loc),
                        )
                    } else {
                        solid_element(segment, rect, color, location)
                    };
                push(elem);
            }
        }

        segments.truncate(segment_idx);
        texts.retain(|text| text.used);
    }

    /// Renders a tab strip at `location`, which `params.strip` is relative to.
    pub fn render_tabs<R: NiriRenderer>(
        &self,
        mut ctx: RenderCtx<R>,
        location: Point<f64, Logical>,
        params: &TabStripParams,
        tabs: &[TabLabels],
        push: &mut dyn FnMut(LabelRenderElement),
    ) {
        let TabStripParams {
            config,
            side,
            strip,
            gap,
            scale,
        } = *params;

        let mut segments = self.segments.borrow_mut();
        let mut texts = self.texts.borrow_mut();
        for text in texts.iter_mut() {
            text.used = false;
        }

        let vertical = matches!(side, LabelSide::Left | LabelSide::Right);
        let thickness = if vertical { strip.size.w } else { strip.size.h };
        let orientation = TextOrientation::new(side, config.vertical_text);

        let mut segment_idx = 0;
        let rects = tab_rects(strip, side, tabs.len(), gap, scale);
        for (tab, tab_rect) in tabs.iter().zip(rects) {
            let transform = |mut color| {
                for _ in 0..tab.dim_level {
                    color = transform_color(config, color, false);
                }
                color
            };

            let on_side = tab.labels.iter().filter(|l| l.side == side);
            let mut items = resolve_items(
                config,
                on_side,
                transform,
                thickness,
                orientation,
                scale,
                &mut texts,
                ctx.as_gles().renderer,
            );
            if items.is_empty() {
                items.push((tab.fallback, None));
            }
            let mins = item_mins(config, &items, orientation);

            let along = if vertical {
                (tab_rect.loc.y, tab_rect.loc.y + tab_rect.size.h)
            } else {
                (tab_rect.loc.x, tab_rect.loc.x + tab_rect.size.w)
            };
            let spans = split_lengths(along, &mins, scale);
            for ((a, b), (color, texture)) in spans.into_iter().zip(items) {
                let rect = span_rect(tab_rect, vertical, a, b);
                let segment = next_segment(&mut segments, &mut segment_idx);
                if let Some(texture) = texture {
                    let layout = SegmentLayout { strip: rect, rect };
                    push_text(texture, location, &layout, orientation, scale, push);
                }
                push(solid_element(segment, rect, color, location));
            }
        }

        segments.truncate(segment_idx);
        texts.retain(|text| text.used);
    }
}

/// A label's resolved color, and its text texture if it has text.
type Item = (Color, Option<TextureBuffer<GlesTexture>>);

#[allow(clippy::too_many_arguments)]
fn resolve_items<'a>(
    config: &Labels,
    labels: impl Iterator<Item = &'a Label>,
    transform: impl Fn(Color) -> Color,
    thickness: f64,
    orientation: TextOrientation,
    scale: f64,
    texts: &mut Vec<CachedText>,
    renderer: &mut GlesRenderer,
) -> Vec<Item> {
    labels
        .map(|label| {
            let color = transform(label.color);
            let texture = if has_text(label) {
                let key = TextKey {
                    text: label.text.clone().unwrap_or_default(),
                    font: config.font.clone(),
                    thickness,
                    orientation,
                    scale,
                    dark_text: wants_dark_text(color),
                };
                cached_text(texts, renderer, key)
            } else {
                None
            };
            (color, texture)
        })
        .collect()
}

/// Minimum length of each item along the strip: text labels their measured text, color-only
/// labels a fixed block.
fn item_mins(config: &Labels, items: &[Item], orientation: TextOrientation) -> Vec<f64> {
    items
        .iter()
        .map(|(_, texture)| match texture {
            Some(texture) if orientation.is_vertical() => texture.logical_size().h,
            Some(texture) => texture.logical_size().w,
            None => config.color_only_height * COLOR_ONLY_LENGTH_FACTOR,
        })
        .collect()
}

fn next_segment<'a>(segments: &'a mut Vec<Segment>, segment_idx: &mut usize) -> &'a mut Segment {
    if segments.len() <= *segment_idx {
        segments.push(Segment {
            buffer: SolidColorBuffer::new((0., 0.), [0., 0., 0., 0.]),
            border: BorderRenderElement::empty(),
        });
    }
    let segment = &mut segments[*segment_idx];
    *segment_idx += 1;
    segment
}

fn solid_element(
    segment: &mut Segment,
    rect: Rectangle<f64, Logical>,
    color: Color,
    location: Point<f64, Logical>,
) -> LabelRenderElement {
    segment.buffer.update(rect.size, color);
    LabelRenderElement::from(SolidColorRenderElement::from_buffer(
        &segment.buffer,
        location + rect.loc,
        1.,
        Kind::Unspecified,
    ))
}

/// The area inside the border, relative to the tile.
fn inner_rect(tile_size: Size<f64, Logical>, border_width: f64) -> Rectangle<f64, Logical> {
    Rectangle::new(
        Point::from((border_width, border_width)),
        Size::from((
            (tile_size.w - border_width * 2.).max(0.),
            (tile_size.h - border_width * 2.).max(0.),
        )),
    )
}

/// Whether `rect` reaches into a rounded corner of `inner`.
fn touches_rounded_corner(
    rect: Rectangle<f64, Logical>,
    inner: Rectangle<f64, Logical>,
    radius: CornerRadius,
) -> bool {
    let (x0, y0) = (inner.loc.x, inner.loc.y);
    let (x1, y1) = (x0 + inner.size.w, y0 + inner.size.h);
    let corner = |r: f32, x: f64, y: f64| {
        let r = f64::from(r);
        r > 0. && rect.overlaps(Rectangle::new(Point::from((x, y)), Size::from((r, r))))
    };
    corner(radius.top_left, x0, y0)
        || corner(radius.top_right, x1 - f64::from(radius.top_right), y0)
        || corner(
            radius.bottom_right,
            x1 - f64::from(radius.bottom_right),
            y1 - f64::from(radius.bottom_right),
        )
        || corner(radius.bottom_left, x0, y1 - f64::from(radius.bottom_left))
}

/// Splits a strip into one segment per label: each label gets its minimum length, and the rest
/// is shared out equally. If even the minimums don't fit, they shrink proportionally.
///
/// Top and bottom strips span the full width inside the border; left and right strips fit
/// between them.
fn layout_segments(
    params: &StripsParams,
    strips: Insets,
    side: LabelSide,
    mins: &[f64],
) -> Vec<SegmentLayout> {
    let StripsParams {
        tile_size,
        border_width,
        window_radius: r,
        scale,
        ..
    } = *params;

    let inner = inner_rect(tile_size, border_width);
    let (x0, y0) = (inner.loc.x, inner.loc.y);
    let (x1, y1) = (x0 + inner.size.w, y0 + inner.size.h);
    let between_y = (y0 + strips.top, (y1 - strips.bottom).max(y0 + strips.top));

    // The strip as a whole, as (start, end) along its length and (start, end) across it.
    let (along, across) = match side {
        LabelSide::Top => ((x0, x1), (y0, y0 + strips.top)),
        LabelSide::Bottom => ((x0, x1), (y1 - strips.bottom, y1)),
        LabelSide::Left => (between_y, (x0, x0 + strips.left)),
        LabelSide::Right => (between_y, (x1 - strips.right, x1)),
    };

    // Extend each strip under the window by the window's corner radius, so that rounded window
    // corners show the label color rather than a gap.
    let extend = |a: f32, b: f32| round_logical_in_physical(scale, f64::from(a.max(b)));
    let extend = match side {
        LabelSide::Top => extend(r.top_left, r.top_right),
        LabelSide::Bottom => extend(r.bottom_left, r.bottom_right),
        LabelSide::Left => extend(r.top_left, r.bottom_left),
        LabelSide::Right => extend(r.top_right, r.bottom_right),
    };

    let spans = split_lengths(along, mins, scale);
    let mut rv = Vec::with_capacity(spans.len());
    for (start, end) in spans {
        let len = (end - start).max(0.);
        let thickness = across.1 - across.0;

        let (strip, rect) = match side {
            LabelSide::Top | LabelSide::Bottom => {
                let strip =
                    Rectangle::new(Point::from((start, across.0)), Size::from((len, thickness)));
                let mut rect = strip;
                rect.size.h += extend;
                if side == LabelSide::Bottom {
                    rect.loc.y -= extend;
                }
                (strip, rect)
            }
            LabelSide::Left | LabelSide::Right => {
                let strip =
                    Rectangle::new(Point::from((across.0, start)), Size::from((thickness, len)));
                let mut rect = strip;
                rect.size.w += extend;
                if side == LabelSide::Right {
                    rect.loc.x -= extend;
                }
                (strip, rect)
            }
        };
        rv.push(SegmentLayout { strip, rect });
    }
    rv
}

/// Splits the span `along` into one span per minimum length: each gets its minimum, and the rest
/// is shared out equally. If even the minimums don't fit, they shrink proportionally.
fn split_lengths(along: (f64, f64), mins: &[f64], scale: f64) -> Vec<(f64, f64)> {
    let length = (along.1 - along.0).max(0.);
    let total_min: f64 = mins.iter().sum();
    let lengths: Vec<f64> = if total_min <= length {
        let extra = (length - total_min) / mins.len() as f64;
        mins.iter().map(|min| min + extra).collect()
    } else {
        mins.iter().map(|min| min * length / total_min).collect()
    };

    let count = lengths.len();
    let mut start = along.0;
    let mut acc = along.0;
    let mut rv = Vec::with_capacity(count);
    for (idx, len) in lengths.into_iter().enumerate() {
        acc += len;
        // Round the boundaries rather than the lengths, so that segments meet without gaps.
        let end = if idx + 1 == count {
            along.1
        } else {
            round_logical_in_physical(scale, acc)
        };
        rv.push((start, end.max(start)));
        start = end;
    }
    rv
}

fn push_text(
    texture: TextureBuffer<GlesTexture>,
    location: Point<f64, Logical>,
    layout: &SegmentLayout,
    orientation: TextOrientation,
    scale: f64,
    push: &mut dyn FnMut(LabelRenderElement),
) {
    let strip = layout.strip;
    let size = texture.logical_size();
    let vertical = orientation.is_vertical();
    let (text_len, strip_len) = if vertical {
        (size.h, strip.size.h)
    } else {
        (size.w, strip.size.w)
    };

    // Center the text in its segment, or crop it at the end of the reading direction if it
    // doesn't fit.
    let (offset, src) = if text_len <= strip_len {
        (
            round_logical_in_physical(scale, (strip_len - text_len) / 2.),
            None,
        )
    } else {
        // Rotated-left text starts at the bottom of its texture.
        let src_start = if orientation == TextOrientation::RotatedLeft {
            text_len - strip_len
        } else {
            0.
        };
        let src = if vertical {
            Rectangle::new(
                Point::from((0., src_start)),
                Size::from((size.w, strip_len)),
            )
        } else {
            Rectangle::new(
                Point::from((src_start, 0.)),
                Size::from((strip_len, size.h)),
            )
        };
        (0., Some(src))
    };

    let offset = if vertical {
        Point::from((0., offset))
    } else {
        Point::from((offset, 0.))
    };
    let elem = TextureRenderElement::from_texture_buffer(
        texture,
        location + strip.loc + offset,
        1.,
        src,
        src.map(|src| src.size),
        Kind::Unspecified,
    );
    push(PrimaryGpuTextureRenderElement(elem).into());
}

fn cached_text(
    texts: &mut Vec<CachedText>,
    renderer: &mut GlesRenderer,
    key: TextKey,
) -> Option<TextureBuffer<GlesTexture>> {
    if let Some(cached) = texts.iter_mut().find(|cached| cached.key == key) {
        cached.used = true;
        return Some(cached.texture.clone());
    }

    let texture = render_text(renderer, &key)
        .map_err(|err| warn!("error rendering label text: {err:?}"))
        .ok()?;
    texts.push(CachedText {
        key,
        texture: texture.clone(),
        used: true,
    });
    Some(texture)
}

/// Renders text into a transparent texture `key.thickness` across, at its natural length plus
/// padding.
fn render_text(renderer: &mut GlesRenderer, key: &TextKey) -> Result<TextureBuffer<GlesTexture>> {
    let mut font = FontDescription::from_string(&key.font);
    if font.size() == 0 {
        font.set_absolute_size(key.thickness * 0.6 * f64::from(pango::SCALE));
    }
    let scale = key.scale;
    let thickness = key.thickness;
    let to_px = |x: f64| (x * scale).round().clamp(1., 16383.) as i32;

    let new_layout = |cr: &Context| {
        let layout = pangocairo::functions::create_layout(cr);
        layout.set_font_description(Some(&font));
        layout.set_single_paragraph_mode(true);
        layout
    };
    let set_color = |cr: &Context| {
        if key.dark_text {
            cr.set_source_rgb(0., 0., 0.);
        } else {
            cr.set_source_rgb(1., 1., 1.);
        }
    };

    // Measure, with the same scale as the final surface.
    let measure_surface = ImageSurface::create(Format::ARgb32, 0, 0)?;
    let measure_cr = Context::new(&measure_surface)?;
    measure_cr.scale(scale, scale);
    let measure = new_layout(&measure_cr);

    let surface = match key.orientation {
        TextOrientation::Horizontal
        | TextOrientation::RotatedLeft
        | TextOrientation::RotatedRight => {
            let text: String = visible_graphemes(&key.text).take(1000).collect();
            measure.set_text(&text);
            let (text_w, text_h) = measure.pixel_size();
            let length = f64::from(text_w) + TEXT_PADDING * 2.;
            // Round up so that the text isn't cut off.
            let length_px = (length * scale).ceil().clamp(1., 16383.) as i32;

            let (w_px, h_px) = if key.orientation == TextOrientation::Horizontal {
                (length_px, to_px(thickness))
            } else {
                (to_px(thickness), length_px)
            };
            let surface = ImageSurface::create(Format::ARgb32, w_px, h_px)?;
            let cr = Context::new(&surface)?;
            cr.scale(scale, scale);
            match key.orientation {
                TextOrientation::RotatedLeft => {
                    cr.translate(0., f64::from(h_px) / scale);
                    cr.rotate(-std::f64::consts::FRAC_PI_2);
                }
                TextOrientation::RotatedRight => {
                    cr.translate(f64::from(w_px) / scale, 0.);
                    cr.rotate(std::f64::consts::FRAC_PI_2);
                }
                _ => (),
            }
            let layout = new_layout(&cr);
            layout.set_text(&text);
            set_color(&cr);
            cr.move_to(TEXT_PADDING, (thickness - f64::from(text_h)) / 2.);
            pangocairo::functions::show_layout(&cr, &layout);
            surface
        }
        TextOrientation::Stacked => {
            let rows: Vec<&str> = visible_graphemes(&key.text).take(500).collect();
            // A uniform row pitch: the height of a line of the whole text.
            measure.set_text(&rows.concat());
            let pitch = f64::from(measure.pixel_size().1);
            let length = pitch * rows.len() as f64 + TEXT_PADDING * 2.;

            let surface = ImageSurface::create(Format::ARgb32, to_px(thickness), to_px(length))?;
            let cr = Context::new(&surface)?;
            cr.scale(scale, scale);
            let layout = new_layout(&cr);
            set_color(&cr);
            for (idx, row) in rows.into_iter().enumerate() {
                layout.set_text(row);
                let (w, _) = layout.pixel_size();
                cr.move_to(
                    (thickness - f64::from(w)) / 2.,
                    TEXT_PADDING + idx as f64 * pitch,
                );
                pangocairo::functions::show_layout(&cr, &layout);
            }
            surface
        }
    };
    drop(measure);
    drop(measure_cr);

    let (w_px, h_px) = (surface.width(), surface.height());
    let data = surface.take_data()?;
    Ok(TextureBuffer::from_memory(
        renderer,
        &data,
        Fourcc::Argb8888,
        (w_px, h_px),
        false,
        scale,
        Transform::Normal,
        Vec::new(),
    )?)
}

/// Applies the inactive-window transformation: desaturate, then dim towards black.
pub(super) fn transform_color(config: &Labels, color: Color, is_active: bool) -> Color {
    if is_active {
        return color;
    }

    let [r, g, b, a] = color.to_array_unpremul();
    let luma = luminance([r, g, b]);
    let desaturate = config.inactive_desaturate.clamp(0., 1.) as f32;
    let dim = 1. - config.inactive_dim.clamp(0., 1.) as f32;
    let apply = |c: f32| (c + (luma - c) * desaturate) * dim;
    Color::new_unpremul(apply(r), apply(g), apply(b), a)
}

fn luminance([r, g, b]: [f32; 3]) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Whether text on this color should be black rather than white.
fn wants_dark_text(color: Color) -> bool {
    let [r, g, b, _] = color.to_array_unpremul();
    luminance([r, g, b]) > 0.5
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(key: &str, side: LabelSide, text: Option<&str>) -> Label {
        Label {
            key: key.to_owned(),
            side,
            color: Color::from_rgba8_unpremul(255, 0, 0, 255),
            text: text.map(str::to_owned),
            priority: 0,
        }
    }

    fn rect(x: f64, y: f64, w: f64, h: f64) -> Rectangle<f64, Logical> {
        Rectangle::new(Point::from((x, y)), Size::from((w, h)))
    }

    #[test]
    fn vertical_strips_fit_between_horizontal_ones() {
        let config = Labels::default();
        let labels = [
            label("a", LabelSide::Top, Some("top")),
            label("b", LabelSide::Bottom, None),
            label("c", LabelSide::Left, None),
            label("d", LabelSide::Right, Some("right")),
        ];
        let params = StripsParams {
            config: &config,
            labels: &labels,
            skip_side: None,
            tile_size: Size::from((200., 300.)),
            border_width: 4.,
            window_radius: CornerRadius {
                top_left: 10.,
                top_right: 0.,
                bottom_right: 0.,
                bottom_left: 6.,
            },
            is_active: true,
            scale: 1.,
        };
        let strips = strip_insets(&config, &labels, 1.);
        assert_eq!(
            strips,
            Insets {
                top: 20.,
                right: 20.,
                bottom: 4.,
                left: 4.
            }
        );

        // Horizontal strips span the inner width and extend under the window.
        assert_eq!(
            layout_segments(&params, strips, LabelSide::Top, &[10.]),
            [SegmentLayout {
                strip: rect(4., 4., 192., 20.),
                rect: rect(4., 4., 192., 30.),
            }]
        );
        assert_eq!(
            layout_segments(&params, strips, LabelSide::Bottom, &[10.]),
            [SegmentLayout {
                strip: rect(4., 292., 192., 4.),
                rect: rect(4., 286., 192., 10.),
            }]
        );
        // Vertical strips fit between them, extended by the larger radius on their side.
        assert_eq!(
            layout_segments(&params, strips, LabelSide::Left, &[10.]),
            [SegmentLayout {
                strip: rect(4., 24., 4., 268.),
                rect: rect(4., 24., 14., 268.),
            }]
        );
        // No rounded corners on the right: no extension.
        assert_eq!(
            layout_segments(&params, strips, LabelSide::Right, &[10.]),
            [SegmentLayout {
                strip: rect(176., 24., 20., 268.),
                rect: rect(176., 24., 20., 268.),
            }]
        );
    }

    #[test]
    fn segments_meet_without_gaps() {
        let config = Labels::default();
        let labels = [];
        let scale = 1.25;
        let params = StripsParams {
            config: &config,
            labels: &labels,
            skip_side: None,
            tile_size: Size::from((203.2, 301.6)),
            border_width: 3.2,
            window_radius: CornerRadius::default(),
            is_active: true,
            scale,
        };
        let strips = Insets {
            top: 20.,
            right: 0.,
            bottom: 0.,
            left: 4.,
        };
        for side in [LabelSide::Top, LabelSide::Left] {
            let segments = layout_segments(&params, strips, side, &[10., 33.3, 5.]);
            assert_eq!(segments.len(), 3);
            for pair in segments.windows(2) {
                let (a, b) = (pair[0].strip, pair[1].strip);
                if side == LabelSide::Top {
                    assert_eq!(a.loc.x + a.size.w, b.loc.x);
                } else {
                    assert_eq!(a.loc.y + a.size.h, b.loc.y);
                }
                // Boundaries fall on physical pixels.
                let px = b.loc.to_physical(scale);
                assert_eq!((px.x.round(), px.y.round()), (px.x, px.y));
            }
            let last = segments.last().unwrap().strip;
            let (end, expected) = if side == LabelSide::Top {
                (last.loc.x + last.size.w, 203.2 - 3.2)
            } else {
                (last.loc.y + last.size.h, 301.6 - 3.2)
            };
            assert!((end - expected).abs() < 1e-9, "{end} != {expected}");
        }
    }

    #[test]
    fn rounded_corner_detection() {
        let inner = rect(4., 4., 192., 292.);
        let radius = CornerRadius {
            top_left: 10.,
            top_right: 0.,
            bottom_right: 8.,
            bottom_left: 0.,
        };
        assert!(touches_rounded_corner(
            rect(4., 4., 50., 20.),
            inner,
            radius
        ));
        // Square corner.
        assert!(!touches_rounded_corner(
            rect(150., 4., 46., 20.),
            inner,
            radius
        ));
        // Middle of an edge.
        assert!(!touches_rounded_corner(
            rect(50., 4., 50., 20.),
            inner,
            radius
        ));
        assert!(touches_rounded_corner(
            rect(150., 280., 46., 16.),
            inner,
            radius
        ));
        assert!(!touches_rounded_corner(
            rect(4., 4., 50., 20.),
            inner,
            CornerRadius::default()
        ));
    }

    #[test]
    fn tab_strip_thickness_follows_all_tabs() {
        let config = Labels::default();
        let colored = [label("a", LabelSide::Top, None)];
        let text = [label("b", LabelSide::Top, Some("x"))];
        let other_side = [label("c", LabelSide::Left, Some("x"))];
        let thickness = |tabs: &[&[Label]]| {
            tab_strip_thickness(&config, tabs.iter().copied(), LabelSide::Top, 1.)
        };
        assert_eq!(thickness(&[&[], &other_side]), 0.);
        assert_eq!(thickness(&[&colored, &[]]), config.color_only_height);
        assert_eq!(thickness(&[&colored, &text]), config.text_height);
    }

    #[test]
    fn tab_rects_are_equal_and_cover_the_strip() {
        let scale = 1.25;
        let strip = rect(10., 4., 301.6, 20.);
        let rects = tab_rects(strip, LabelSide::Top, 3, 2., scale);
        assert_eq!(rects.len(), 3);
        assert_eq!(rects[0].loc.x, 10.);
        let last = rects[2];
        assert!((last.loc.x + last.size.w - 311.6).abs() < 1e-9);
        for pair in rects.windows(2) {
            let gap = pair[1].loc.x - (pair[0].loc.x + pair[0].size.w);
            assert!((gap - 2.4).abs() < 1e-9, "{gap}");
            assert!((pair[0].size.w - pair[1].size.w).abs() <= 1. / scale + 1e-9);
        }
        for r in &rects[1..] {
            assert_eq!(r.loc.y, 4.);
            assert_eq!(r.size.h, 20.);
            let px = r.loc.x * scale;
            assert!((px - px.round()).abs() < 1e-9);
        }

        // Vertical strips split along their height.
        let rects = tab_rects(rect(0., 0., 4., 100.), LabelSide::Left, 2, 0., 1.);
        assert_eq!(rects, [rect(0., 0., 4., 50.), rect(0., 50., 4., 50.)]);
    }
}

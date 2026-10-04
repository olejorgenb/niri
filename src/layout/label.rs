//! Labels: compositor-drawn strips along the edges of a tile.
//!
//! Labels take space from the window the way the border does. Everything that converts between
//! window and tile sizes goes through [`Insets`].

use std::cell::RefCell;
use std::collections::BTreeMap;

use anyhow::Result;
use niri_config::{Color, CornerRadius, GradientInterpolation, Label, LabelSide, Labels};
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

/// Horizontal space on each side of a label's text.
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
/// `border_width` is zero when the border is off, and already rounded to physical pixels.
pub fn normal_insets(config: &Labels, border_width: f64, labels: &[Label], scale: f64) -> Insets {
    let strips = strip_insets(config, labels, scale);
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
    /// Animated tile size.
    pub tile_size: Size<f64, Logical>,
    /// Width of the visible border, zero if none.
    pub border_width: f64,
    /// Corner radius of the window, as currently drawn.
    pub window_radius: CornerRadius,
    pub is_active: bool,
    pub scale: f64,
}

/// Render state of a tile's label strips.
///
/// Segment elements persist between frames, so that unchanged strips cause no damage. Text is
/// rendered once per label into a texture at its natural width, and cropped to its segment.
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

#[derive(Debug, Clone, PartialEq)]
struct TextKey {
    text: String,
    font: String,
    height: f64,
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
#[derive(Debug)]
struct SegmentLayout {
    rect: Rectangle<f64, Logical>,
    /// Offset of the visible strip within `rect`, which extends under the window.
    strip_y: f64,
    radius: CornerRadius,
}

impl LabelStrips {
    /// Renders the top and bottom strips at `location`, the tile's top-left corner.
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
            scale,
            ..
        } = *params;

        let has_border_shader = BorderRenderElement::has_shader(ctx.renderer);
        let mut segments = self.segments.borrow_mut();
        let mut texts = self.texts.borrow_mut();
        for text in texts.iter_mut() {
            text.used = false;
        }

        let strips = strip_insets(config, labels, scale);
        let mut segment_idx = 0;
        for (side, thickness) in [
            (LabelSide::Top, strips.top),
            (LabelSide::Bottom, strips.bottom),
        ] {
            if thickness == 0. {
                continue;
            }

            let on_side: Vec<_> = labels.iter().filter(|l| l.side == side).collect();

            // Resolve colors and text textures first: text labels need their measured width.
            let mut items = Vec::with_capacity(on_side.len());
            for label in on_side {
                let color = transform_color(config, label.color, params.is_active);
                let texture = if has_text(label) {
                    let key = TextKey {
                        text: label.text.clone().unwrap_or_default(),
                        font: config.font.clone(),
                        height: thickness,
                        scale,
                        dark_text: wants_dark_text(color),
                    };
                    cached_text(&mut texts, ctx.as_gles().renderer, key)
                } else {
                    None
                };
                items.push((color, texture));
            }

            let mins: Vec<f64> = items
                .iter()
                .map(|(_, texture)| match texture {
                    Some(texture) => texture.logical_size().w,
                    None => config.color_only_height * COLOR_ONLY_LENGTH_FACTOR,
                })
                .collect();

            let layouts = layout_segments(params, side, thickness, &mins);
            for (layout, (color, texture)) in layouts.into_iter().zip(items) {
                if segments.len() <= segment_idx {
                    segments.push(Segment {
                        buffer: SolidColorBuffer::new((0., 0.), [0., 0., 0., 0.]),
                        border: BorderRenderElement::empty(),
                    });
                }
                let segment = &mut segments[segment_idx];
                segment_idx += 1;

                // Text goes on top of its segment, so push it first.
                if let Some(texture) = texture {
                    push_text(texture, location, &layout, scale, push);
                }

                let rect = layout.rect;
                let elem = if layout.radius != CornerRadius::default() && has_border_shader {
                    segment.border.update(
                        rect.size,
                        Rectangle::from_size(rect.size),
                        GradientInterpolation::default(),
                        color,
                        color,
                        0.,
                        Rectangle::from_size(rect.size),
                        0.,
                        layout.radius,
                        scale as f32,
                        1.,
                    );
                    LabelRenderElement::from(
                        segment.border.clone().with_location(location + rect.loc),
                    )
                } else {
                    segment.buffer.update(rect.size, color);
                    LabelRenderElement::from(SolidColorRenderElement::from_buffer(
                        &segment.buffer,
                        location + rect.loc,
                        1.,
                        Kind::Unspecified,
                    ))
                };
                push(elem);
            }
        }

        segments.truncate(segment_idx);
        texts.retain(|text| text.used);
    }
}

/// Splits a strip into one segment per label: each label gets its minimum length, and the rest
/// is shared out equally. If even the minimums don't fit, they shrink proportionally.
fn layout_segments(
    params: &StripsParams,
    side: LabelSide,
    thickness: f64,
    mins: &[f64],
) -> Vec<SegmentLayout> {
    let StripsParams {
        tile_size,
        border_width,
        window_radius,
        scale,
        ..
    } = *params;

    let length = (tile_size.w - border_width * 2.).max(0.);
    let total_min: f64 = mins.iter().sum();
    let lengths: Vec<f64> = if total_min <= length {
        let extra = (length - total_min) / mins.len() as f64;
        mins.iter().map(|min| min + extra).collect()
    } else {
        mins.iter().map(|min| min * length / total_min).collect()
    };

    // Extend each strip under the window by the window's corner radius, so that rounded window
    // corners show the label color rather than a gap.
    let (y, height, strip_y, radius_left, radius_right) = match side {
        LabelSide::Top => {
            let extend = f64::from(window_radius.top_left.max(window_radius.top_right));
            let extend = round_logical_in_physical(scale, extend);
            (
                border_width,
                thickness + extend,
                0.,
                window_radius.top_left,
                window_radius.top_right,
            )
        }
        LabelSide::Bottom => {
            let extend = f64::from(window_radius.bottom_left.max(window_radius.bottom_right));
            let extend = round_logical_in_physical(scale, extend);
            (
                tile_size.h - border_width - thickness - extend,
                thickness + extend,
                extend,
                window_radius.bottom_left,
                window_radius.bottom_right,
            )
        }
        LabelSide::Left | LabelSide::Right => unreachable!(),
    };

    let count = lengths.len();
    let mut start = border_width;
    let mut acc = border_width;
    let mut rv = Vec::with_capacity(count);
    for (idx, len) in lengths.into_iter().enumerate() {
        acc += len;
        // Round the boundaries rather than the lengths, so that segments meet without gaps.
        let end = if idx + 1 == count {
            tile_size.w - border_width
        } else {
            round_logical_in_physical(scale, acc)
        };

        let mut radius = CornerRadius::default();
        match side {
            LabelSide::Top => {
                if idx == 0 {
                    radius.top_left = radius_left;
                }
                if idx + 1 == count {
                    radius.top_right = radius_right;
                }
            }
            LabelSide::Bottom => {
                if idx == 0 {
                    radius.bottom_left = radius_left;
                }
                if idx + 1 == count {
                    radius.bottom_right = radius_right;
                }
            }
            LabelSide::Left | LabelSide::Right => unreachable!(),
        }

        rv.push(SegmentLayout {
            rect: Rectangle::new(
                Point::from((start, y)),
                Size::from(((end - start).max(0.), height)),
            ),
            strip_y,
            radius,
        });
        start = end;
    }
    rv
}

fn push_text(
    texture: TextureBuffer<GlesTexture>,
    location: Point<f64, Logical>,
    layout: &SegmentLayout,
    scale: f64,
    push: &mut dyn FnMut(LabelRenderElement),
) {
    let rect = layout.rect;
    let size = texture.logical_size();

    // Center the text in its segment, or crop it from the right if it doesn't fit.
    let (x, src) = if size.w <= rect.size.w {
        let x = round_logical_in_physical(scale, (rect.size.w - size.w) / 2.);
        (x, None)
    } else {
        let src = Rectangle::from_size(Size::from((rect.size.w, size.h)));
        (0., Some(src))
    };

    let loc = location + rect.loc + Point::from((x, layout.strip_y));
    let elem = TextureRenderElement::from_texture_buffer(
        texture,
        loc,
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

/// Renders text into a transparent texture `key.height` tall, at its natural width plus padding.
fn render_text(renderer: &mut GlesRenderer, key: &TextKey) -> Result<TextureBuffer<GlesTexture>> {
    let text: String = visible_graphemes(&key.text).take(1000).collect();
    let mut font = FontDescription::from_string(&key.font);
    let scale = key.scale;

    // Measure.
    let surface = ImageSurface::create(Format::ARgb32, 0, 0)?;
    let cr = Context::new(&surface)?;
    cr.scale(scale, scale);
    let layout = pangocairo::functions::create_layout(&cr);
    if font.size() == 0 {
        font.set_absolute_size(key.height * 0.6 * f64::from(pango::SCALE));
    }
    layout.set_font_description(Some(&font));
    layout.set_single_paragraph_mode(true);
    layout.set_text(&text);
    let (text_w, text_h) = layout.pixel_size();
    drop(layout);
    drop(cr);

    let width = f64::from(text_w) + TEXT_PADDING * 2.;
    let width_px = (width * scale).ceil().clamp(1., 16383.) as i32;
    let height_px = (key.height * scale).round().clamp(1., 16383.) as i32;

    let surface = ImageSurface::create(Format::ARgb32, width_px, height_px)?;
    let cr = Context::new(&surface)?;
    cr.scale(scale, scale);
    let layout = pangocairo::functions::create_layout(&cr);
    layout.set_font_description(Some(&font));
    layout.set_single_paragraph_mode(true);
    layout.set_text(&text);
    if key.dark_text {
        cr.set_source_rgb(0., 0., 0.);
    } else {
        cr.set_source_rgb(1., 1., 1.);
    }
    cr.move_to(TEXT_PADDING, (key.height - f64::from(text_h)) / 2.);
    pangocairo::functions::show_layout(&cr, &layout);
    drop(layout);
    drop(cr);

    let data = surface.take_data()?;
    Ok(TextureBuffer::from_memory(
        renderer,
        &data,
        Fourcc::Argb8888,
        (width_px, height_px),
        false,
        scale,
        Transform::Normal,
        Vec::new(),
    )?)
}

/// Applies the inactive-window transformation: desaturate, then dim towards black.
fn transform_color(config: &Labels, color: Color, is_active: bool) -> Color {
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

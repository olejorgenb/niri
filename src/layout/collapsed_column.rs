//! Compositor-owned presentation of a collapsed column or of a collapsed window in a column.
use std::cell::RefCell;

use anyhow::Result;
use niri_config::Color;
use pango::FontDescription;
use pangocairo::cairo::{Context, Format, ImageSurface};
use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::element::Kind;
use smithay::backend::renderer::gles::{GlesRenderer, GlesTexture};
use smithay::utils::{Logical, Point, Rectangle, Size, Transform};
use unicode_segmentation::UnicodeSegmentation;

use crate::niri_render_elements;
use crate::render_helpers::primary_gpu_texture::PrimaryGpuTextureRenderElement;
use crate::render_helpers::solid_color::{SolidColorBuffer, SolidColorRenderElement};
use crate::render_helpers::texture::{TextureBuffer, TextureRenderElement};
use crate::utils::round_logical_in_physical;

/// Width of a collapsed column's vertical strip.
pub(super) const COLLAPSED_WIDTH: f64 = 32.;
/// Height of a collapsed window's horizontal row within its column.
pub(super) const COLLAPSED_HEIGHT: f64 = 32.;

/// Thickness of a label's band on a collapsed strip.
const BAND_THICKNESS: f64 = 6.;
/// Space between the bands and the strip edges, where the focus outline goes.
const BAND_INSET: f64 = 2.;
/// Space between the title and the strip edges.
const TITLE_PADDING: f64 = 8.;

niri_render_elements! {
    CollapsedStripRenderElement => {
        Title = PrimaryGpuTextureRenderElement,
        Band = SolidColorRenderElement,
    }
}

/// Title strip with a cached texture: vertical for a collapsed column, horizontal for a collapsed
/// window within a column.
#[derive(Debug)]
pub(super) struct CollapsedStrip {
    /// Whether this is a collapsed column's strip, with the title running down it.
    vertical: bool,
    cache: RefCell<Option<CachedStrip>>,
    bands: RefCell<Vec<SolidColorBuffer>>,
}

#[derive(Debug)]
struct CachedStrip {
    title: String,
    size: Size<f64, Logical>,
    scale: f64,
    focused: bool,
    /// Length of the strip's end taken by bands, which the title leaves free.
    bands_length: f64,
    texture: TextureBuffer<GlesTexture>,
}

impl CollapsedStrip {
    /// Strip of a collapsed column.
    pub fn vertical() -> Self {
        Self::new(true)
    }

    /// Row of a collapsed window within its column.
    pub fn horizontal() -> Self {
        Self::new(false)
    }

    fn new(vertical: bool) -> Self {
        Self {
            vertical,
            cache: RefCell::default(),
            bands: RefCell::default(),
        }
    }

    /// Renders a strip of `size`.
    ///
    /// `band_colors` are the labels' colors, one band each at the end of the strip: stacked at the
    /// bottom of a vertical strip, side by side at the right end of a horizontal one.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &self,
        renderer: &mut GlesRenderer,
        location: Point<f64, Logical>,
        size: Size<f64, Logical>,
        scale: f64,
        focused: bool,
        title: &str,
        band_colors: &[Color],
        push: &mut dyn FnMut(CollapsedStripRenderElement),
    ) {
        let vertical = self.vertical;
        let rects = band_rects(vertical, size, band_colors.len(), scale);
        let bands_length = rects.first().map_or(0., |first| {
            if vertical {
                size.h - first.loc.y
            } else {
                size.w - first.loc.x
            }
        });

        // Bands go on top of the title texture, so push them first.
        let mut bands = self.bands.borrow_mut();
        bands.resize_with(rects.len(), || {
            SolidColorBuffer::new((0., 0.), [0., 0., 0., 0.])
        });
        for ((buffer, rect), color) in bands.iter_mut().zip(&rects).zip(band_colors) {
            buffer.update(rect.size, *color);
            push(CollapsedStripRenderElement::from(
                SolidColorRenderElement::from_buffer(
                    buffer,
                    location + rect.loc,
                    1.,
                    Kind::Unspecified,
                ),
            ));
        }

        let mut cache = self.cache.borrow_mut();
        if !cache.as_ref().is_some_and(|cached| {
            cached.title == title
                && cached.size == size
                && cached.scale == scale
                && cached.focused == focused
                && cached.bands_length == bands_length
        }) {
            let Ok(texture) = render_strip(
                renderer,
                vertical,
                title,
                size,
                scale,
                focused,
                bands_length,
            ) else {
                *cache = None;
                return;
            };
            *cache = Some(CachedStrip {
                title: title.to_owned(),
                size,
                scale,
                focused,
                bands_length,
                texture,
            });
        }
        let Some(cached) = cache.as_ref() else {
            return;
        };
        push(CollapsedStripRenderElement::from(
            PrimaryGpuTextureRenderElement(TextureRenderElement::from_texture_buffer(
                cached.texture.clone(),
                location,
                1.,
                None,
                None,
                Kind::Unspecified,
            )),
        ));
    }
}

/// Areas of `count` bands at the end of a strip of `size`, relative to the strip, in order along
/// it. Bands shrink to fit a short strip. Boundaries fall on physical pixels.
fn band_rects(
    vertical: bool,
    size: Size<f64, Logical>,
    count: usize,
    scale: f64,
) -> Vec<Rectangle<f64, Logical>> {
    if count == 0 {
        return Vec::new();
    }

    let (length, thickness) = if vertical {
        (size.h, size.w)
    } else {
        (size.w, size.h)
    };
    let end = length - BAND_INSET;
    let total = (count as f64 * BAND_THICKNESS)
        .min(end - BAND_INSET)
        .max(0.);
    let band = total / count as f64;
    let cross = (thickness - BAND_INSET * 2.).max(0.);

    (0..count)
        .map(|idx| {
            let a = round_logical_in_physical(scale, end - total + idx as f64 * band);
            let b = round_logical_in_physical(scale, end - total + (idx + 1) as f64 * band);
            if vertical {
                Rectangle::new(Point::from((BAND_INSET, a)), Size::from((cross, b - a)))
            } else {
                Rectangle::new(Point::from((a, BAND_INSET)), Size::from((b - a, cross)))
            }
        })
        .collect()
}

pub(super) fn visible_graphemes(title: &str) -> impl Iterator<Item = &str> {
    title
        .graphemes(true)
        .filter(|g| !g.chars().any(char::is_control))
}

fn title_rows(title: &str, capacity: usize) -> Vec<String> {
    let mut rows: Vec<_> = visible_graphemes(title)
        .take(capacity.saturating_add(1))
        .map(str::to_owned)
        .collect();
    if rows.len() > capacity {
        rows.truncate(capacity);
        if let Some(last) = rows.last_mut() {
            *last = "…".to_owned();
        }
    }
    rows
}

fn render_strip(
    renderer: &mut GlesRenderer,
    vertical: bool,
    title: &str,
    size: Size<f64, Logical>,
    scale: f64,
    focused: bool,
    bands_length: f64,
) -> Result<TextureBuffer<GlesTexture>> {
    let width_px = (size.w * scale).round().clamp(1., 16383.) as i32;
    let height_px = (size.h * scale).round().clamp(1., 16383.) as i32;
    let surface = ImageSurface::create(Format::ARgb32, width_px, height_px)?;
    let cr = Context::new(&surface)?;
    cr.scale(scale, scale);
    cr.set_source_rgb(0.12, 0.14, 0.18);
    cr.paint()?;
    if focused {
        cr.set_source_rgb(0.5, 0.75, 1.);
        cr.set_line_width(2.);
        cr.rectangle(1., 1., (size.w - 2.).max(0.), (size.h - 2.).max(0.));
        cr.stroke()?;
    }

    let layout = pangocairo::functions::create_layout(&cr);
    let mut font = FontDescription::from_string("sans");
    font.set_absolute_size(14. * f64::from(pango::SCALE));
    layout.set_font_description(Some(&font));
    layout.set_single_paragraph_mode(true);
    cr.set_source_rgb(0.95, 0.95, 0.95);
    // The title starts where it would without bands, and ends before them.
    if vertical {
        let room = size.h - TITLE_PADDING * 2. - bands_length;
        let capacity = (room.max(0.) / 20.).floor() as usize;
        for (idx, row) in title_rows(title, capacity).iter().enumerate() {
            layout.set_text(row);
            let (w, _) = layout.pixel_size();
            cr.move_to(
                (size.w - f64::from(w)) / 2.,
                TITLE_PADDING + idx as f64 * 20.,
            );
            pangocairo::functions::show_layout(&cr, &layout);
        }
    } else {
        let text: String = visible_graphemes(title).take(1000).collect();
        layout.set_text(&text);
        let room = size.w - TITLE_PADDING * 2. - bands_length;
        layout.set_width((room.max(0.) * f64::from(pango::SCALE)) as i32);
        layout.set_ellipsize(pango::EllipsizeMode::End);
        let (_, h) = layout.pixel_size();
        cr.move_to(TITLE_PADDING, (size.h - f64::from(h)) / 2.);
        pangocairo::functions::show_layout(&cr, &layout);
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bands_sit_at_the_end_of_the_strip() {
        // Collapsed column: horizontal bands stacked at the bottom.
        let rects = band_rects(true, Size::from((32., 400.)), 3, 1.);
        let ys: Vec<_> = rects.iter().map(|r| (r.loc.y, r.size.h)).collect();
        assert_eq!(ys, [(380., 6.), (386., 6.), (392., 6.)]);
        assert!(rects.iter().all(|r| r.loc.x == 2. && r.size.w == 28.));

        // Collapsed window: vertical bands side by side at the right end.
        let rects = band_rects(false, Size::from((300., 32.)), 2, 1.);
        let xs: Vec<_> = rects.iter().map(|r| (r.loc.x, r.size.w)).collect();
        assert_eq!(xs, [(286., 6.), (292., 6.)]);
        assert!(rects.iter().all(|r| r.loc.y == 2. && r.size.h == 28.));

        assert!(band_rects(false, Size::from((300., 32.)), 0, 1.).is_empty());

        // Orientation doesn't follow the shape: a column strip shorter than it is wide still
        // stacks its bands along its height.
        let rects = band_rects(true, Size::from((32., 20.)), 1, 1.);
        assert_eq!((rects[0].loc.x, rects[0].size.w), (2., 28.));
    }

    #[test]
    fn bands_shrink_to_fit_a_short_strip() {
        let rects = band_rects(false, Size::from((24., 20.)), 4, 1.);
        assert_eq!(rects.first().unwrap().loc.x, 2.);
        assert_eq!(
            rects.last().unwrap().loc.x + rects.last().unwrap().size.w,
            22.
        );
        assert!(rects.iter().all(|r| r.size.w >= 0.));
    }

    #[test]
    fn stacked_title_preserves_graphemes_and_truncates() {
        assert_eq!(title_rows("e\u{301}👩‍💻xy", 3), ["e\u{301}", "👩‍💻", "…"]);
        assert_eq!(title_rows("a\nb\tc", 8), ["a", "b", "c"]);
        assert!(title_rows("hello", 0).is_empty());
    }
}

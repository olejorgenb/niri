//! Compositor-owned presentation of a collapsed column or of a collapsed window in a column.
use std::cell::RefCell;

use anyhow::Result;
use pango::FontDescription;
use pangocairo::cairo::{Context, Format, ImageSurface};
use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::element::Kind;
use smithay::backend::renderer::gles::{GlesRenderer, GlesTexture};
use smithay::utils::{Logical, Point, Size, Transform};
use unicode_segmentation::UnicodeSegmentation;

use crate::render_helpers::primary_gpu_texture::PrimaryGpuTextureRenderElement;
use crate::render_helpers::texture::{TextureBuffer, TextureRenderElement};

/// Width of a collapsed column's vertical strip.
pub(super) const COLLAPSED_WIDTH: f64 = 32.;
/// Height of a collapsed window's horizontal row within its column.
pub(super) const COLLAPSED_HEIGHT: f64 = 32.;

/// Title strip with a cached texture: vertical for a collapsed column, horizontal for a collapsed
/// window within a column.
#[derive(Debug, Default)]
pub(super) struct CollapsedStrip {
    cache: RefCell<Option<CachedStrip>>,
}

#[derive(Debug)]
struct CachedStrip {
    title: String,
    size: Size<f64, Logical>,
    scale: f64,
    focused: bool,
    texture: TextureBuffer<GlesTexture>,
}

impl CollapsedStrip {
    /// Renders a strip of `size`; titles run vertically when it is taller than wide.
    pub fn render(
        &self,
        renderer: &mut GlesRenderer,
        location: Point<f64, Logical>,
        size: Size<f64, Logical>,
        scale: f64,
        focused: bool,
        title: &str,
    ) -> Option<PrimaryGpuTextureRenderElement> {
        let mut cache = self.cache.borrow_mut();
        if !cache.as_ref().is_some_and(|cached| {
            cached.title == title
                && cached.size == size
                && cached.scale == scale
                && cached.focused == focused
        }) {
            let texture = render_strip(renderer, title, size, scale, focused).ok()?;
            *cache = Some(CachedStrip {
                title: title.to_owned(),
                size,
                scale,
                focused,
                texture,
            });
        }
        let texture = cache.as_ref()?.texture.clone();
        Some(PrimaryGpuTextureRenderElement(
            TextureRenderElement::from_texture_buffer(
                texture,
                location,
                1.,
                None,
                None,
                Kind::Unspecified,
            ),
        ))
    }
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
    title: &str,
    size: Size<f64, Logical>,
    scale: f64,
    focused: bool,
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
    if size.h > size.w {
        let capacity = ((size.h - 16.).max(0.) / 20.).floor() as usize;
        for (idx, row) in title_rows(title, capacity).iter().enumerate() {
            layout.set_text(row);
            let (w, _) = layout.pixel_size();
            cr.move_to((size.w - f64::from(w)) / 2., 8. + idx as f64 * 20.);
            pangocairo::functions::show_layout(&cr, &layout);
        }
    } else {
        let text: String = visible_graphemes(title).take(1000).collect();
        layout.set_text(&text);
        layout.set_width(((size.w - 16.).max(0.) * f64::from(pango::SCALE)) as i32);
        layout.set_ellipsize(pango::EllipsizeMode::End);
        let (_, h) = layout.pixel_size();
        cr.move_to(8., (size.h - f64::from(h)) / 2.);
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
    use super::title_rows;

    #[test]
    fn stacked_title_preserves_graphemes_and_truncates() {
        assert_eq!(title_rows("e\u{301}👩‍💻xy", 3), ["e\u{301}", "👩‍💻", "…"]);
        assert_eq!(title_rows("a\nb\tc", 8), ["a", "b", "c"]);
        assert!(title_rows("hello", 0).is_empty());
    }
}

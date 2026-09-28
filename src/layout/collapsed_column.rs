//! Compositor-owned presentation of a collapsed column.
use std::cell::RefCell;

use anyhow::Result;
use pango::FontDescription;
use pangocairo::cairo::{Context, Format, ImageSurface};
use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::element::Kind;
use smithay::backend::renderer::gles::{GlesRenderer, GlesTexture};
use smithay::utils::{Logical, Point, Transform};
use unicode_segmentation::UnicodeSegmentation;

use crate::render_helpers::primary_gpu_texture::PrimaryGpuTextureRenderElement;
use crate::render_helpers::texture::{TextureBuffer, TextureRenderElement};

pub(super) const COLLAPSED_WIDTH: f64 = 32.;

#[derive(Debug, Default)]
pub(super) struct CollapsedColumn {
    cache: RefCell<Option<CachedStrip>>,
}

#[derive(Debug)]
struct CachedStrip {
    title: String,
    height: f64,
    scale: f64,
    focused: bool,
    texture: TextureBuffer<GlesTexture>,
}

impl CollapsedColumn {
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &self,
        renderer: &mut GlesRenderer,
        location: Point<f64, Logical>,
        height: f64,
        scale: f64,
        focused: bool,
        title: &str,
    ) -> Option<PrimaryGpuTextureRenderElement> {
        let mut cache = self.cache.borrow_mut();
        if !cache.as_ref().is_some_and(|cached| {
            cached.title == title
                && cached.height == height
                && cached.scale == scale
                && cached.focused == focused
        }) {
            let texture = render_strip(renderer, title, height, scale, focused).ok()?;
            *cache = Some(CachedStrip {
                title: title.to_owned(),
                height,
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

fn title_rows(title: &str, capacity: usize) -> Vec<String> {
    let mut rows: Vec<_> = title
        .graphemes(true)
        .filter(|g| !g.chars().any(char::is_control))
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
    height: f64,
    scale: f64,
    focused: bool,
) -> Result<TextureBuffer<GlesTexture>> {
    let width = (COLLAPSED_WIDTH * scale).round().clamp(1., 16383.) as i32;
    let height_px = (height * scale).round().clamp(1., 16383.) as i32;
    let surface = ImageSurface::create(Format::ARgb32, width, height_px)?;
    let cr = Context::new(&surface)?;
    cr.scale(scale, scale);
    cr.set_source_rgb(0.12, 0.14, 0.18);
    cr.paint()?;
    if focused {
        cr.set_source_rgb(0.5, 0.75, 1.);
        cr.set_line_width(2.);
        cr.rectangle(1., 1., COLLAPSED_WIDTH - 2., (height - 2.).max(0.));
        cr.stroke()?;
    }

    let layout = pangocairo::functions::create_layout(&cr);
    let mut font = FontDescription::from_string("sans");
    font.set_absolute_size(14. * f64::from(pango::SCALE));
    layout.set_font_description(Some(&font));
    layout.set_single_paragraph_mode(true);
    cr.set_source_rgb(0.95, 0.95, 0.95);
    let capacity = ((height - 16.).max(0.) / 20.).floor() as usize;
    for (idx, row) in title_rows(title, capacity).iter().enumerate() {
        layout.set_text(row);
        let (w, _) = layout.pixel_size();
        cr.move_to((COLLAPSED_WIDTH - f64::from(w)) / 2., 8. + idx as f64 * 20.);
        pangocairo::functions::show_layout(&cr, &layout);
    }
    drop(layout);
    drop(cr);
    let data = surface.take_data()?;
    Ok(TextureBuffer::from_memory(
        renderer,
        &data,
        Fourcc::Argb8888,
        (width, height_px),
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

//! Labels: compositor-drawn strips along the edges of a tile.
//!
//! Labels take space from the window the way the border does. Everything that converts between
//! window and tile sizes goes through [`Insets`].

use crate::utils::round_logical_in_physical_max1;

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

/// Insets of a tile in normal sizing mode: the border on all sides.
///
/// `border_width` is zero when the border is off, and already rounded to physical pixels.
pub fn normal_insets(border_width: f64) -> Insets {
    Insets {
        top: border_width,
        right: border_width,
        bottom: border_width,
        left: border_width,
    }
}

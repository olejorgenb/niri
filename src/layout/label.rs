//! Labels: compositor-drawn strips along the edges of a tile.
//!
//! Labels take space from the window the way the border does. Everything that converts between
//! window and tile sizes goes through [`Insets`].

use std::collections::BTreeMap;

use niri_config::{Label, LabelSide, Labels};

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

/// Insets of a tile in normal sizing mode: the border on all sides, plus one label strip per edge
/// that has labels.
///
/// `border_width` is zero when the border is off, and already rounded to physical pixels.
pub fn normal_insets(config: &Labels, border_width: f64, labels: &[Label], scale: f64) -> Insets {
    let strip = |side| round_logical_in_physical_max1(scale, strip_thickness(config, labels, side));
    Insets {
        top: border_width + strip(LabelSide::Top),
        right: border_width + strip(LabelSide::Right),
        bottom: border_width + strip(LabelSide::Bottom),
        left: border_width + strip(LabelSide::Left),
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

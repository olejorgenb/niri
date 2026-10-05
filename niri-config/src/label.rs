use crate::appearance::Color;
use crate::utils::{Flag, MergeWith};
use crate::FloatOrInt;

/// Edge of a window or column that a label is drawn along.
#[derive(knuffel::DecodeScalar, Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LabelSide {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}

impl From<niri_ipc::LabelSide> for LabelSide {
    fn from(value: niri_ipc::LabelSide) -> Self {
        match value {
            niri_ipc::LabelSide::Top => Self::Top,
            niri_ipc::LabelSide::Bottom => Self::Bottom,
            niri_ipc::LabelSide::Left => Self::Left,
            niri_ipc::LabelSide::Right => Self::Right,
        }
    }
}

impl From<LabelSide> for niri_ipc::LabelSide {
    fn from(value: LabelSide) -> Self {
        match value {
            LabelSide::Top => Self::Top,
            LabelSide::Bottom => Self::Bottom,
            LabelSide::Left => Self::Left,
            LabelSide::Right => Self::Right,
        }
    }
}

/// A compositor-drawn identity marker on a window or column.
///
/// This is the runtime type used throughout the compositor; [`niri_ipc::Label`] is only the wire
/// format.
///
/// In window rules: `label "key" { side "top"; color "red"; text "PROD"; priority 0; }`.
#[derive(knuffel::Decode, Debug, Clone, PartialEq)]
pub struct Label {
    #[knuffel(argument)]
    pub key: String,
    #[knuffel(child, unwrap(argument), default)]
    pub side: LabelSide,
    #[knuffel(child)]
    pub color: Color,
    #[knuffel(child, unwrap(argument))]
    pub text: Option<String>,
    #[knuffel(child, unwrap(argument), default)]
    pub priority: i32,
}

impl From<&Label> for niri_ipc::Label {
    fn from(value: &Label) -> Self {
        let [r, g, b, a] = value.color.to_array_unpremul();
        let byte = |x: f32| (x.clamp(0., 1.) * 255.).round() as u8;
        Self {
            key: value.key.clone(),
            side: value.side.into(),
            color: [byte(r), byte(g), byte(b), byte(a)],
            text: value.text.clone(),
            priority: value.priority,
        }
    }
}

/// Settings for drawing labels, in the `layout {}` section.
#[derive(Debug, Clone, PartialEq)]
pub struct Labels {
    /// Thickness of an edge with at least one text label.
    pub text_height: f64,
    /// Thickness of an edge with only color labels.
    pub color_only_height: f64,
    /// Font for label text, as a Pango font description.
    pub font: String,
    /// How much to darken labels of inactive windows, from 0 to 1.
    pub inactive_dim: f64,
    /// How much to desaturate labels of inactive windows, from 0 to 1.
    pub inactive_desaturate: f64,
    /// How to draw text on left and right labels.
    pub vertical_text: VerticalText,
    /// Whether tabbed columns show their windows' labels in place of the tab indicator.
    pub replace_tab_indicator: bool,
}

/// How to draw text along a vertical (left or right) edge.
#[derive(knuffel::DecodeScalar, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum VerticalText {
    /// One upright grapheme per row, top to bottom.
    #[default]
    Stacked,
    /// The text turned sideways, with the tops of the letters facing out of the window.
    Rotated,
}

impl Default for Labels {
    fn default() -> Self {
        Self {
            text_height: 20.,
            color_only_height: 4.,
            font: String::from("sans 11"),
            inactive_dim: 0.25,
            inactive_desaturate: 0.4,
            vertical_text: VerticalText::default(),
            replace_tab_indicator: false,
        }
    }
}

impl MergeWith<LabelsPart> for Labels {
    fn merge_with(&mut self, part: &LabelsPart) {
        merge!(
            (self, part),
            text_height,
            color_only_height,
            inactive_dim,
            inactive_desaturate,
            replace_tab_indicator,
        );

        merge_clone!((self, part), font, vertical_text);
    }
}

#[derive(knuffel::Decode, Debug, Default, Clone, PartialEq)]
pub struct LabelsPart {
    #[knuffel(child, unwrap(argument))]
    pub text_height: Option<FloatOrInt<0, 65535>>,
    #[knuffel(child, unwrap(argument))]
    pub color_only_height: Option<FloatOrInt<0, 65535>>,
    #[knuffel(child, unwrap(argument))]
    pub font: Option<String>,
    #[knuffel(child, unwrap(argument))]
    pub inactive_dim: Option<FloatOrInt<0, 1>>,
    #[knuffel(child, unwrap(argument))]
    pub inactive_desaturate: Option<FloatOrInt<0, 1>>,
    #[knuffel(child, unwrap(argument))]
    pub vertical_text: Option<VerticalText>,
    #[knuffel(child)]
    pub replace_tab_indicator: Option<Flag>,
}

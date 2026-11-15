use niri_ipc::ColumnDisplay;

use crate::appearance::{
    BackgroundEffect, BackgroundEffectRule, BlockOutFrom, BorderRule, CornerRadius, ShadowRule,
    TabIndicatorRule,
};
use crate::label::Label;
use crate::layout::DefaultPresetSize;
use crate::utils::{MergeWith, RegexEq};
use crate::FloatOrInt;

#[derive(knuffel::Decode, Debug, Default, Clone, PartialEq)]
pub struct WindowRule {
    #[knuffel(children(name = "match"))]
    pub matches: Vec<Match>,
    #[knuffel(children(name = "exclude"))]
    pub excludes: Vec<Match>,

    // Rules applied at initial configure.
    #[knuffel(child)]
    pub default_column_width: Option<DefaultPresetSize>,
    #[knuffel(child)]
    pub default_window_height: Option<DefaultPresetSize>,
    #[knuffel(child, unwrap(argument))]
    pub open_on_output: Option<String>,
    #[knuffel(child, unwrap(argument))]
    pub open_on_workspace: Option<String>,
    #[knuffel(child, unwrap(argument))]
    pub open_maximized: Option<bool>,
    #[knuffel(child, unwrap(argument))]
    pub open_maximized_to_edges: Option<bool>,
    #[knuffel(child, unwrap(argument))]
    pub open_fullscreen: Option<bool>,
    #[knuffel(child, unwrap(argument))]
    pub open_floating: Option<bool>,
    #[knuffel(child, unwrap(argument))]
    pub open_focused: Option<bool>,

    // Rules applied dynamically.
    #[knuffel(child, unwrap(argument))]
    pub min_width: Option<u16>,
    #[knuffel(child, unwrap(argument))]
    pub min_height: Option<u16>,
    #[knuffel(child, unwrap(argument))]
    pub max_width: Option<u16>,
    #[knuffel(child, unwrap(argument))]
    pub max_height: Option<u16>,

    #[knuffel(child, default)]
    pub focus_ring: BorderRule,
    #[knuffel(child, default)]
    pub border: BorderRule,
    #[knuffel(child, default)]
    pub shadow: ShadowRule,
    #[knuffel(child, default)]
    pub tab_indicator: TabIndicatorRule,
    #[knuffel(child, unwrap(argument))]
    pub draw_border_with_background: Option<bool>,
    #[knuffel(child, unwrap(argument))]
    pub opacity: Option<f32>,
    #[knuffel(child)]
    pub geometry_corner_radius: Option<CornerRadius>,
    #[knuffel(child, unwrap(argument))]
    pub clip_to_geometry: Option<bool>,
    #[knuffel(child, unwrap(argument))]
    pub baba_is_float: Option<bool>,
    #[knuffel(child, unwrap(argument))]
    pub block_out_from: Option<BlockOutFrom>,
    #[knuffel(child, unwrap(argument))]
    pub variable_refresh_rate: Option<bool>,
    #[knuffel(child, unwrap(argument, str))]
    pub default_column_display: Option<ColumnDisplay>,
    #[knuffel(child, unwrap(argument))]
    pub column_insertion_position: Option<ColumnInsertionPosition>,
    #[knuffel(child, unwrap(argument))]
    pub open_column: Option<OpenColumn>,
    #[knuffel(child)]
    pub default_floating_position: Option<FloatingPosition>,
    #[knuffel(child, unwrap(argument))]
    pub scroll_factor: Option<FloatOrInt<0, 100>>,
    #[knuffel(child, unwrap(argument))]
    pub tiled_state: Option<bool>,
    #[knuffel(child, default)]
    pub background_effect: BackgroundEffectRule,
    #[knuffel(child, default)]
    pub popups: PopupsRule,
    #[knuffel(children(name = "label"))]
    pub labels: Vec<Label>,
}

/// Preferred position when moving a window into an adjacent column.
#[derive(knuffel::DecodeScalar, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnInsertionPosition {
    Top,
    Bottom,
}

/// Where a new tiled window opens, relative to the focused column.
#[derive(knuffel::DecodeScalar, Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenColumn {
    /// In a new column to the right of the focused column.
    Right,
    /// In a new column to the left of the focused column.
    Left,
    /// In the focused column, placed by `column-insertion-position`.
    Focused,
}

/// Rules for popup surfaces.
#[derive(knuffel::Decode, Debug, Default, Clone, PartialEq)]
pub struct PopupsRule {
    #[knuffel(child, unwrap(argument))]
    pub opacity: Option<f32>,
    #[knuffel(child)]
    pub geometry_corner_radius: Option<CornerRadius>,
    #[knuffel(child, default)]
    pub background_effect: BackgroundEffectRule,
}

/// Resolved popup-specific rules.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct ResolvedPopupsRules {
    /// Extra opacity to draw popups with.
    pub opacity: Option<f32>,

    /// Corner radius to assume the popups have.
    pub geometry_corner_radius: Option<CornerRadius>,

    /// Background effect configuration for popups.
    pub background_effect: BackgroundEffect,
}

impl MergeWith<PopupsRule> for ResolvedPopupsRules {
    fn merge_with(&mut self, part: &PopupsRule) {
        if let Some(x) = part.opacity {
            self.opacity = Some(x);
        }
        if let Some(x) = part.geometry_corner_radius {
            self.geometry_corner_radius = Some(x);
        }
        self.background_effect.merge_with(&part.background_effect);
    }
}

#[derive(knuffel::Decode, Debug, Default, Clone, PartialEq)]
pub struct Match {
    #[knuffel(property, str)]
    pub app_id: Option<RegexEq>,
    #[knuffel(property, str)]
    pub title: Option<RegexEq>,
    #[knuffel(property)]
    pub is_active: Option<bool>,
    #[knuffel(property)]
    pub is_focused: Option<bool>,
    #[knuffel(property)]
    pub is_active_in_column: Option<bool>,
    #[knuffel(property)]
    pub is_floating: Option<bool>,
    #[knuffel(property)]
    pub is_window_cast_target: Option<bool>,
    #[knuffel(property)]
    pub is_urgent: Option<bool>,
    #[knuffel(property)]
    pub at_startup: Option<bool>,
    #[knuffel(property)]
    pub has_parent: Option<bool>,
}

#[derive(knuffel::Decode, Debug, Clone, Copy, PartialEq)]
pub struct FloatingPosition {
    #[knuffel(property)]
    pub x: FloatOrInt<-65535, 65535>,
    #[knuffel(property)]
    pub y: FloatOrInt<-65535, 65535>,
    #[knuffel(property, default)]
    pub relative_to: RelativeTo,
}

#[derive(knuffel::DecodeScalar, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum RelativeTo {
    #[default]
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Top,
    Bottom,
    Left,
    Right,
}

#[derive(knuffel::Decode)]
struct WindowRuleBodyDocument {
    #[knuffel(children(name = "window-rule"))]
    rules: Vec<WindowRule>,
}

/// Parses the body of a window rule, as written inside `window-rule { }` in the config.
///
/// Used for dynamic window rules set over IPC. On error, returns the diagnostic rendered as
/// plain text.
pub fn parse_window_rule_body(body: &str) -> Result<WindowRule, String> {
    // Keep the body on the first line so that error line numbers match the body's own.
    let text = format!("window-rule {{{body}\n}}");

    let doc = knuffel::parse::<WindowRuleBodyDocument>("window-rule", &text).map_err(|err| {
        let handler =
            miette::GraphicalReportHandler::new_themed(miette::GraphicalTheme::unicode_nocolor());
        let mut out = String::new();
        match handler.render_report(&mut out, &err) {
            Ok(()) => out.trim_end().to_owned(),
            Err(_) => err.to_string(),
        }
    })?;

    // A body that closes the brace and opens another `window-rule` would yield two rules.
    let mut rules = doc.rules;
    if rules.len() != 1 {
        return Err(String::from("expected the body of exactly one window rule"));
    }
    Ok(rules.pop().unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_window_rule_body_valid() {
        let rule = parse_window_rule_body("open-floating true").unwrap();
        assert_eq!(
            rule,
            WindowRule {
                open_floating: Some(true),
                ..Default::default()
            }
        );
    }

    #[test]
    fn parse_window_rule_body_matchers() {
        let rule = parse_window_rule_body(
            r#"
            match app-id="^foot$" is-floating=false
            exclude title="scratch"
            open-floating true
            opacity 0.5
            "#,
        )
        .unwrap();
        assert_eq!(rule.matches.len(), 1);
        assert_eq!(
            rule.matches[0].app_id.as_ref().unwrap().0.as_str(),
            "^foot$"
        );
        assert_eq!(rule.matches[0].is_floating, Some(false));
        assert_eq!(rule.excludes.len(), 1);
        assert_eq!(rule.open_floating, Some(true));
        assert_eq!(rule.opacity, Some(0.5));
    }

    #[test]
    fn parse_window_rule_body_empty() {
        assert_eq!(parse_window_rule_body("").unwrap(), WindowRule::default());
    }

    #[test]
    fn parse_window_rule_body_unknown_property() {
        let err = parse_window_rule_body("open-sideways true").unwrap_err();
        assert!(err.contains("open-sideways"), "{err}");
    }

    #[test]
    fn parse_window_rule_body_rejects_other_sections() {
        let err = parse_window_rule_body("}\nbinds {\nMod+T { spawn \"foot\"; }").unwrap_err();
        assert!(err.contains("unexpected node `binds`"), "{err}");
    }

    #[test]
    fn parse_window_rule_body_rejects_two_rules() {
        let err = parse_window_rule_body("open-floating true\n}\nwindow-rule {").unwrap_err();
        assert!(err.contains("exactly one window rule"), "{err}");
    }

    #[test]
    fn parse_open_column() {
        for (text, expected) in [
            ("right", OpenColumn::Right),
            ("left", OpenColumn::Left),
            ("focused", OpenColumn::Focused),
        ] {
            let rule = parse_window_rule_body(&format!("open-column \"{text}\"")).unwrap();
            assert_eq!(rule.open_column, Some(expected));
        }
        assert!(parse_window_rule_body("open-column \"middle\"").is_err());
    }
}

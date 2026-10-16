use niri_config::window_rule::parse_window_rule_body;
use niri_config::{Action, Config};

use super::*;
use crate::layout::LayoutElement as _;
use crate::window::Mapped;

fn set_rule(f: &mut Fixture, name: &str, body: &str) {
    let action = Action::SetWindowRule {
        name: name.to_owned(),
        rule: Box::new(parse_window_rule_body(body).unwrap()),
        oneshot: false,
    };
    f.niri_state().do_action(action, false);
}

fn unset_rule(f: &mut Fixture, name: &str) {
    f.niri_state()
        .do_action(Action::UnsetWindowRule(name.to_owned()), false);
}

/// Opens a window and returns whether it opened floating.
fn open_window(f: &mut Fixture, app_id: &str) -> bool {
    let id = f.add_client();
    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    window.set_app_id(app_id);
    window.commit();
    f.roundtrip(id);

    let window = f.client(id).window(&surface);
    window.attach_new_buffer();
    window.set_size(100, 100);
    window.ack_last_and_commit();
    f.double_roundtrip(id);

    let mapped = newest_window(f).window.clone();
    let layout = &f.niri().layout;
    let ws = layout.active_workspace().unwrap();
    ws.is_floating(&mapped)
}

fn newest_window(f: &mut Fixture) -> &Mapped {
    // windows() lists tiled windows before floating ones.
    let layout = &f.niri().layout;
    let (_, mapped) = layout.windows().max_by_key(|(_, m)| m.id().get()).unwrap();
    mapped
}

fn fixture(config: &str) -> Fixture {
    let config = Config::parse_mem(config).unwrap();
    let mut f = Fixture::with_config(config);
    f.add_output(1, (1920, 1080));
    f
}

#[test]
fn set_and_unset() {
    let mut f = fixture("");

    set_rule(&mut f, "float", "open-floating true");
    assert!(open_window(&mut f, "a"));

    unset_rule(&mut f, "float");
    assert!(!open_window(&mut f, "a"));
}

#[test]
fn specific_config_rule_beats_dynamic_rule() {
    let mut f = fixture(
        r#"
window-rule {
    match app-id="keep-tiled"
    open-floating false
}
"#,
    );

    set_rule(&mut f, "float", "open-floating true");
    assert!(!open_window(&mut f, "keep-tiled"));
    assert!(open_window(&mut f, "other"));
}

#[test]
fn dynamic_rule_beats_global_config_rule() {
    let mut f = fixture(
        r#"
window-rule {
    open-floating false
}
"#,
    );

    set_rule(&mut f, "float", "open-floating true");
    assert!(open_window(&mut f, "a"));
}

#[test]
fn global_style_survives_dynamic_rule() {
    let mut f = fixture(
        r#"
window-rule {
    geometry-corner-radius 12
}
"#,
    );

    set_rule(&mut f, "float", "open-floating true");
    assert!(open_window(&mut f, "a"));
    let radius = newest_window(&mut f).rules().geometry_corner_radius;
    assert_eq!(radius, Some(niri_config::CornerRadius::from(12.)));
}

#[test]
fn same_name_replaces() {
    let mut f = fixture("");

    set_rule(&mut f, "mode", "open-floating true");
    set_rule(&mut f, "mode", "opacity 0.5");
    assert!(!open_window(&mut f, "a"));
    assert_eq!(newest_window(&mut f).rules().opacity, Some(0.5));

    assert_eq!(f.niri().dynamic_window_rules.rules().len(), 1);
}

#[test]
fn unset_unknown_name() {
    let mut f = fixture("");

    unset_rule(&mut f, "nope");
    assert!(!open_window(&mut f, "a"));
}

#[test]
fn live_property_applies_to_mapped_window() {
    let mut f = fixture("");
    open_window(&mut f, "a");
    assert_eq!(newest_window(&mut f).rules().opacity, None);

    set_rule(&mut f, "dim", "opacity 0.5");
    assert_eq!(newest_window(&mut f).rules().opacity, Some(0.5));

    unset_rule(&mut f, "dim");
    assert_eq!(newest_window(&mut f).rules().opacity, None);
}

#[test]
fn config_reload_keeps_dynamic_rules() {
    let mut f = fixture("");

    set_rule(&mut f, "float", "open-floating true");

    let config = Config::parse_mem(
        r#"
window-rule {
    geometry-corner-radius 12
}
"#,
    )
    .unwrap();
    f.niri_state().reload_config(Ok(config));

    assert!(open_window(&mut f, "a"));
    let radius = newest_window(&mut f).rules().geometry_corner_radius;
    assert_eq!(radius, Some(niri_config::CornerRadius::from(12.)));
}

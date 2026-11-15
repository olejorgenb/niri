use niri_config::window_rule::parse_window_rule_body;
use niri_config::{Action, Config};
use smithay::reexports::wayland_protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;

use super::client::ClientId;
use super::*;
use crate::layout::LayoutElement as _;
use crate::window::Mapped;

fn set_rule(f: &mut Fixture, name: &str, body: &str) {
    set_rule_with(f, name, body, false);
}

fn set_oneshot_rule(f: &mut Fixture, name: &str, body: &str) {
    set_rule_with(f, name, body, true);
}

fn set_rule_with(f: &mut Fixture, name: &str, body: &str, oneshot: bool) {
    let action = Action::SetWindowRule {
        name: name.to_owned(),
        rule: Box::new(parse_window_rule_body(body).unwrap()),
        oneshot,
    };
    f.niri_state().do_action(action, false);
}

fn rule_count(f: &mut Fixture) -> usize {
    f.niri().dynamic_window_rules.rules().len()
}

fn unset_rule(f: &mut Fixture, name: &str) {
    f.niri_state()
        .do_action(Action::UnsetWindowRule(name.to_owned()), false);
}

/// Opens a window and returns whether it opened floating.
fn open_window(f: &mut Fixture, app_id: &str) -> bool {
    let id = f.add_client();
    map_window(f, id, app_id, None);
    is_newest_floating(f)
}

fn map_window(
    f: &mut Fixture,
    id: ClientId,
    app_id: &str,
    parent: Option<&XdgToplevel>,
) -> XdgToplevel {
    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    window.set_app_id(app_id);
    window.set_parent(parent);
    window.commit();
    f.roundtrip(id);

    let window = f.client(id).window(&surface);
    window.attach_new_buffer();
    window.set_size(100, 100);
    window.ack_last_and_commit();
    f.double_roundtrip(id);

    f.client(id).window(&surface).xdg_toplevel.clone()
}

fn is_newest_floating(f: &mut Fixture) -> bool {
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

    assert_eq!(rule_count(&mut f), 1);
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

#[test]
fn oneshot_without_matchers() {
    let mut f = fixture("");

    set_oneshot_rule(&mut f, "next", "open-floating true");
    assert!(open_window(&mut f, "a"));
    assert_eq!(rule_count(&mut f), 0);
    assert!(!open_window(&mut f, "a"));
}

#[test]
fn oneshot_waits_for_matching_window() {
    let mut f = fixture("");

    set_oneshot_rule(
        &mut f,
        "next",
        r#"
match app-id="x"
open-floating true
"#,
    );
    assert!(!open_window(&mut f, "other"));
    assert_eq!(rule_count(&mut f), 1);

    assert!(open_window(&mut f, "x"));
    assert_eq!(rule_count(&mut f), 0);
    assert!(!open_window(&mut f, "x"));
}

#[test]
fn oneshot_overridden_by_config_rule_is_used_up() {
    let mut f = fixture(
        r#"
window-rule {
    match app-id="keep-tiled"
    open-floating false
}
"#,
    );

    set_oneshot_rule(&mut f, "next", "open-floating true");
    assert!(!open_window(&mut f, "keep-tiled"));
    assert_eq!(rule_count(&mut f), 0);
}

#[test]
fn has_parent_matcher() {
    let mut f = fixture(
        r#"
window-rule {
    match has-parent=true
    opacity 0.5
}
"#,
    );

    let id = f.add_client();
    let parent = map_window(&mut f, id, "a", None);
    assert_eq!(newest_window(&mut f).rules().opacity, None);
    map_window(&mut f, id, "a", Some(&parent));
    assert_eq!(newest_window(&mut f).rules().opacity, Some(0.5));
}

#[test]
fn has_parent_matcher_follows_parent_set_after_map() {
    let mut f = fixture(
        r#"
window-rule {
    match has-parent=true
    opacity 0.5
}
"#,
    );

    let id = f.add_client();
    let parent = map_window(&mut f, id, "a", None);
    let child = map_window(&mut f, id, "a", None);
    assert_eq!(newest_window(&mut f).rules().opacity, None);

    child.set_parent(Some(&parent));
    f.double_roundtrip(id);
    assert_eq!(newest_window(&mut f).rules().opacity, Some(0.5));

    child.set_parent(None);
    f.double_roundtrip(id);
    assert_eq!(newest_window(&mut f).rules().opacity, None);
}

#[test]
fn oneshot_not_used_up_by_dialog() {
    let mut f = fixture("");

    let id = f.add_client();
    let parent = map_window(&mut f, id, "a", None);

    set_oneshot_rule(
        &mut f,
        "next",
        r#"
match has-parent=false
open-floating true
"#,
    );
    map_window(&mut f, id, "a", Some(&parent));
    assert_eq!(rule_count(&mut f), 1);

    assert!(open_window(&mut f, "a"));
    assert_eq!(rule_count(&mut f), 0);
}

#[test]
fn open_column_focused_joins_column_focused_at_map() {
    let mut f = fixture("");

    open_window(&mut f, "a");
    open_window(&mut f, "b");

    // Set the rule while "b" is focused, then focus "a": the window joins "a".
    set_oneshot_rule(&mut f, "join", r#"open-column "focused""#);
    f.niri_state().do_action(Action::FocusColumnLeft, false);
    open_window(&mut f, "c");
    assert_eq!(rule_count(&mut f), 0);

    let ws = f.niri().layout.active_workspace().unwrap();
    let columns: Vec<Vec<u64>> = ws
        .scrolling()
        .columns()
        .map(|col| {
            col.tiles()
                .map(|(tile, _)| tile.window().id().get())
                .collect()
        })
        .collect();
    let [a, b, c] = [columns[0][0], columns[1][0], columns[0][1]];
    assert_eq!(columns, [vec![a, c], vec![b]]);
    assert!(a < b && b < c);
}

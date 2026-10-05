use insta::assert_snapshot;
use niri_config::{Action, Config, Label, LabelSide};

use super::*;
use crate::layout::LayoutElement as _;

fn label(key: &str, text: Option<&str>) -> Label {
    Label {
        key: key.to_owned(),
        side: LabelSide::Top,
        color: "red".parse().unwrap(),
        text: text.map(str::to_owned),
        priority: 0,
    }
}

#[test]
fn set_window_label_shrinks_configure_size() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    let id = f.add_client();
    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    window.commit();
    f.roundtrip(id);
    let window = f.client(id).window(&surface);
    window.attach_new_buffer();
    window.ack_last_and_commit();
    f.double_roundtrip(id);

    let configure = |f: &mut Fixture| {
        let window = f.client(id).window(&surface);
        let size = window.recent_configures().last().map(|c| c.size);
        if size.is_some() {
            window.ack_last_and_commit();
        }
        size
    };
    let before = configure(&mut f).unwrap();
    f.double_roundtrip(id);
    let window_id = f.niri().layout.focus().unwrap().id().get();

    let text_height = f.niri().config.borrow().layout.labels.text_height as i32;
    let color_only_height = f.niri().config.borrow().layout.labels.color_only_height as i32;

    // No id: uses the focused window.
    f.niri_state().do_action(
        Action::SetWindowLabel {
            id: None,
            label: label("ssh", Some("prod")),
        },
        false,
    );
    f.double_roundtrip(id);
    assert_eq!(configure(&mut f), Some((before.0, before.1 - text_height)));
    f.double_roundtrip(id);
    assert_eq!(f.niri().layout.focus().unwrap().labels().len(), 1);

    // Replacing the label by key with a color-only one makes the strip thinner.
    f.niri_state().do_action(
        Action::SetWindowLabel {
            id: Some(window_id),
            label: label("ssh", None),
        },
        false,
    );
    f.double_roundtrip(id);
    assert_eq!(
        configure(&mut f),
        Some((before.0, before.1 - color_only_height))
    );
    f.double_roundtrip(id);
    assert_eq!(f.niri().layout.focus().unwrap().labels().len(), 1);

    // Unsetting an unknown key changes nothing.
    f.niri_state().do_action(
        Action::UnsetWindowLabel {
            id: Some(window_id),
            key: String::from("project"),
        },
        false,
    );
    f.double_roundtrip(id);
    assert_eq!(configure(&mut f), None);

    f.niri_state().do_action(
        Action::UnsetWindowLabel {
            id: Some(window_id),
            key: String::from("ssh"),
        },
        false,
    );
    f.double_roundtrip(id);
    assert_eq!(configure(&mut f), Some(before));
    assert!(f.niri().layout.focus().unwrap().labels().is_empty());
}

#[test]
fn rule_labels_follow_title() {
    let config = Config::parse_mem(
        r#"
layout {
    labels {
        text-height 20
        color-only-height 4
    }
}

window-rule {
    match title="^prod"
    label "env" { color "red"; text "PROD"; }
    label "marker" { side "left"; color "blue"; }
}
"#,
    )
    .unwrap();
    let mut f = Fixture::with_config(config);
    f.add_output(1, (1920, 1080));
    let id = f.add_client();
    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    window.set_title("prod-1");
    window.commit();
    f.roundtrip(id);

    // The first configure already accounts for the rule labels: 936 × 1048 without them.
    let window = f.client(id).window(&surface);
    assert_snapshot!(
        window.format_recent_configures(),
        @"size: 932 × 1028, bounds: 1884 × 1028, states: []"
    );

    window.attach_new_buffer();
    window.ack_last_and_commit();
    f.double_roundtrip(id);
    let window = f.client(id).window(&surface);
    assert_snapshot!(
        window.format_recent_configures(),
        @"size: 932 × 1028, bounds: 1884 × 1028, states: [Activated]"
    );
    let keys = |f: &mut Fixture| {
        let mapped = f.niri().layout.focus().unwrap();
        mapped
            .labels()
            .iter()
            .map(|l| l.key.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(keys(&mut f), ["env", "marker"]);

    // An IPC label overrides the rule label with the same key.
    f.niri_state().do_action(
        Action::SetWindowLabel {
            id: None,
            label: label("env", None),
        },
        false,
    );
    f.double_roundtrip(id);
    let window = f.client(id).window(&surface);
    assert_snapshot!(
        window.format_recent_configures(),
        @"size: 932 × 1044, bounds: 1884 × 1044, states: [Activated]"
    );
    window.ack_last_and_commit();
    f.double_roundtrip(id);
    f.niri_state().do_action(
        Action::UnsetWindowLabel {
            id: None,
            key: String::from("env"),
        },
        false,
    );
    f.double_roundtrip(id);
    let window = f.client(id).window(&surface);
    assert_snapshot!(
        window.format_recent_configures(),
        @"size: 932 × 1028, bounds: 1884 × 1028, states: [Activated]"
    );
    window.ack_last_and_commit();
    f.double_roundtrip(id);

    // The rule stops matching when the title changes.
    let window = f.client(id).window(&surface);
    window.set_title("dev");
    window.commit();
    f.double_roundtrip(id);
    let window = f.client(id).window(&surface);
    assert_snapshot!(
        window.format_recent_configures(),
        @"size: 936 × 1048, bounds: 1888 × 1048, states: [Activated]"
    );
    assert!(keys(&mut f).is_empty());
}

#[test]
fn set_column_label_shrinks_configure_size() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    let id = f.add_client();
    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    window.commit();
    f.roundtrip(id);
    let window = f.client(id).window(&surface);
    window.attach_new_buffer();
    window.ack_last_and_commit();
    f.double_roundtrip(id);

    let configure = |f: &mut Fixture| {
        let window = f.client(id).window(&surface);
        let size = window.recent_configures().last().map(|c| c.size);
        if size.is_some() {
            window.ack_last_and_commit();
        }
        size
    };
    let before = configure(&mut f).unwrap();
    f.double_roundtrip(id);

    let text_height = f.niri().config.borrow().layout.labels.text_height as i32;

    f.niri_state().do_action(
        Action::SetColumnLabel {
            id: None,
            label: label("project", Some("sunstone")),
        },
        false,
    );
    f.double_roundtrip(id);
    assert_eq!(configure(&mut f), Some((before.0, before.1 - text_height)));
    f.double_roundtrip(id);
    let mapped = f.niri().layout.focus().unwrap();
    // A column label isn't a window label.
    assert!(mapped.labels().is_empty());
    let window = mapped.window.clone();
    assert_eq!(f.niri().layout.column_labels(&window).len(), 1);
    let mut labelled = Vec::new();
    f.niri()
        .layout
        .with_column_labels(|mapped, labels| labelled.push((mapped.window.clone(), labels.len())));
    assert_eq!(labelled, [(window.clone(), 1)]);

    f.niri_state().do_action(
        Action::UnsetColumnLabel {
            id: None,
            key: String::from("project"),
        },
        false,
    );
    f.double_roundtrip(id);
    assert_eq!(configure(&mut f), Some(before));
    assert!(f.niri().layout.column_labels(&window).is_empty());
    let mut any = false;
    f.niri().layout.with_column_labels(|_, _| any = true);
    assert!(!any);
}

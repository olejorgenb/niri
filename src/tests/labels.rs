use niri_config::{Action, Label, LabelSide};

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

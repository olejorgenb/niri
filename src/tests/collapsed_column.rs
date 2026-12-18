use super::*;
use crate::layout::LayoutElement as _;
use crate::niri::KeyboardFocus;

#[test]
fn collapse_keeps_wayland_configure_size_and_clears_keyboard_focus() {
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
    let before = f
        .client(id)
        .window(&surface)
        .recent_configures()
        .last()
        .unwrap()
        .size;
    f.client(id).window(&surface).ack_last_and_commit();
    f.double_roundtrip(id);
    let actual = f.niri().layout.focus().unwrap().size();
    let _ = f.client(id).window(&surface).recent_configures().count();

    f.niri().layout.toggle_column_collapsed();
    f.double_roundtrip(id);
    let configs: Vec<_> = f
        .client(id)
        .window(&surface)
        .recent_configures()
        .cloned()
        .collect();
    assert!(
        !configs.is_empty(),
        "deactivation should configure the client"
    );
    assert!(configs.iter().all(|c| c.size == before));
    assert_eq!(f.niri().layout.focus().unwrap().size(), actual);
    assert!(matches!(
        f.niri().keyboard_focus,
        KeyboardFocus::Layout { surface: None }
    ));

    // Repeated server refreshes must not turn the strip width into a client size.
    f.niri().queue_redraw_all();
    f.double_roundtrip(id);
    assert!(f
        .client(id)
        .window(&surface)
        .recent_configures()
        .all(|c| c.size == before));
    f.niri().layout.toggle_column_collapsed();
    f.double_roundtrip(id);
    assert!(f
        .client(id)
        .window(&surface)
        .recent_configures()
        .all(|c| c.size == before));
    assert!(matches!(
        f.niri().keyboard_focus,
        KeyboardFocus::Layout { surface: Some(_) }
    ));
}

#[test]
fn collapsed_column_bind_context() {
    use niri_config::BindContext;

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
    assert!(f.niri().bind_contexts().is_empty());

    f.niri().layout.toggle_column_collapsed();
    f.double_roundtrip(id);
    assert_eq!(f.niri().bind_contexts(), [BindContext::ColumnCollapsed]);

    f.niri().layout.toggle_column_collapsed();
    f.double_roundtrip(id);
    assert!(f.niri().bind_contexts().is_empty());
}

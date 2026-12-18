use niri_config::BindContext;
use smithay::reexports::wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::Layer;
use smithay::reexports::wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::KeyboardInteractivity;

use super::*;
use crate::niri::KeyboardFocus;
use crate::tests::client::LayerConfigureProps;

fn set_up_window() -> (Fixture, client::ClientId) {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    let id = f.add_client();

    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    window.commit();
    f.roundtrip(id);

    let window = f.client(id).window(&surface);
    window.attach_new_buffer();
    window.set_size(100, 100);
    window.ack_last_and_commit();
    f.double_roundtrip(id);

    (f, id)
}

#[test]
fn floating_context_follows_focused_window() {
    let (mut f, id) = set_up_window();
    assert!(f.niri().bind_contexts().is_empty());

    f.niri().layout.toggle_window_floating(None);
    f.double_roundtrip(id);
    assert_eq!(f.niri().bind_contexts(), [BindContext::Floating]);

    f.niri().layout.toggle_window_floating(None);
    f.double_roundtrip(id);
    assert!(f.niri().bind_contexts().is_empty());
}

#[test]
fn no_context_while_layer_shell_has_keyboard_focus() {
    let (mut f, id) = set_up_window();

    f.niri().layout.toggle_window_floating(None);
    f.double_roundtrip(id);
    assert_eq!(f.niri().bind_contexts(), [BindContext::Floating]);

    // Map a layer-shell surface with exclusive keyboard focus, like a launcher.
    let layer = f.client(id).create_layer(None, Layer::Overlay, "");
    let surface = layer.surface.clone();
    layer.set_configure_props(LayerConfigureProps {
        size: Some((100, 100)),
        kb_interactivity: Some(KeyboardInteractivity::Exclusive),
        ..Default::default()
    });
    layer.commit();
    f.roundtrip(id);

    let layer = f.client(id).layer(&surface);
    layer.attach_new_buffer();
    layer.set_size(100, 100);
    layer.ack_last_and_commit();
    f.double_roundtrip(id);

    assert!(matches!(
        f.niri().keyboard_focus,
        KeyboardFocus::LayerShell { .. }
    ));
    // The floating window is still the layout focus, but it doesn't have the keyboard.
    assert!(f
        .niri()
        .layout
        .active_workspace()
        .unwrap()
        .floating_is_active());
    assert!(f.niri().bind_contexts().is_empty());
}

use super::*;

fn single_column() -> Layout<TestWindow> {
    check_ops([
        Op::AddOutput(1),
        Op::AddWindow {
            params: TestWindowParams::new(1),
        },
        Op::Communicate(1),
        Op::CompleteAnimations,
    ])
}

fn window_layout(layout: &Layout<TestWindow>) -> niri_ipc::WindowLayout {
    let mut result = None;
    layout.with_windows(|_, _, _, info| result = Some(info));
    result.unwrap()
}

#[test]
fn collapse_preserves_client_size_and_restores_width() {
    let mut layout = single_column();
    let before = window_layout(&layout);
    let requested = layout.focus().unwrap().requested_size();
    for _ in 0..3 {
        check_ops_on_layout(
            &mut layout,
            [
                Op::ToggleColumnCollapsed,
                Op::Refresh { is_active: true },
                Op::Communicate(1),
            ],
        );
        let collapsed = window_layout(&layout);
        assert!(collapsed.is_column_collapsed);
        assert_eq!(collapsed.tile_size.0, 32.);
        assert_eq!(collapsed.window_size, before.window_size);
        assert_eq!(layout.focus().unwrap().requested_size(), requested);
        check_ops_on_layout(&mut layout, [Op::ToggleColumnCollapsed, Op::Communicate(1)]);
        assert_eq!(window_layout(&layout).tile_size, before.tile_size);
    }
}

#[test]
fn collapsed_strip_never_hits_the_hidden_client() {
    let mut layout = single_column();
    check_ops_on_layout(
        &mut layout,
        [Op::ToggleColumnCollapsed, Op::CompleteAnimations],
    );
    let scrolling = layout.active_workspace().unwrap().scrolling();
    let (_, pos, visible) = scrolling.tiles_with_render_positions().next().unwrap();
    assert!(!visible);
    assert!(matches!(
        scrolling.window_under(pos + Point::from((10., 10.))),
        Some((_, HitType::Activate { .. }))
    ));
    assert!(scrolling
        .window_under(pos + Point::from((100., 10.)))
        .is_none());
    check_ops_on_layout(&mut layout, [Op::FocusWindow(1)]);
    assert!(!window_layout(&layout).is_column_collapsed);
}

#[test]
fn collapse_rejects_stacks_tabs_and_floating() {
    let mut layout = single_column();
    check_ops_on_layout(
        &mut layout,
        [Op::ToggleColumnTabbedDisplay, Op::ToggleColumnCollapsed],
    );
    assert!(!window_layout(&layout).is_column_collapsed);
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleColumnTabbedDisplay,
            Op::AddWindow {
                params: TestWindowParams::new(2),
            },
            Op::ConsumeOrExpelWindowLeft { id: None },
            Op::ToggleColumnCollapsed,
        ],
    );
    layout.with_windows(|_, _, _, info| assert!(!info.is_column_collapsed));
    layout.toggle_window_floating(None);
    layout.toggle_column_collapsed();
    layout.with_windows(|_, _, _, info| assert!(!info.is_column_collapsed));
}

#[test]
fn adding_to_collapsed_column_restores_it() {
    let mut layout = single_column();
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleColumnCollapsed,
            Op::AddWindow {
                params: TestWindowParams::new(2),
            },
            Op::ConsumeOrExpelWindowLeft { id: None },
        ],
    );
    layout.with_windows(|_, _, _, info| assert!(!info.is_column_collapsed));
}

#[test]
fn collapsed_client_ignores_layout_size_changes_until_restore() {
    let mut layout = single_column();
    let size = layout.focus().unwrap().requested_size();
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleColumnCollapsed,
            Op::SetColumnWidth(SizeChange::SetFixed(800)),
            Op::Refresh { is_active: true },
            Op::Communicate(1),
        ],
    );
    assert_eq!(layout.focus().unwrap().requested_size(), size);
    check_ops_on_layout(&mut layout, [Op::ToggleColumnCollapsed, Op::Communicate(1)]);
    assert_eq!(layout.focus().unwrap().requested_size().unwrap().w, 800);
}

#[test]
fn collapsing_reclaims_width_despite_client_minimum() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        Op::AddWindow {
            params: TestWindowParams {
                min_max_size: (Size::from((600, 100)), Size::from((0, 0))),
                ..TestWindowParams::new(1)
            },
        },
        Op::Communicate(1),
        Op::AddWindow {
            params: TestWindowParams::new(2),
        },
        Op::Communicate(2),
        Op::FocusWindow(1),
        Op::CompleteAnimations,
    ]);
    let separation = |layout: &Layout<TestWindow>| {
        let scrolling = layout.active_workspace().unwrap().scrolling();
        let mut positions: Vec<_> = scrolling
            .tiles_with_render_positions()
            .map(|(t, p, _)| (*t.window().id(), p.x))
            .collect();
        positions.sort_by_key(|(id, _)| *id);
        positions[1].1 - positions[0].1
    };
    let mut original_width = 0.;
    layout.with_windows(|win, _, _, info| {
        if *win.id() == 1 {
            original_width = info.tile_size.0;
        }
    });
    let before = separation(&layout);
    check_ops_on_layout(
        &mut layout,
        [Op::ToggleColumnCollapsed, Op::CompleteAnimations],
    );
    assert_eq!(before - separation(&layout), original_width - 32.);
    assert!(layout.focus().unwrap().size().w >= 600);
}

#[test]
fn collapsed_column_survives_configuration_changes_and_output_removal() {
    let mut layout = single_column();
    let requested = layout.focus().unwrap().requested_size();
    layout.toggle_column_collapsed();
    let mut config = Config::default();
    config.layout.gaps = 40.;
    layout.update_config(&config);
    layout.verify_invariants();
    assert_eq!(layout.focus().unwrap().requested_size(), requested);
    check_ops_on_layout(&mut layout, [Op::RemoveOutput(1), Op::AddOutput(1)]);
    assert!(layout.is_window_collapsed(&1));
    assert_eq!(layout.focus().unwrap().requested_size(), requested);
    check_ops_on_layout(&mut layout, [Op::ToggleColumnCollapsed, Op::Communicate(1)]);
}

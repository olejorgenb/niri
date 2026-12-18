use super::*;

/// One column with windows 1 (top) and 2 (bottom, focused).
fn stacked_column() -> Layout<TestWindow> {
    check_ops([
        Op::AddOutput(1),
        Op::AddWindow {
            params: TestWindowParams::new(1),
        },
        Op::AddWindow {
            params: TestWindowParams::new(2),
        },
        Op::ConsumeOrExpelWindowLeft { id: None },
        Op::Communicate(1),
        Op::Communicate(2),
        Op::CompleteAnimations,
    ])
}

fn layouts(layout: &Layout<TestWindow>) -> Vec<niri_ipc::WindowLayout> {
    let mut rv = Vec::new();
    layout.with_windows(|win, _, _, info| rv.push((*win.id(), info)));
    rv.sort_by_key(|(id, _)| *id);
    rv.into_iter().map(|(_, info)| info).collect()
}

fn requested(layout: &Layout<TestWindow>, id: usize) -> Option<Size<i32, Logical>> {
    let mut rv = None;
    layout.with_windows(|win, _, _, _| {
        if *win.id() == id {
            rv = win.requested_size();
        }
    });
    rv
}

fn ys(layout: &Layout<TestWindow>) -> Vec<f64> {
    let scrolling = layout.active_workspace().unwrap().scrolling();
    let mut ys: Vec<_> = scrolling
        .tiles_with_render_positions()
        .map(|(tile, pos, _)| (*tile.window().id(), pos.y))
        .collect();
    ys.sort_by_key(|(id, _)| *id);
    ys.into_iter().map(|(_, y)| y).collect()
}

#[test]
fn collapse_keeps_client_size_and_gives_height_to_other_windows() {
    let mut layout = stacked_column();
    let before = layouts(&layout);
    let requested_2 = requested(&layout, 2);
    for _ in 0..3 {
        check_ops_on_layout(
            &mut layout,
            [
                Op::ToggleWindowCollapsed,
                Op::Communicate(1),
                Op::Communicate(2),
                Op::CompleteAnimations,
            ],
        );
        let collapsed = layouts(&layout);
        assert!(collapsed[1].is_window_collapsed);
        assert!(!collapsed[1].is_column_collapsed);
        assert_eq!(collapsed[1].tile_size, (before[1].tile_size.0, 32.));
        assert_eq!(collapsed[1].window_size, before[1].window_size);
        assert_eq!(requested(&layout, 2), requested_2);
        assert_eq!(
            collapsed[0].tile_size.1,
            before[0].tile_size.1 + before[1].tile_size.1 - 32.
        );
        // The row stays where the window was; the client is hidden.
        let scrolling = layout.active_workspace().unwrap().scrolling();
        let visible: Vec<_> = scrolling
            .tiles_with_render_positions()
            .map(|(tile, _, visible)| (*tile.window().id(), visible))
            .collect();
        assert!(visible.contains(&(2, false)));
        assert!(visible.contains(&(1, true)));

        check_ops_on_layout(
            &mut layout,
            [
                Op::ToggleWindowCollapsed,
                Op::Communicate(1),
                Op::Communicate(2),
                Op::CompleteAnimations,
            ],
        );
        assert_eq!(layouts(&layout), before);
        assert_eq!(requested(&layout, 2), requested_2);
    }
}

#[test]
fn collapse_rejects_single_windows_tabs_and_last_expanded_window() {
    let layout = check_ops([
        Op::AddOutput(1),
        Op::AddWindow {
            params: TestWindowParams::new(1),
        },
        Op::ToggleWindowCollapsed,
    ]);
    assert!(!layout.is_window_collapsed(&1));

    let mut layout = stacked_column();
    check_ops_on_layout(
        &mut layout,
        [Op::ToggleColumnTabbedDisplay, Op::ToggleWindowCollapsed],
    );
    assert!(!layout.is_window_collapsed(&2));

    let mut layout = stacked_column();
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleWindowCollapsed,
            Op::FocusWindowUp,
            Op::ToggleWindowCollapsed,
        ],
    );
    assert!(layout.is_window_collapsed(&2));
    assert!(!layout.is_window_collapsed(&1));

    // Nor does a collapsed column collapse its window separately.
    let layout = check_ops([
        Op::AddOutput(1),
        Op::AddWindow {
            params: TestWindowParams::new(1),
        },
        Op::ToggleColumnCollapsed,
        Op::ToggleWindowCollapsed,
        Op::ToggleColumnCollapsed,
    ]);
    assert!(!layout.is_window_collapsed(&1));
    layout.verify_invariants();
}

#[test]
fn tabbed_display_restores_collapsed_windows() {
    let mut layout = stacked_column();
    check_ops_on_layout(
        &mut layout,
        [Op::ToggleWindowCollapsed, Op::ToggleColumnTabbedDisplay],
    );
    assert!(!layout.is_window_collapsed(&2));
}

#[test]
fn removing_last_expanded_window_restores_a_collapsed_one() {
    // Close window 1, or expel it into its own column.
    for op in [Op::CloseWindow(1), Op::ExpelWindowFromColumn] {
        let mut layout = stacked_column();
        check_ops_on_layout(
            &mut layout,
            [Op::ToggleWindowCollapsed, Op::FocusWindowUp, op.clone()],
        );
        assert!(!layout.is_window_collapsed(&2), "{op:?}");
    }

    // A collapsed window leaving its column is restored too.
    let mut layout = stacked_column();
    check_ops_on_layout(
        &mut layout,
        [Op::ToggleWindowCollapsed, Op::ExpelWindowFromColumn],
    );
    assert!(!layout.is_window_collapsed(&2));
}

#[test]
fn height_actions_on_collapsed_window_are_ignored() {
    let ops = [
        Op::SetWindowHeight {
            id: None,
            change: SizeChange::SetFixed(300),
        },
        Op::SetWindowHeight {
            id: Some(2),
            change: SizeChange::SetFixed(300),
        },
        Op::SwitchPresetWindowHeight { id: None },
        Op::SwitchPresetWindowHeight { id: Some(2) },
    ];
    for op in ops {
        // Sanity check: the action does change an expanded window.
        let mut layout = stacked_column();
        let size = requested(&layout, 2);
        check_ops_on_layout(&mut layout, [op.clone(), Op::Communicate(2)]);
        assert_ne!(requested(&layout, 2), size, "{op:?}");

        let mut layout = stacked_column();
        let before = layouts(&layout);
        check_ops_on_layout(
            &mut layout,
            [
                Op::ToggleWindowCollapsed,
                op.clone(),
                Op::ToggleWindowCollapsed,
                Op::Communicate(1),
                Op::Communicate(2),
                Op::CompleteAnimations,
            ],
        );
        assert_eq!(requested(&layout, 2), size, "{op:?}");
        assert_eq!(layouts(&layout), before, "{op:?}");
    }
}

#[test]
fn fixed_height_neighbour_fills_the_column() {
    let mut layout = stacked_column();
    check_ops_on_layout(
        &mut layout,
        [
            Op::FocusWindowUp,
            Op::SetWindowHeight {
                id: None,
                change: SizeChange::SetFixed(200),
            },
            Op::Communicate(1),
            Op::Communicate(2),
            Op::FocusWindowDown,
            Op::CompleteAnimations,
        ],
    );
    let before = layouts(&layout);
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleWindowCollapsed,
            Op::Communicate(1),
            Op::CompleteAnimations,
        ],
    );
    let collapsed = layouts(&layout);
    assert_eq!(
        collapsed[0].tile_size.1,
        before[0].tile_size.1 + before[1].tile_size.1 - 32.
    );

    // The stored fixed height comes back with the collapsed window.
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleWindowCollapsed,
            Op::Communicate(1),
            Op::Communicate(2),
            Op::CompleteAnimations,
        ],
    );
    assert_eq!(layouts(&layout), before);
}

#[test]
fn navigation_selects_and_activation_restores() {
    let mut layout = stacked_column();
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleWindowCollapsed,
            Op::FocusWindowUp,
            Op::FocusWindowDown,
        ],
    );
    assert_eq!(layout.focus().unwrap().id(), &2);
    assert!(layout.is_window_collapsed(&2));

    layout.activate_window_without_restoring(&1);
    layout.activate_window_without_restoring(&2);
    assert!(layout.is_window_collapsed(&2));

    check_ops_on_layout(&mut layout, [Op::FocusWindowUp, Op::FocusWindow(2)]);
    assert!(!layout.is_window_collapsed(&2));
    assert_eq!(layout.focus().unwrap().id(), &2);
}

#[test]
fn row_is_hit_but_hidden_client_is_not() {
    let mut layout = stacked_column();
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleWindowCollapsed,
            Op::Communicate(1),
            Op::CompleteAnimations,
        ],
    );
    let scrolling = layout.active_workspace().unwrap().scrolling();
    let (_, pos, _) = scrolling
        .tiles_with_render_positions()
        .find(|(tile, _, _)| *tile.window().id() == 2)
        .unwrap();
    let hit = scrolling.window_under(pos + Point::from((10., 10.)));
    assert!(matches!(
        hit,
        Some((win, HitType::Activate { is_tab_indicator: true })) if *win.id() == 2
    ));
    // Below the row, where the client used to be, there is only the gap and empty space.
    assert!(scrolling
        .window_under(pos + Point::from((10., 100.)))
        .is_none());
}

#[test]
fn collapse_and_restore_slide_windows_below() {
    let mut ops = vec![Op::AddOutput(1)];
    for id in 1..=3 {
        ops.push(Op::AddWindow {
            params: TestWindowParams::new(id),
        });
        if id > 1 {
            ops.push(Op::ConsumeOrExpelWindowLeft { id: None });
        }
    }
    ops.extend([
        Op::Communicate(1),
        Op::Communicate(2),
        Op::Communicate(3),
        Op::FocusWindow(2),
        Op::CompleteAnimations,
    ]);
    let mut layout = check_ops(ops);

    for _ in 0..2 {
        let before = ys(&layout);
        check_ops_on_layout(&mut layout, [Op::ToggleWindowCollapsed]);
        assert_eq!(ys(&layout), before, "toggle jumped");
        check_ops_on_layout(
            &mut layout,
            [
                Op::Communicate(1),
                Op::Communicate(2),
                Op::Communicate(3),
                Op::CompleteAnimations,
            ],
        );
        assert_ne!(ys(&layout), before);
    }
}

#[test]
fn active_window_collapsed_query() {
    let mut layout = stacked_column();
    let ws = |layout: &Layout<TestWindow>| {
        let ws = layout.active_workspace().unwrap();
        (
            ws.is_active_column_collapsed(),
            ws.is_active_window_collapsed(),
        )
    };
    assert_eq!(ws(&layout), (false, false));

    check_ops_on_layout(&mut layout, [Op::ToggleWindowCollapsed]);
    assert_eq!(ws(&layout), (false, true));

    // The other window in the column is expanded.
    check_ops_on_layout(&mut layout, [Op::FocusWindowUp]);
    assert_eq!(ws(&layout), (false, false));

    check_ops_on_layout(
        &mut layout,
        [Op::FocusWindowDown, Op::ToggleWindowCollapsed],
    );
    assert_eq!(ws(&layout), (false, false));
}

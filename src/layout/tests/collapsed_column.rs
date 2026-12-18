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
fn size_actions_on_collapsed_column_are_ignored() {
    let ops = [
        Op::SetColumnWidth(SizeChange::SetFixed(800)),
        Op::SetWindowWidth {
            id: Some(1),
            change: SizeChange::SetFixed(800),
        },
        Op::SetWindowHeight {
            id: None,
            change: SizeChange::SetFixed(300),
        },
        Op::SwitchPresetColumnWidth,
        Op::SwitchPresetWindowWidth { id: None },
        Op::SwitchPresetWindowHeight { id: None },
        Op::MaximizeColumn,
        Op::ExpandColumnToAvailableWidth,
    ];
    for op in ops {
        // Sanity check: the action does change an expanded column.
        let mut layout = single_column();
        let size = layout.focus().unwrap().requested_size();
        check_ops_on_layout(&mut layout, [op.clone(), Op::Communicate(1)]);
        assert_ne!(layout.focus().unwrap().requested_size(), size, "{op:?}");

        let mut layout = single_column();
        let before = window_layout(&layout);
        check_ops_on_layout(
            &mut layout,
            [
                Op::ToggleColumnCollapsed,
                op.clone(),
                Op::Refresh { is_active: true },
                Op::Communicate(1),
                Op::ToggleColumnCollapsed,
                Op::Communicate(1),
                Op::CompleteAnimations,
            ],
        );
        assert_eq!(layout.focus().unwrap().requested_size(), size, "{op:?}");
        assert_eq!(window_layout(&layout).tile_size, before.tile_size, "{op:?}");
    }
}

#[test]
fn fit_window_actions_skip_collapsed_neighbours() {
    for (collapse_idx, op) in [(2, Op::FitRightWindow), (1, Op::FitLeftWindow)] {
        let setup = |collapse: bool, apply: bool| {
            let mut ops = vec![Op::AddOutput(1)];
            for id in 1..=2 {
                ops.extend([
                    Op::AddWindow {
                        params: TestWindowParams::new(id),
                    },
                    Op::Communicate(id),
                    Op::SetColumnWidth(SizeChange::SetProportion(80.)),
                    Op::Communicate(id),
                ]);
            }
            ops.extend([Op::FocusWindow(collapse_idx), Op::CompleteAnimations]);
            if collapse {
                ops.push(Op::ToggleColumnCollapsed);
            }
            // Focus the other column without restoring the collapsed one.
            ops.push(if collapse_idx == 2 {
                Op::FocusColumnLeft
            } else {
                Op::FocusColumnRight
            });
            ops.push(Op::CompleteAnimations);
            if apply {
                ops.push(op.clone());
            }
            ops.push(Op::Communicate(collapse_idx));
            check_ops(ops)
        };
        let requested = |layout: &Layout<TestWindow>| {
            let mut size = None;
            layout.with_windows(|win, _, _, _| {
                if *win.id() == collapse_idx {
                    size = win.requested_size();
                }
            });
            size
        };

        // Sanity check: the action resizes an expanded neighbour.
        assert_ne!(
            requested(&setup(false, true)),
            requested(&setup(false, false)),
            "{op:?}"
        );

        let collapsed = setup(true, true);
        assert!(collapsed.is_window_collapsed(&collapse_idx), "{op:?}");
        assert_eq!(
            requested(&collapsed),
            requested(&setup(true, false)),
            "{op:?}"
        );
    }
}

#[test]
fn activating_without_restoring_keeps_column_collapsed() {
    let mut layout = single_column();
    check_ops_on_layout(
        &mut layout,
        [
            Op::AddWindow {
                params: TestWindowParams::new(2),
            },
            Op::FocusWindow(1),
            Op::ToggleColumnCollapsed,
            Op::FocusWindow(2),
        ],
    );
    layout.activate_window_without_restoring(&1);
    assert!(layout.is_window_collapsed(&1));
    assert_eq!(layout.focus().unwrap().id(), &1);
    layout.verify_invariants();
}

#[test]
fn collapsed_strip_keeps_bottom_gap() {
    let mut layout = single_column();
    layout.toggle_column_collapsed();
    let mut config = Config::default();
    config.layout.gaps = 100.;
    layout.update_config(&config);
    // The client keeps its old, taller size while collapsed.
    assert!(layout.focus().unwrap().size().h > 720 - 200);
    let height = window_layout(&layout).tile_size.1;
    assert_eq!(height, 720. - 200.);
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

#[test]
fn collapse_and_restore_slide_other_columns() {
    let xs = |layout: &Layout<TestWindow>| {
        let scrolling = layout.active_workspace().unwrap().scrolling();
        let mut xs: Vec<_> = scrolling
            .tiles_with_render_positions()
            .map(|(tile, pos, _)| (*tile.window().id(), pos.x))
            .collect();
        xs.sort_by_key(|(id, _)| *id);
        xs
    };

    let mut ops = vec![Op::AddOutput(1)];
    for id in 1..=3 {
        ops.extend([
            Op::AddWindow {
                params: TestWindowParams::new(id),
            },
            Op::Communicate(id),
            Op::SetColumnWidth(SizeChange::SetProportion(30.)),
            Op::Communicate(id),
        ]);
    }
    ops.extend([Op::FocusWindow(1), Op::CompleteAnimations]);
    let mut layout = check_ops(ops);

    // Collapse with the column itself active: the columns to its right slide.
    let before = xs(&layout);
    check_ops_on_layout(&mut layout, [Op::ToggleColumnCollapsed]);
    assert_eq!(xs(&layout), before, "collapse jumped");
    check_ops_on_layout(&mut layout, [Op::CompleteAnimations]);
    let collapsed = xs(&layout);
    assert_ne!(collapsed, before);

    // Restore from a column to the right: the view anchor is on the other side.
    check_ops_on_layout(
        &mut layout,
        [
            Op::FocusColumnRight,
            Op::FocusColumnRight,
            Op::CompleteAnimations,
        ],
    );
    let before = xs(&layout);
    check_ops_on_layout(&mut layout, [Op::FocusWindow(1)]);
    assert!(!layout.is_window_collapsed(&1));
    assert_eq!(xs(&layout), before, "restore jumped");
    check_ops_on_layout(&mut layout, [Op::CompleteAnimations]);
    assert_ne!(xs(&layout), before);
}

#[test]
fn active_column_collapsed_query() {
    let mut layout = single_column();
    let ws = |layout: &Layout<TestWindow>| {
        let ws = layout.active_workspace().unwrap();
        (
            ws.is_active_column_collapsed(),
            ws.is_active_window_collapsed(),
        )
    };
    assert_eq!(ws(&layout), (false, false));

    check_ops_on_layout(&mut layout, [Op::ToggleColumnCollapsed]);
    assert_eq!(ws(&layout), (true, false));

    check_ops_on_layout(&mut layout, [Op::ToggleColumnCollapsed]);
    assert_eq!(ws(&layout), (false, false));

    check_ops_on_layout(&mut layout, [Op::ToggleColumnCollapsed]);
    assert_eq!(ws(&layout), (true, false));

    // A focused floating window isn't in the collapsed column.
    check_ops_on_layout(
        &mut layout,
        [
            Op::AddWindow {
                params: TestWindowParams::new(2),
            },
            Op::ToggleWindowFloating { id: None },
        ],
    );
    assert!(layout.active_workspace().unwrap().floating_is_active());
    assert_eq!(ws(&layout), (false, false));
}

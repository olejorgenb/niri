use niri_config::ColumnInsertionPosition;

use super::*;

fn two_columns(rule: Option<ColumnInsertionPosition>) -> Layout<TestWindow> {
    let mut layout = check_ops([Op::AddOutput(1)]);
    for id in 1..=4 {
        let params = TestWindowParams {
            rules: Some(ResolvedWindowRules {
                column_insertion_position: rule,
                ..Default::default()
            }),
            ..TestWindowParams::new(id)
        };
        check_ops_on_layout(&mut layout, [Op::AddWindow { params }]);
        if id % 2 == 0 {
            check_ops_on_layout(&mut layout, [Op::ConsumeOrExpelWindowLeft { id: None }]);
        }
    }
    layout
}

fn columns(layout: &Layout<TestWindow>) -> Vec<Vec<usize>> {
    layout
        .active_workspace()
        .unwrap()
        .scrolling()
        .columns()
        .map(|col| col.tiles().map(|(tile, _)| *tile.window().id()).collect())
        .collect()
}

#[test]
fn move_window_to_column_preserves_position_and_focus() {
    for (id, direction, expected) in [
        (1, ScrollDirection::Right, vec![vec![2], vec![1, 3, 4]]),
        (2, ScrollDirection::Right, vec![vec![1], vec![3, 4, 2]]),
        (3, ScrollDirection::Left, vec![vec![3, 1, 2], vec![4]]),
        (4, ScrollDirection::Left, vec![vec![1, 2, 4], vec![3]]),
    ] {
        let mut layout = two_columns(None);
        check_ops_on_layout(
            &mut layout,
            [Op::FocusWindow(id), Op::MoveWindowToColumn(direction)],
        );
        assert_eq!(columns(&layout), expected);
        assert_eq!(layout.focus().map(|w| *w.id()), Some(id));
    }
}

#[test]
fn move_window_to_column_rule_overrides_position() {
    for (rule, id, direction, expected) in [
        (
            ColumnInsertionPosition::Top,
            2,
            ScrollDirection::Right,
            vec![vec![1], vec![2, 3, 4]],
        ),
        (
            ColumnInsertionPosition::Bottom,
            1,
            ScrollDirection::Right,
            vec![vec![2], vec![3, 4, 1]],
        ),
        (
            ColumnInsertionPosition::Top,
            4,
            ScrollDirection::Left,
            vec![vec![4, 1, 2], vec![3]],
        ),
        (
            ColumnInsertionPosition::Bottom,
            3,
            ScrollDirection::Left,
            vec![vec![1, 2, 3], vec![4]],
        ),
    ] {
        let mut layout = two_columns(Some(rule));
        check_ops_on_layout(
            &mut layout,
            [Op::FocusWindow(id), Op::MoveWindowToColumn(direction)],
        );
        assert_eq!(columns(&layout), expected);
        assert_eq!(layout.focus().map(|w| *w.id()), Some(id));
    }
}

#[test]
fn move_window_to_column_remembers_position_through_edge() {
    for (id, outward, inward, expelled) in [
        (
            1,
            ScrollDirection::Left,
            ScrollDirection::Right,
            vec![vec![1], vec![2], vec![3, 4]],
        ),
        (
            2,
            ScrollDirection::Left,
            ScrollDirection::Right,
            vec![vec![2], vec![1], vec![3, 4]],
        ),
        (
            3,
            ScrollDirection::Right,
            ScrollDirection::Left,
            vec![vec![1, 2], vec![4], vec![3]],
        ),
        (
            4,
            ScrollDirection::Right,
            ScrollDirection::Left,
            vec![vec![1, 2], vec![3], vec![4]],
        ),
    ] {
        let mut layout = two_columns(None);
        check_ops_on_layout(
            &mut layout,
            [Op::FocusWindow(id), Op::MoveWindowToColumn(outward)],
        );
        assert_eq!(columns(&layout), expelled);
        // A solitary window at the edge stays put.
        check_ops_on_layout(&mut layout, [Op::MoveWindowToColumn(outward)]);
        assert_eq!(columns(&layout), expelled);
        check_ops_on_layout(&mut layout, [Op::MoveWindowToColumn(inward)]);
        assert_eq!(columns(&layout), vec![vec![1, 2], vec![3, 4]]);
        assert_eq!(layout.focus().map(|w| *w.id()), Some(id));
    }
}

#[test]
fn move_window_to_column_singleton_defaults_to_bottom() {
    for (id, direction, expected) in [
        (1, ScrollDirection::Right, vec![vec![2, 1]]),
        (2, ScrollDirection::Left, vec![vec![1, 2]]),
    ] {
        let mut layout = check_ops([
            Op::AddOutput(1),
            Op::AddWindow {
                params: TestWindowParams::new(1),
            },
            Op::AddWindow {
                params: TestWindowParams::new(2),
            },
            Op::FocusWindow(id),
        ]);
        check_ops_on_layout(&mut layout, [Op::MoveWindowToColumn(direction)]);
        assert_eq!(columns(&layout), expected);
        assert_eq!(layout.focus().map(|w| *w.id()), Some(id));
    }
}

#[test]
fn move_window_to_column_empty_and_floating() {
    check_ops([
        Op::MoveWindowToColumn(ScrollDirection::Left),
        Op::MoveWindowToColumn(ScrollDirection::Right),
        Op::AddOutput(1),
        Op::MoveWindowToColumn(ScrollDirection::Left),
        Op::MoveWindowToColumn(ScrollDirection::Right),
    ]);
    let mut layout = two_columns(None);
    check_ops_on_layout(
        &mut layout,
        [Op::AddWindow {
            params: TestWindowParams {
                is_floating: true,
                ..TestWindowParams::new(5)
            },
        }],
    );
    check_ops_on_layout(
        &mut layout,
        [
            Op::MoveWindowToColumn(ScrollDirection::Left),
            Op::MoveWindowToColumn(ScrollDirection::Right),
        ],
    );
    assert_eq!(columns(&layout), vec![vec![1, 2], vec![3, 4]]);
    assert_eq!(layout.focus().map(|w| *w.id()), Some(5));
}

#[test]
fn move_window_to_column_tabbed_and_fullscreen() {
    for tabbed in [false, true] {
        for fullscreen in [false, true] {
            for id in 1..=4 {
                let mut layout = two_columns(None);
                if tabbed {
                    check_ops_on_layout(
                        &mut layout,
                        [
                            Op::FocusWindow(1),
                            Op::ToggleColumnTabbedDisplay,
                            Op::FocusWindow(3),
                            Op::ToggleColumnTabbedDisplay,
                        ],
                    );
                }
                if fullscreen {
                    check_ops_on_layout(
                        &mut layout,
                        [
                            Op::FullscreenWindow(1),
                            Op::Communicate(1),
                            Op::FullscreenWindow(3),
                            Op::Communicate(3),
                        ],
                    );
                }
                let direction = if id <= 2 {
                    ScrollDirection::Right
                } else {
                    ScrollDirection::Left
                };
                // Fullscreening in a normal column extracts the window first.
                let before = columns(&layout);
                let source_len = before.iter().find(|col| col.contains(&id)).unwrap().len();
                let expected_count = before.len() - usize::from(source_len == 1);
                check_ops_on_layout(
                    &mut layout,
                    [
                        Op::FocusWindow(id),
                        Op::MoveWindowToColumn(direction),
                        Op::Communicate(1),
                        Op::Communicate(2),
                        Op::Communicate(3),
                        Op::Communicate(4),
                        Op::CompleteAnimations,
                    ],
                );
                assert_eq!(columns(&layout).len(), expected_count);
                assert_eq!(layout.focus().map(|w| *w.id()), Some(id));
            }
        }
    }
}

#[test]
fn move_window_to_column_animation_starts_at_previous_position() {
    for rule in [
        None,
        Some(ColumnInsertionPosition::Top),
        Some(ColumnInsertionPosition::Bottom),
    ] {
        for singleton in [false, true] {
            for id in 1..=4 {
                let mut layout = two_columns(rule);
                if singleton {
                    let other = if id % 2 == 0 { id - 1 } else { id + 1 };
                    check_ops_on_layout(&mut layout, [Op::CloseWindow(other)]);
                }
                check_ops_on_layout(
                    &mut layout,
                    [
                        Op::FocusWindow(id),
                        Op::Communicate(1),
                        Op::Communicate(2),
                        Op::Communicate(3),
                        Op::Communicate(4),
                        Op::CompleteAnimations,
                    ],
                );
                let position = |layout: &Layout<TestWindow>| {
                    layout
                        .active_workspace()
                        .unwrap()
                        .tiles_with_render_positions()
                        .find(|(tile, _, _)| *tile.window().id() == id)
                        .unwrap()
                        .1
                };
                let before = position(&layout);
                let direction = if id <= 2 {
                    ScrollDirection::Right
                } else {
                    ScrollDirection::Left
                };
                check_ops_on_layout(&mut layout, [Op::MoveWindowToColumn(direction)]);
                let after = position(&layout);
                approx::assert_abs_diff_eq!(before.x, after.x, epsilon = 0.001);
                approx::assert_abs_diff_eq!(before.y, after.y, epsilon = 0.001);
            }
        }
    }
}

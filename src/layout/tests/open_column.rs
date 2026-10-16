use niri_config::{ColumnInsertionPosition, OpenColumn};

use super::*;

fn window(
    id: usize,
    open_column: Option<OpenColumn>,
    position: Option<ColumnInsertionPosition>,
) -> Op {
    let params = TestWindowParams {
        rules: Some(ResolvedWindowRules {
            open_column,
            column_insertion_position: position,
            ..Default::default()
        }),
        ..TestWindowParams::new(id)
    };
    Op::AddWindow { params }
}

/// Three columns, `[1] [2, 3] [4]`, with window 2 focused.
fn three_columns() -> Layout<TestWindow> {
    check_ops([
        Op::AddOutput(1),
        window(1, None, None),
        window(2, None, None),
        window(3, None, None),
        Op::ConsumeOrExpelWindowLeft { id: None },
        window(4, None, None),
        Op::FocusWindow(2),
    ])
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
fn open_column_placement() {
    for (open_column, position, expected) in [
        (None, None, vec![vec![1], vec![2, 3], vec![5], vec![4]]),
        (
            Some(OpenColumn::Right),
            None,
            vec![vec![1], vec![2, 3], vec![5], vec![4]],
        ),
        (
            Some(OpenColumn::Left),
            None,
            vec![vec![1], vec![5], vec![2, 3], vec![4]],
        ),
        (
            Some(OpenColumn::Focused),
            None,
            vec![vec![1], vec![2, 3, 5], vec![4]],
        ),
        (
            Some(OpenColumn::Focused),
            Some(ColumnInsertionPosition::Bottom),
            vec![vec![1], vec![2, 3, 5], vec![4]],
        ),
        (
            Some(OpenColumn::Focused),
            Some(ColumnInsertionPosition::Top),
            vec![vec![1], vec![5, 2, 3], vec![4]],
        ),
        // The insertion position doesn't matter for a new column.
        (
            Some(OpenColumn::Left),
            Some(ColumnInsertionPosition::Top),
            vec![vec![1], vec![5], vec![2, 3], vec![4]],
        ),
    ] {
        let mut layout = three_columns();
        check_ops_on_layout(&mut layout, [window(5, open_column, position)]);
        assert_eq!(columns(&layout), expected, "{open_column:?} {position:?}");
        assert_eq!(layout.focus().map(|w| *w.id()), Some(5));
    }
}

#[test]
fn open_column_focused_tabbed() {
    for (position, expected) in [
        (
            ColumnInsertionPosition::Top,
            vec![vec![1], vec![5, 2, 3], vec![4]],
        ),
        (
            ColumnInsertionPosition::Bottom,
            vec![vec![1], vec![2, 3, 5], vec![4]],
        ),
    ] {
        let mut layout = three_columns();
        check_ops_on_layout(
            &mut layout,
            [
                Op::SetColumnDisplay(ColumnDisplay::Tabbed),
                window(5, Some(OpenColumn::Focused), Some(position)),
            ],
        );
        assert_eq!(columns(&layout), expected, "{position:?}");
        assert_eq!(layout.focus().map(|w| *w.id()), Some(5));
    }
}

#[test]
fn open_column_on_empty_workspace() {
    for open_column in [OpenColumn::Right, OpenColumn::Left, OpenColumn::Focused] {
        let layout = check_ops([Op::AddOutput(1), window(1, Some(open_column), None)]);
        assert_eq!(columns(&layout), vec![vec![1]], "{open_column:?}");
    }
}

#[test]
fn open_column_focused_floating_window_floats() {
    let mut layout = three_columns();
    let params = TestWindowParams {
        is_floating: true,
        rules: Some(ResolvedWindowRules {
            open_column: Some(OpenColumn::Focused),
            ..Default::default()
        }),
        ..TestWindowParams::new(5)
    };
    check_ops_on_layout(&mut layout, [Op::AddWindow { params }]);
    assert_eq!(columns(&layout), vec![vec![1], vec![2, 3], vec![4]]);
    assert!(layout.active_workspace().unwrap().floating().has_window(&5));
}

#[test]
fn open_column_focused_next_to_fullscreen_opens_new_column() {
    for sizing_op in [
        Op::FullscreenWindow(2),
        Op::MaximizeWindowToEdges { id: Some(2) },
    ] {
        let mut layout = three_columns();
        check_ops_on_layout(
            &mut layout,
            [
                sizing_op.clone(),
                window(5, Some(OpenColumn::Focused), None),
            ],
        );

        // Window 5 opens in its own column, right after window 2's column.
        let columns = columns(&layout);
        let idx = columns.iter().position(|col| col.contains(&5)).unwrap();
        assert_eq!(columns[idx], vec![5], "{sizing_op:?}");
        assert!(columns[idx - 1].contains(&2), "{sizing_op:?}");
    }
}

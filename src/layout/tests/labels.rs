use super::*;

const BORDER: f64 = 4.;
const TEXT_HEIGHT: f64 = 20.;
const COLOR_ONLY_HEIGHT: f64 = 4.;

fn options() -> Options {
    let mut options = Options::default();
    options.layout.border.off = false;
    options.layout.border.width = BORDER;
    options.layout.labels.text_height = TEXT_HEIGHT;
    options.layout.labels.color_only_height = COLOR_ONLY_HEIGHT;
    options
}

fn settle(id: usize) -> [Op; 2] {
    [Op::Communicate(id), Op::CompleteAnimations]
}

fn label_op(id: usize, side: LabelSide, text: bool) -> Op {
    Op::SetWindowLabel {
        id,
        key: 0,
        side,
        text,
    }
}

fn info(layout: &Layout<TestWindow>, id: usize) -> niri_ipc::WindowLayout {
    let mut rv = None;
    layout.with_windows(|win, _, _, info| {
        if *win.id() == id {
            rv = Some(info);
        }
    });
    rv.unwrap()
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

fn tile(layout: &Layout<TestWindow>, id: usize) -> &Tile<TestWindow> {
    layout
        .active_workspace()
        .unwrap()
        .tiles()
        .find(|tile| *tile.window().id() == id)
        .unwrap()
}

/// Replaces the label with the given key on window `id`, then relayouts like the compositor.
fn set_label(layout: &mut Layout<TestWindow>, id: usize, label: Label) {
    let mut changed = false;
    layout.with_windows_mut(|win, _| {
        if win.0.id == id {
            changed = win.set_label(label.clone());
        }
    });
    if changed {
        layout.update_window(&id, None);
    }
}

fn one_window(params: TestWindowParams) -> Layout<TestWindow> {
    let id = params.id;
    let mut layout =
        check_ops_with_options(options(), [Op::AddOutput(1), Op::AddWindow { params }]);
    check_ops_on_layout(&mut layout, settle(id));
    layout
}

#[test]
fn top_label_shrinks_auto_height_window() {
    let mut layout = one_window(TestWindowParams::new(1));
    let before = info(&layout, 1);

    check_ops_on_layout(&mut layout, [label_op(1, LabelSide::Top, true)]);
    check_ops_on_layout(&mut layout, settle(1));
    let after = info(&layout, 1);

    assert_eq!(after.tile_size, before.tile_size);
    assert_eq!(after.window_size.0, before.window_size.0);
    assert_eq!(
        after.window_size.1,
        before.window_size.1 - TEXT_HEIGHT as i32
    );
    assert_eq!(after.window_offset_in_tile, (BORDER, BORDER + TEXT_HEIGHT));
}

#[test]
fn unset_label_restores_window_size() {
    let mut layout = one_window(TestWindowParams::new(1));
    let before = info(&layout, 1);

    check_ops_on_layout(&mut layout, [label_op(1, LabelSide::Bottom, false)]);
    check_ops_on_layout(&mut layout, settle(1));
    let labelled = info(&layout, 1);
    assert_eq!(
        labelled.window_size.1,
        before.window_size.1 - COLOR_ONLY_HEIGHT as i32
    );
    // A bottom label doesn't move the window.
    assert_eq!(labelled.window_offset_in_tile, (BORDER, BORDER));

    check_ops_on_layout(&mut layout, [Op::UnsetWindowLabel { id: 1, key: 0 }]);
    check_ops_on_layout(&mut layout, settle(1));
    let after = info(&layout, 1);
    assert_eq!(after.window_size, before.window_size);
    assert_eq!(after.window_offset_in_tile, before.window_offset_in_tile);
}

#[test]
fn left_label_narrows_window() {
    let mut layout = one_window(TestWindowParams::new(1));
    let before = info(&layout, 1);

    check_ops_on_layout(&mut layout, [label_op(1, LabelSide::Left, true)]);
    check_ops_on_layout(&mut layout, settle(1));
    let after = info(&layout, 1);

    // Column widths are tile widths.
    assert_eq!(after.tile_size, before.tile_size);
    assert_eq!(
        after.window_size.0,
        before.window_size.0 - TEXT_HEIGHT as i32
    );
    assert_eq!(after.window_offset_in_tile, (BORDER + TEXT_HEIGHT, BORDER));
}

#[test]
fn fixed_height_window_keeps_window_height() {
    let mut layout = check_ops_with_options(
        options(),
        [
            Op::AddOutput(1),
            Op::AddWindow {
                params: TestWindowParams::new(1),
            },
            Op::AddWindow {
                params: TestWindowParams::new(2),
            },
            Op::ConsumeOrExpelWindowLeft { id: None },
            Op::SetWindowHeight {
                id: Some(1),
                change: SizeChange::SetFixed(300),
            },
            Op::Communicate(1),
            Op::Communicate(2),
            Op::CompleteAnimations,
        ],
    );
    let before_1 = info(&layout, 1);
    let before_2 = info(&layout, 2);
    assert_eq!(before_1.window_size.1, 300);

    check_ops_on_layout(
        &mut layout,
        [
            label_op(1, LabelSide::Top, true),
            Op::Communicate(1),
            Op::Communicate(2),
            Op::CompleteAnimations,
        ],
    );
    let after_1 = info(&layout, 1);
    let after_2 = info(&layout, 2);

    assert_eq!(after_1.window_size.1, 300);
    assert_eq!(after_1.tile_size.1, before_1.tile_size.1 + TEXT_HEIGHT);
    assert_eq!(after_2.tile_size.1, before_2.tile_size.1 - TEXT_HEIGHT);
}

#[test]
fn label_edits_on_text_edge_send_no_new_size() {
    let mut layout = one_window(TestWindowParams::new(1));

    let mut label = test_label(0, LabelSide::Top, true);
    set_label(&mut layout, 1, label.clone());
    check_ops_on_layout(&mut layout, settle(1));
    let requested_before = requested(&layout, 1);
    let before = info(&layout, 1);

    label.color = niri_config::Color::from_rgba8_unpremul(0, 0, 255, 255);
    label.text = Some(String::from("other text"));
    set_label(&mut layout, 1, label);
    // A second, color-only label on the same edge doesn't change the thickness either.
    set_label(&mut layout, 1, test_label(1, LabelSide::Top, false));
    check_ops_on_layout(&mut layout, settle(1));

    assert_eq!(requested(&layout, 1), requested_before);
    assert_eq!(info(&layout, 1), before);
}

#[test]
fn color_only_to_text_changes_size() {
    let mut layout = one_window(TestWindowParams::new(1));

    check_ops_on_layout(&mut layout, [label_op(1, LabelSide::Top, false)]);
    check_ops_on_layout(&mut layout, settle(1));
    let before = info(&layout, 1);

    check_ops_on_layout(&mut layout, [label_op(1, LabelSide::Top, true)]);
    check_ops_on_layout(&mut layout, settle(1));
    let after = info(&layout, 1);

    let diff = (TEXT_HEIGHT - COLOR_ONLY_HEIGHT) as i32;
    assert_eq!(after.window_size.1, before.window_size.1 - diff);
    assert_eq!(after.tile_size, before.tile_size);
}

#[test]
fn fullscreen_hides_label_insets() {
    let mut layout = one_window(TestWindowParams::new(1));
    check_ops_on_layout(&mut layout, [label_op(1, LabelSide::Top, true)]);
    check_ops_on_layout(&mut layout, settle(1));
    let normal = info(&layout, 1);

    check_ops_on_layout(&mut layout, [Op::FullscreenWindow(1)]);
    check_ops_on_layout(&mut layout, settle(1));
    let fullscreen = info(&layout, 1);
    let view_size = tile(&layout, 1).view_size();
    assert_eq!(fullscreen.tile_size, (view_size.w, view_size.h));
    assert_eq!(
        fullscreen.window_size,
        (view_size.w as i32, view_size.h as i32)
    );
    assert_eq!(fullscreen.window_offset_in_tile, (0., 0.));

    check_ops_on_layout(&mut layout, [Op::FullscreenWindow(1)]);
    check_ops_on_layout(&mut layout, settle(1));
    assert_eq!(info(&layout, 1), normal);
}

#[test]
fn min_max_size_include_strip() {
    let mut params = TestWindowParams::new(1);
    params.min_max_size = (Size::from((100, 100)), Size::from((500, 600)));
    let mut layout = one_window(params);
    check_ops_on_layout(&mut layout, [label_op(1, LabelSide::Top, true)]);

    let tile = tile(&layout, 1);
    let min = tile.min_size_nonfullscreen();
    let max = tile.max_size_nonfullscreen();
    assert_eq!(
        min,
        Size::from((100. + BORDER * 2., 100. + BORDER * 2. + TEXT_HEIGHT))
    );
    assert_eq!(
        max,
        Size::from((500. + BORDER * 2., 600. + BORDER * 2. + TEXT_HEIGHT))
    );
}

#[test]
fn floating_window_content_stays_in_place() {
    let mut params = TestWindowParams::new(1);
    params.is_floating = true;
    let mut layout = one_window(params);
    let content_pos = |layout: &Layout<TestWindow>| {
        let info = info(layout, 1);
        let tile_pos = info.tile_pos_in_workspace_view.unwrap();
        let offset = info.window_offset_in_tile;
        (tile_pos.0 + offset.0, tile_pos.1 + offset.1)
    };
    let before = content_pos(&layout);
    let before_info = info(&layout, 1);

    check_ops_on_layout(&mut layout, [label_op(1, LabelSide::Top, true)]);
    check_ops_on_layout(&mut layout, settle(1));
    let after_info = info(&layout, 1);

    assert_eq!(content_pos(&layout), before);
    assert_eq!(after_info.window_size, before_info.window_size);
    assert_eq!(
        after_info.tile_size.1,
        before_info.tile_size.1 + TEXT_HEIGHT
    );

    check_ops_on_layout(&mut layout, [label_op(1, LabelSide::Left, false)]);
    check_ops_on_layout(&mut layout, settle(1));
    assert_eq!(content_pos(&layout), before);
}

#[test]
fn label_with_border_at_fractional_scale() {
    let mut layout = check_ops_with_options(
        options(),
        [
            Op::AddScaledOutput {
                id: 1,
                scale: 1.25,
                layout_config: None,
            },
            Op::AddWindow {
                params: TestWindowParams::new(1),
            },
            Op::AddWindow {
                params: TestWindowParams::new(2),
            },
            Op::ConsumeOrExpelWindowLeft { id: None },
            Op::Communicate(1),
            Op::Communicate(2),
        ],
    );
    check_ops_on_layout(
        &mut layout,
        [
            label_op(1, LabelSide::Top, true),
            Op::SetWindowLabel {
                id: 2,
                key: 1,
                side: LabelSide::Right,
                text: false,
            },
            Op::Communicate(1),
            Op::Communicate(2),
            Op::CompleteAnimations,
        ],
    );

    // check_ops_on_layout() verifies the tile size invariants; also check the window position.
    let offset = info(&layout, 1).window_offset_in_tile;
    let rounded = Point::<f64, Logical>::from(offset)
        .to_physical_precise_round(1.25)
        .to_logical(1.25);
    assert_eq!(offset, (rounded.x, rounded.y));
    assert!(offset.1 > offset.0);
}

fn column_label_op(id: usize, side: LabelSide, text: bool) -> Op {
    Op::SetColumnLabel {
        id,
        key: 0,
        side,
        text,
    }
}

fn settle_all() -> [Op; 3] {
    [
        Op::Communicate(1),
        Op::Communicate(2),
        Op::CompleteAnimations,
    ]
}

fn tile_pos(layout: &Layout<TestWindow>, id: usize) -> (f64, f64) {
    let (_, pos, _) = layout
        .active_workspace()
        .unwrap()
        .tiles_with_render_positions()
        .find(|(tile, _, _)| *tile.window().id() == id)
        .unwrap();
    (pos.x, pos.y)
}

fn two_windows(options: Options, same_column: bool) -> Layout<TestWindow> {
    let mut ops = vec![
        Op::AddOutput(1),
        Op::AddWindow {
            params: TestWindowParams::new(1),
        },
        Op::AddWindow {
            params: TestWindowParams::new(2),
        },
    ];
    if same_column {
        ops.push(Op::ConsumeOrExpelWindowLeft { id: None });
    }
    let mut layout = check_ops_with_options(options, ops);
    check_ops_on_layout(&mut layout, settle_all());
    layout
}

#[test]
fn column_top_label_shifts_tiles_down() {
    let mut layout = two_windows(options(), true);
    let before_1 = info(&layout, 1);
    let before_2 = info(&layout, 2);
    let before_pos_1 = tile_pos(&layout, 1);
    let before_pos_2 = tile_pos(&layout, 2);

    check_ops_on_layout(&mut layout, [column_label_op(2, LabelSide::Top, true)]);
    check_ops_on_layout(&mut layout, settle_all());
    let after_1 = info(&layout, 1);
    let after_2 = info(&layout, 2);

    assert_eq!(tile_pos(&layout, 1).0, before_pos_1.0);
    assert_eq!(tile_pos(&layout, 1).1, before_pos_1.1 + TEXT_HEIGHT);
    // The tiles share the lost height; window labels and offsets are untouched.
    let total =
        |a: &niri_ipc::WindowLayout, b: &niri_ipc::WindowLayout| a.tile_size.1 + b.tile_size.1;
    assert_eq!(
        total(&after_1, &after_2),
        total(&before_1, &before_2) - TEXT_HEIGHT
    );
    assert_eq!(
        after_1.window_offset_in_tile,
        before_1.window_offset_in_tile
    );
    assert_eq!(
        tile_pos(&layout, 2).1 + after_2.tile_size.1,
        before_pos_2.1 + before_2.tile_size.1
    );

    check_ops_on_layout(&mut layout, [Op::UnsetColumnLabel { id: 1, key: 0 }]);
    check_ops_on_layout(&mut layout, settle_all());
    assert_eq!(info(&layout, 1), before_1);
    assert_eq!(info(&layout, 2), before_2);
}

#[test]
fn column_bottom_label_keeps_tiles_in_place() {
    let mut layout = one_window(TestWindowParams::new(1));
    let before = info(&layout, 1);
    let before_pos = tile_pos(&layout, 1);

    check_ops_on_layout(&mut layout, [column_label_op(1, LabelSide::Bottom, false)]);
    check_ops_on_layout(&mut layout, settle(1));
    let after = info(&layout, 1);

    assert_eq!(tile_pos(&layout, 1), before_pos);
    assert_eq!(after.tile_size.1, before.tile_size.1 - COLOR_ONLY_HEIGHT);
}

#[test]
fn column_left_label_keeps_proportional_column_width() {
    let mut layout = two_windows(options(), false);
    check_ops_on_layout(
        &mut layout,
        [
            Op::FocusColumnLeft,
            Op::SetColumnWidth(SizeChange::SetProportion(50.)),
        ],
    );
    check_ops_on_layout(&mut layout, settle_all());
    let gap_before = tile_pos(&layout, 2).0 - tile_pos(&layout, 1).0;
    let before = info(&layout, 1);

    check_ops_on_layout(&mut layout, [column_label_op(1, LabelSide::Left, true)]);
    check_ops_on_layout(&mut layout, settle_all());
    let after = info(&layout, 1);

    assert_eq!(
        tile_pos(&layout, 2).0 - tile_pos(&layout, 1).0,
        gap_before - TEXT_HEIGHT
    );
    assert_eq!(after.tile_size.0, before.tile_size.0 - TEXT_HEIGHT);
    assert_eq!(after.tile_size.1, before.tile_size.1);
}

#[test]
fn column_right_label_widens_fixed_width_column() {
    let mut layout = two_windows(options(), false);
    check_ops_on_layout(
        &mut layout,
        [
            Op::FocusColumnLeft,
            Op::SetColumnWidth(SizeChange::SetFixed(500)),
        ],
    );
    check_ops_on_layout(&mut layout, settle_all());
    let gap_before = tile_pos(&layout, 2).0 - tile_pos(&layout, 1).0;
    let before = info(&layout, 1);

    check_ops_on_layout(&mut layout, [column_label_op(1, LabelSide::Right, false)]);
    check_ops_on_layout(&mut layout, settle_all());
    let after = info(&layout, 1);

    assert_eq!(after.tile_size, before.tile_size);
    assert_eq!(
        tile_pos(&layout, 2).0 - tile_pos(&layout, 1).0,
        gap_before + COLOR_ONLY_HEIGHT
    );
}

#[test]
fn column_label_sits_outside_tab_indicator() {
    let mut options = options();
    options.layout.tab_indicator.place_within_column = true;
    options.layout.tab_indicator.position = niri_config::TabIndicatorPosition::Left;
    let mut layout = two_windows(options, true);
    check_ops_on_layout(
        &mut layout,
        [
            Op::SetColumnDisplay(ColumnDisplay::Tabbed),
            Op::SetColumnWidth(SizeChange::SetProportion(50.)),
        ],
    );
    check_ops_on_layout(&mut layout, settle_all());
    let before = info(&layout, 2);
    let before_pos = tile_pos(&layout, 2);

    check_ops_on_layout(&mut layout, [column_label_op(2, LabelSide::Left, true)]);
    check_ops_on_layout(&mut layout, settle_all());
    let after = info(&layout, 2);

    // The tiles move right by the strip and shrink by it; the tab indicator moves with them.
    assert_eq!(tile_pos(&layout, 2).0, before_pos.0 + TEXT_HEIGHT);
    assert_eq!(after.tile_size.0, before.tile_size.0 - TEXT_HEIGHT);
}

#[test]
fn collapsed_column_hides_column_labels() {
    let mut layout = one_window(TestWindowParams::new(1));
    check_ops_on_layout(&mut layout, [column_label_op(1, LabelSide::Top, true)]);
    check_ops_on_layout(&mut layout, settle(1));
    let labelled = info(&layout, 1);

    check_ops_on_layout(&mut layout, [Op::ToggleColumnCollapsed]);
    check_ops_on_layout(&mut layout, settle(1));
    check_ops_on_layout(&mut layout, [Op::ToggleColumnCollapsed]);
    check_ops_on_layout(&mut layout, settle(1));
    assert_eq!(info(&layout, 1), labelled);
}

#[test]
fn fullscreen_hides_column_labels() {
    let mut layout = one_window(TestWindowParams::new(1));
    check_ops_on_layout(
        &mut layout,
        [
            column_label_op(1, LabelSide::Top, true),
            Op::SetColumnLabel {
                id: 1,
                key: 1,
                side: LabelSide::Left,
                text: false,
            },
        ],
    );
    check_ops_on_layout(&mut layout, settle(1));
    let normal = info(&layout, 1);

    check_ops_on_layout(&mut layout, [Op::FullscreenWindow(1)]);
    check_ops_on_layout(&mut layout, settle(1));
    let fullscreen = info(&layout, 1);
    let view_size = tile(&layout, 1).view_size();
    assert_eq!(fullscreen.tile_size, (view_size.w, view_size.h));
    assert_eq!(tile_pos(&layout, 1), (0., 0.));

    check_ops_on_layout(&mut layout, [Op::FullscreenWindow(1)]);
    check_ops_on_layout(&mut layout, settle(1));
    assert_eq!(info(&layout, 1), normal);
}

#[test]
fn floating_window_ignores_column_label() {
    let mut params = TestWindowParams::new(1);
    params.is_floating = true;
    let mut layout = one_window(params);
    assert!(!layout.update_column_labels(&1, |labels| {
        labels.insert(String::from("key0"), test_label(0, LabelSide::Top, true));
        true
    }));
}

#[test]
fn column_label_activates_active_window() {
    let mut layout = two_windows(options(), true);
    check_ops_on_layout(
        &mut layout,
        [
            column_label_op(1, LabelSide::Top, true),
            Op::SetColumnLabel {
                id: 1,
                key: 1,
                side: LabelSide::Left,
                text: false,
            },
            Op::FocusWindow(1),
        ],
    );
    check_ops_on_layout(&mut layout, settle_all());

    let scrolling = layout.active_workspace().unwrap().scrolling();
    let pos = |id| {
        let (x, y) = tile_pos(&layout, id);
        Point::<f64, Logical>::from((x, y))
    };
    let hit = |p| scrolling.window_under(p).map(|(win, hit)| (*win.id(), hit));
    let activate = HitType::Activate {
        is_tab_indicator: false,
    };

    // The top strip, above window 1.
    let top = pos(1) + Point::from((50., -TEXT_HEIGHT / 2.));
    assert_eq!(hit(top), Some((1, activate)));
    // The left strip, next to window 2, still activates the column's active window.
    let left = pos(2) + Point::from((-COLOR_ONLY_HEIGHT / 2., 50.));
    assert_eq!(hit(left), Some((1, activate)));
    // Outside the strips.
    assert_eq!(hit(top - Point::from((0., TEXT_HEIGHT))), None);
    assert_eq!(hit(left - Point::from((COLOR_ONLY_HEIGHT, 0.))), None);
}

fn column_keys(layout: &Layout<TestWindow>, id: usize) -> Vec<String> {
    layout
        .column_labels(&id)
        .iter()
        .map(|label| label.key.clone())
        .collect()
}

#[test]
fn lone_tile_carries_column_labels_to_new_column() {
    let mut layout = two_windows(options(), false);
    check_ops_on_layout(&mut layout, [column_label_op(2, LabelSide::Top, true)]);
    assert_eq!(column_keys(&layout, 2), ["key0"]);
    assert!(column_keys(&layout, 1).is_empty());

    check_ops_on_layout(&mut layout, [Op::MoveWindowToWorkspaceDown(true)]);
    check_ops_on_layout(&mut layout, settle_all());
    assert_eq!(column_keys(&layout, 2), ["key0"]);

    check_ops_on_layout(&mut layout, [Op::MoveWindowToWorkspaceUp(true)]);
    check_ops_on_layout(&mut layout, settle_all());
    assert_eq!(column_keys(&layout, 2), ["key0"]);
}

#[test]
fn joining_a_column_drops_carried_labels() {
    let mut layout = two_windows(options(), false);
    check_ops_on_layout(
        &mut layout,
        [
            column_label_op(2, LabelSide::Top, true),
            Op::SetColumnLabel {
                id: 1,
                key: 1,
                side: LabelSide::Left,
                text: false,
            },
            Op::ConsumeOrExpelWindowLeft { id: Some(2) },
        ],
    );
    check_ops_on_layout(&mut layout, settle_all());
    // Window 2 joined window 1's column, which keeps its own labels.
    assert_eq!(column_keys(&layout, 2), ["key1"]);

    // Expelling makes a new column without labels; the old column keeps its labels.
    check_ops_on_layout(&mut layout, [Op::ConsumeOrExpelWindowRight { id: Some(2) }]);
    check_ops_on_layout(&mut layout, settle_all());
    assert!(column_keys(&layout, 2).is_empty());
    assert_eq!(column_keys(&layout, 1), ["key1"]);
}

#[test]
fn floating_drops_column_labels() {
    let mut layout = two_windows(options(), false);
    check_ops_on_layout(
        &mut layout,
        [
            column_label_op(2, LabelSide::Top, true),
            Op::ToggleWindowFloating { id: Some(2) },
        ],
    );
    assert!(column_keys(&layout, 2).is_empty());

    check_ops_on_layout(&mut layout, [Op::ToggleWindowFloating { id: Some(2) }]);
    check_ops_on_layout(&mut layout, settle_all());
    assert!(column_keys(&layout, 2).is_empty());
}

fn tabbed_with_tab_strip(place_within_column: bool, labels: bool) -> Layout<TestWindow> {
    let mut options = options();
    options.layout.labels.replace_tab_indicator = true;
    options.layout.tab_indicator.place_within_column = place_within_column;
    options.layout.tab_indicator.position = niri_config::TabIndicatorPosition::Top;
    let mut layout = two_windows(options, true);
    check_ops_on_layout(&mut layout, [Op::SetColumnDisplay(ColumnDisplay::Tabbed)]);
    if labels {
        check_ops_on_layout(
            &mut layout,
            [
                label_op(1, LabelSide::Top, false),
                label_op(2, LabelSide::Top, true),
            ],
        );
    }
    check_ops_on_layout(&mut layout, settle_all());
    layout
}

#[test]
fn tab_strip_replaces_tab_indicator() {
    for place_within_column in [false, true] {
        let without = tabbed_with_tab_strip(place_within_column, false);
        let with = tabbed_with_tab_strip(place_within_column, true);

        // Without labels on its side, the tab indicator shows as usual.
        let (_, y_indicator) = tile_pos(&without, 1);
        let indicator_extra = if place_within_column {
            let config = niri_config::TabIndicator::default();
            config.width + config.gap
        } else {
            0.
        };

        // With them, the strip takes the tab indicator's place: as thick as text, since one tab
        // has text, and inside the column in both tab indicator modes.
        let (_, y) = tile_pos(&with, 1);
        assert_eq!(y, y_indicator - indicator_extra + TEXT_HEIGHT);
        assert_eq!(tile_pos(&with, 2).1, y);

        // The tiles leave those labels to the strip, so the windows keep their full size.
        for id in [1, 2] {
            assert_eq!(tile(&with, id).normal_insets().top, BORDER);
            assert_eq!(
                info(&with, id).window_size.1,
                info(&without, id).window_size.1 + indicator_extra as i32 - TEXT_HEIGHT as i32,
            );
        }
    }
}

#[test]
fn tab_strip_leaves_other_sides_to_the_tiles() {
    let mut layout = tabbed_with_tab_strip(true, false);
    let (_, y) = tile_pos(&layout, 1);
    check_ops_on_layout(&mut layout, [label_op(1, LabelSide::Bottom, true)]);
    check_ops_on_layout(&mut layout, settle_all());

    // No labels on the strip's side: no strip, the tab indicator stays.
    assert_eq!(tile_pos(&layout, 1).1, y);
    let insets = tile(&layout, 1).normal_insets();
    assert_eq!(insets.top, BORDER);
    assert_eq!(insets.bottom, BORDER + TEXT_HEIGHT);
}

#[test]
fn untabbing_gives_labels_back_to_the_tiles() {
    let mut layout = tabbed_with_tab_strip(false, true);
    check_ops_on_layout(&mut layout, [Op::SetColumnDisplay(ColumnDisplay::Normal)]);
    check_ops_on_layout(&mut layout, settle_all());

    assert_eq!(tile(&layout, 1).tab_label_side(), None);
    assert_eq!(
        tile(&layout, 1).normal_insets().top,
        BORDER + COLOR_ONLY_HEIGHT
    );
    assert_eq!(tile(&layout, 2).normal_insets().top, BORDER + TEXT_HEIGHT);
}

#[test]
fn leaving_a_tabbed_column_gives_labels_back() {
    let mut layout = tabbed_with_tab_strip(false, true);
    check_ops_on_layout(
        &mut layout,
        [
            Op::FocusWindow(2),
            Op::ConsumeOrExpelWindowRight { id: None },
        ],
    );
    check_ops_on_layout(&mut layout, settle_all());

    assert_eq!(tile(&layout, 2).tab_label_side(), None);
    assert_eq!(tile(&layout, 2).normal_insets().top, BORDER + TEXT_HEIGHT);
    // The window left behind still shows its label in the strip.
    assert_eq!(tile(&layout, 1).tab_label_side(), Some(LabelSide::Top));
}

#[test]
fn tab_strip_click_switches_tab() {
    let layout = tabbed_with_tab_strip(false, true);
    let scrolling = layout.active_workspace().unwrap().scrolling();
    let hit = |x: f64, y: f64| {
        scrolling
            .window_under(Point::from((x, y)))
            .map(|(win, hit)| (*win.id(), hit))
    };
    let tab = HitType::Activate {
        is_tab_indicator: true,
    };

    let (x, y) = tile_pos(&layout, 1);
    let w = info(&layout, 1).tile_size.0;
    let strip_y = y - TEXT_HEIGHT / 2.;
    assert_eq!(hit(x + 1., strip_y), Some((1, tab)));
    assert_eq!(hit(x + w / 2. - 1., strip_y), Some((1, tab)));
    assert_eq!(hit(x + w / 2. + 1., strip_y), Some((2, tab)));
    assert_eq!(hit(x + w - 1., strip_y), Some((2, tab)));
    assert_eq!(hit(x + 1., y - TEXT_HEIGHT - 1.), None);
}

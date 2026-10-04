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

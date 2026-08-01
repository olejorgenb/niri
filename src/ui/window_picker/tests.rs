use std::rc::Rc;
use std::time::Duration;

use smithay::output::{Mode, PhysicalProperties, Subpixel};
use smithay::utils::Size;

use super::*;

fn output() -> Output {
    let output = Output::new(
        String::from("output"),
        PhysicalProperties {
            size: Size::from((1280, 720)),
            subpixel: Subpixel::Unknown,
            make: String::new(),
            model: String::new(),
            serial_number: String::new(),
        },
    );
    output.change_current_state(
        Some(Mode {
            size: Size::from((1280, 720)),
            refresh: 60000,
        }),
        None,
        None,
        None,
    );
    output
}

/// Opens a picker over windows with the given titles and no labels.
fn open(titles: &[&str], mode: PickSelectMode) -> WindowPickerUi {
    let items = titles
        .iter()
        .map(|title| PickerInit {
            id: MappedId::next(),
            size: Size::new(100, 100),
            label: None,
            color: None,
            title: Some((*title).to_owned()),
        })
        .collect();

    let mut ui = WindowPickerUi::new(Rc::new(RefCell::new(Config::default())));
    ui.open(
        Clock::with_time(Duration::ZERO),
        output(),
        items,
        mode,
        None,
    );
    ui
}

fn picker(ui: &WindowPickerUi) -> &WindowPicker {
    let UiState::Open(picker) = &ui.state else {
        panic!("the picker must be open");
    };
    picker
}

fn type_query(ui: &mut WindowPickerUi, text: &str) {
    for c in text.chars() {
        ui.insert_char(c);
    }
}

/// Indices of the items that are laid out, in strip order.
fn visible(ui: &WindowPickerUi) -> Vec<usize> {
    picker(ui).thumbnails().map(|(idx, _, _)| idx).collect()
}

#[test]
fn matching_ignores_term_order() {
    let mut ui = open(
        &["this is a hello welcome world", "unrelated"],
        PickSelectMode::Single,
    );
    type_query(&mut ui, "world hello");
    assert_eq!(visible(&ui), [0]);
}

#[test]
fn matching_ignores_case() {
    let mut ui = open(&["Firefox — Mozilla", "Alacritty"], PickSelectMode::Single);
    type_query(&mut ui, "MOZilla");
    assert_eq!(visible(&ui), [0]);
}

#[test]
fn matching_requires_every_term() {
    let mut ui = open(&["hello world", "hello there"], PickSelectMode::Single);
    type_query(&mut ui, "hello world");
    assert_eq!(visible(&ui), [0]);
}

#[test]
fn label_takes_precedence_over_title() {
    let mut ui = open(&["title"], PickSelectMode::Single);
    let UiState::Open(p) = &mut ui.state else {
        unreachable!()
    };
    p.items[0].search_text = String::from("label");

    type_query(&mut ui, "label");
    assert_eq!(visible(&ui), [0]);

    ui.clear_query();
    type_query(&mut ui, "title");
    assert!(visible(&ui).is_empty());
}

#[test]
fn untitled_window_drops_out_on_any_query() {
    let mut ui = open(&["", "titled"], PickSelectMode::Single);
    assert_eq!(visible(&ui), [0, 1]);

    type_query(&mut ui, "t");
    assert_eq!(visible(&ui), [1]);
}

#[test]
fn movement_skips_filtered_out_items() {
    let mut ui = open(
        &["match a", "nope", "match b", "match c"],
        PickSelectMode::Single,
    );
    type_query(&mut ui, "match");
    assert_eq!(visible(&ui), [0, 2, 3]);

    assert_eq!(picker(&ui).cursor, 0);
    ui.move_right();
    assert_eq!(picker(&ui).cursor, 2);
    ui.move_right();
    assert_eq!(picker(&ui).cursor, 3);
    // Wraps around past the filtered-out item.
    ui.move_right();
    assert_eq!(picker(&ui).cursor, 0);
    ui.move_left();
    assert_eq!(picker(&ui).cursor, 3);

    ui.first();
    assert_eq!(picker(&ui).cursor, 0);
    ui.last();
    assert_eq!(picker(&ui).cursor, 3);
}

#[test]
fn movement_on_a_single_match_stays_put() {
    let mut ui = open(&["only", "other"], PickSelectMode::Single);
    type_query(&mut ui, "only");

    ui.move_right();
    assert_eq!(picker(&ui).cursor, 0);
    ui.move_left();
    assert_eq!(picker(&ui).cursor, 0);
}

#[test]
fn cursor_snaps_to_the_nearest_match() {
    let mut ui = open(&["match", "a", "b", "c", "match"], PickSelectMode::Single);
    ui.move_right();
    ui.move_right();
    ui.move_right();
    assert_eq!(picker(&ui).cursor, 3);

    // 4 is closer to 3 than 0 is.
    type_query(&mut ui, "match");
    assert_eq!(picker(&ui).cursor, 4);
}

#[test]
fn widening_the_query_restores_the_cursor() {
    let mut ui = open(&["abc", "xyz"], PickSelectMode::Single);
    ui.move_right();
    assert_eq!(picker(&ui).cursor, 1);

    // Nothing matches: the cursor stays where it was rather than jumping.
    type_query(&mut ui, "zzz");
    assert!(visible(&ui).is_empty());
    assert_eq!(picker(&ui).cursor, 1);

    ui.clear_query();
    assert_eq!(picker(&ui).cursor, 1);
}

#[test]
fn confirming_without_matches_picks_nothing() {
    let mut ui = open(&["abc"], PickSelectMode::Single);
    type_query(&mut ui, "zzz");
    assert_eq!(ui.close(true), Some(vec![]));
}

#[test]
fn confirming_picks_the_cursor_item() {
    let mut ui = open(&["abc", "xyz"], PickSelectMode::Single);
    let expected = picker(&ui).items[1].id;

    type_query(&mut ui, "xy");
    assert_eq!(ui.close(true), Some(vec![expected]));
}

#[test]
fn toggling_a_filtered_out_item_does_nothing() {
    let mut ui = open(&["abc"], PickSelectMode::Multi);
    type_query(&mut ui, "zzz");

    ui.toggle_current();
    assert_eq!(ui.close(true), Some(vec![]));
}

#[test]
fn selection_survives_the_query_that_hid_it() {
    let mut ui = open(&["abc", "xyz"], PickSelectMode::Multi);
    let expected = picker(&ui).items[0].id;

    ui.toggle_current();
    type_query(&mut ui, "xyz");
    assert_eq!(visible(&ui), [1]);
    assert_eq!(ui.close(true), Some(vec![expected]));
}

#[test]
fn removing_a_window_keeps_the_cursor_on_a_match() {
    let mut ui = open(&["match a", "nope", "match b"], PickSelectMode::Single);
    let removed = picker(&ui).items[2].id;

    type_query(&mut ui, "match");
    ui.move_right();
    assert_eq!(picker(&ui).cursor, 2);

    assert!(!ui.remove_window(removed));
    assert_eq!(picker(&ui).cursor, 0);
}

#[test]
fn deleting_a_word_eats_its_trailing_space() {
    let mut ui = open(&["window"], PickSelectMode::Single);
    type_query(&mut ui, "hello world ");

    ui.delete_word();
    assert_eq!(picker(&ui).query, "hello ");
    ui.delete_word();
    assert_eq!(picker(&ui).query, "");
    // Deleting from an empty query is a no-op rather than a panic.
    ui.delete_word();
    assert_eq!(picker(&ui).query, "");
}

#[test]
fn deleting_a_word_handles_multibyte_whitespace() {
    let mut ui = open(&["window"], PickSelectMode::Single);
    // A no-break space is two bytes, so a naive byte offset would split a char here.
    type_query(&mut ui, "héllo\u{a0}wörld");

    ui.delete_word();
    assert_eq!(picker(&ui).query, "héllo\u{a0}");
}

#[test]
fn deleting_a_char_handles_multibyte_chars() {
    let mut ui = open(&["window"], PickSelectMode::Single);
    type_query(&mut ui, "wörld");

    ui.delete_char();
    assert_eq!(picker(&ui).query, "wörl");
    ui.clear_query();
    ui.delete_char();
    assert_eq!(picker(&ui).query, "");
}

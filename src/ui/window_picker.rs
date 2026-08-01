//! In-compositor window picker driven over IPC (`Request::PickWindows`).
//!
//! This is the non-MRU sibling of [`crate::ui::mru`]: instead of cycling windows in
//! most-recently-used order behind a held modifier, it shows an explicit, caller-supplied list of
//! windows as a horizontal strip of live thumbnails and lets the user pick one (single mode) or
//! several (multi mode). The result is returned to the IPC caller as a list of window ids.
//!
//! The rendering approach mirrors `mru.rs` (live `LayoutElementRenderElement` thumbnails, clipped
//! to geometry, with title textures and selection borders), but the interaction model is different:
//! there is an independent *cursor* (the highlighted tile) and *selection* (the chosen set), and
//! the window list is fixed in caller order rather than sorted by focus timestamp.
//!
//! Typing filters the strip by window title (see [`WindowPicker::item_matches`]). Filtered-out
//! items stay in `items` and keep their index; they are simply skipped when laying out and
//! rendering, so ids, the selection and the caller order all survive an edit to the query.

use std::cell::RefCell;
use std::cmp::min;
use std::collections::HashMap;
use std::mem;
use std::time::Duration;

use anyhow::ensure;
use calloop::timer::{TimeoutAction, Timer};
use niri_config::{Color, Config, CornerRadius, GradientInterpolation};
use niri_ipc::PickSelectMode;
use pango::FontDescription;
use pangocairo::cairo::{self, ImageSurface};
use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::element::utils::{
    Relocate, RelocateRenderElement, RescaleRenderElement,
};
use smithay::backend::renderer::element::Kind;
use smithay::backend::renderer::gles::{GlesRenderer, GlesTexture};
use smithay::backend::renderer::Color32F;
use smithay::input::keyboard::{Keysym, ModifiersState};
use smithay::output::Output;
use smithay::utils::{Logical, Point, Rectangle, Scale, Size, Transform};

use crate::animation::{Animation, Clock};
use crate::layout::focus_ring::{FocusRing, FocusRingRenderElement};
use crate::layout::{LayoutElement as _, LayoutElementRenderElement};
use crate::niri::{Niri, State};
use crate::niri_render_elements;
use crate::render_helpers::border::BorderRenderElement;
use crate::render_helpers::clipped_surface::ClippedSurfaceRenderElement;
use crate::render_helpers::primary_gpu_texture::PrimaryGpuTextureRenderElement;
use crate::render_helpers::renderer::NiriRenderer;
use crate::render_helpers::solid_color::{SolidColorBuffer, SolidColorRenderElement};
use crate::render_helpers::texture::{TextureBuffer, TextureRenderElement};
use crate::render_helpers::RenderCtx;
use crate::utils::{
    output_size, round_logical_in_physical, to_physical_precise_round, with_toplevel_role,
};
use crate::window::mapped::MappedId;

#[cfg(test)]
mod tests;

/// Windows up to this size don't get scaled further down.
const PREVIEW_MIN_SIZE: f64 = 16.;

/// Largest preview height, in logical pixels.
const MAX_PREVIEW_HEIGHT: f64 = 480.;

/// Largest fraction of the output a preview may take up.
const MAX_PREVIEW_SCALE: f64 = 0.5;

/// Hard upper bound on a preview's size as a fraction of the output, after applying caller zoom.
const MAX_PREVIEW_OUTPUT_FRACTION: f64 = 0.9;

/// Border width on the cursor (highlighted) thumbnail.
const CURSOR_BORDER: f64 = 4.;

/// Padding between the preview and its highlight.
const PADDING: f64 = 16.;

/// Gap from the window preview to the window title.
const TITLE_GAP: f64 = 14.;

/// Gap between thumbnails.
const GAP: f64 = 24.;

/// How much of the next window will always peek from the side of the screen.
const STRUT: f64 = 192.;

/// Height of the caller-supplied color strip drawn along the bottom of a thumbnail.
const COLOR_STRIP_HEIGHT: f64 = 12.;

/// Backdrop color behind the previews.
const BACKDROP_COLOR: Color32F = Color32F::new(0., 0., 0., 0.85);

/// Color of the cursor (highlight) border.
const CURSOR_COLOR: Color = Color::new_unpremul(1., 1., 1., 1.);

/// Translucent fill drawn behind selected (chosen) thumbnails in multi mode.
const SELECTED_FILL_COLOR: Color = Color::new_unpremul(0.3, 0.6, 1., 0.5);

/// Font used to render the window titles / labels.
const FONT: &str = "sans 14px";

/// Font used to render the search query.
const QUERY_FONT: &str = "sans 20px";

/// Gap from the top of the output to the search query line.
const QUERY_MARGIN: f64 = 32.;

/// Suffix appended to the query line when nothing matches it.
const NO_MATCHES_SUFFIX: &str = "  (no matches)";

/// Caret drawn at the insertion point. Steady rather than blinking: blinking would mean driving
/// redraws off a timer for a field that's only on screen while the picker is.
const CARET: char = '▏';

type PickerTexture = TextureBuffer<GlesTexture>;

niri_render_elements! {
    PickerThumbnailRenderElement<R> => {
        LayoutElement = LayoutElementRenderElement<R>,
        ClippedSurface = ClippedSurfaceRenderElement<R>,
        Border = BorderRenderElement,
    }
}

niri_render_elements! {
    WindowPickerUiRenderElement<R> => {
        SolidColor = SolidColorRenderElement,
        TextureElement = PrimaryGpuTextureRenderElement,
        FocusRing = FocusRingRenderElement,
        Thumbnail = RelocateRenderElement<RescaleRenderElement<PickerThumbnailRenderElement<R>>>,
    }
}

/// Caller-provided description of a window to show in the picker.
pub struct PickerInit {
    pub id: MappedId,
    pub size: Size<i32, Logical>,
    pub label: Option<String>,
    pub color: Option<[u8; 4]>,
    /// Window title as of open time. Only used for search matching; the displayed title is read
    /// live from the toplevel role.
    pub title: Option<String>,
}

pub struct WindowPickerUi {
    state: UiState,
    config: std::rc::Rc<RefCell<Config>>,
}

enum UiState {
    Closed,
    Open(Box<WindowPicker>),
}

/// State of an opened window picker.
struct WindowPicker {
    /// Windows to display, in caller order.
    items: Vec<PickerItem>,

    /// Index of the highlighted item (keyboard focus). Always valid while open.
    cursor: usize,

    /// Toggled (chosen) ids, in selection order. Only used in multi mode.
    selected: Vec<MappedId>,

    /// Live search query, as typed. Empty means no filtering.
    query: String,

    /// Lowercased whitespace-separated terms of `query`. Kept in sync by `query_changed()`.
    query_terms: Vec<String>,

    /// Cached texture for the query line.
    query_texture: RefCell<TitleTexture>,

    /// Single- or multi-select.
    mode: PickSelectMode,

    /// Caller-requested thumbnail scale (fraction of the window's real size). `None` uses the
    /// default heuristic size.
    scale_override: Option<f64>,

    /// Output the picker is shown on.
    output: Output,

    /// View position relative to the leftmost thumbnail.
    view_pos: ViewPos,

    /// If true, don't auto-pan the cursor into view. Set on pointer motion.
    freeze_view: bool,

    /// Animation clock.
    clock: Clock,

    /// Current config.
    config: std::rc::Rc<RefCell<Config>>,

    /// Backdrop buffers for each output.
    backdrop_buffers: RefCell<HashMap<Output, SolidColorBuffer>>,
}

struct PickerItem {
    id: MappedId,

    /// Caller-supplied label; falls back to the window title when `None`.
    label: Option<String>,

    /// Caller-supplied color strip, as RGBA bytes.
    color: Option<[u8; 4]>,

    /// Cached size of the window (captured at open time).
    size: Size<i32, Logical>,

    /// Lowercased text the search query matches against: the label, or the title at open time.
    search_text: String,

    title_texture: RefCell<TitleTexture>,
    color_strip: RefCell<SolidColorBuffer>,
    /// Translucent fill drawn when this item is selected (multi mode).
    fill: RefCell<FocusRing>,
    /// Border drawn when this item is the cursor.
    border: RefCell<FocusRing>,
}

#[derive(Debug)]
enum ViewPos {
    Static(f64),
    Animation(Animation),
}

/// Cached title/label texture.
#[derive(Debug, Default)]
struct TitleTexture {
    title: String,
    scale: f64,
    texture: Option<Option<PickerTexture>>,
}

impl WindowPickerUi {
    pub fn new(config: std::rc::Rc<RefCell<Config>>) -> Self {
        Self {
            state: UiState::Closed,
            config,
        }
    }

    pub fn is_open(&self) -> bool {
        matches!(self.state, UiState::Open(_))
    }

    pub fn open(
        &mut self,
        clock: Clock,
        output: Output,
        items: Vec<PickerInit>,
        mode: PickSelectMode,
        scale: Option<f64>,
    ) {
        let items = items.into_iter().map(PickerItem::new).collect::<Vec<_>>();

        // A non-positive scale is meaningless; treat it (and a missing one) as the default.
        let scale_override = scale.filter(|s| *s > 0.);

        let mut picker = WindowPicker {
            items,
            cursor: 0,
            selected: Vec::new(),
            query: String::new(),
            query_terms: Vec::new(),
            query_texture: Default::default(),
            mode,
            scale_override,
            output,
            view_pos: ViewPos::Static(0.),
            freeze_view: false,
            clock,
            config: self.config.clone(),
            backdrop_buffers: Default::default(),
        };
        picker.view_pos = ViewPos::Static(picker.compute_view_pos());

        self.state = UiState::Open(Box::new(picker));
    }

    /// Closes the picker, returning the result to send to the IPC caller.
    ///
    /// `None` means cancelled (the caller sees an error); `Some(ids)` is the confirmed selection
    /// (possibly empty in multi mode).
    pub fn close(&mut self, confirm: bool) -> Option<Vec<MappedId>> {
        let UiState::Open(picker) = mem::replace(&mut self.state, UiState::Closed) else {
            return None;
        };

        if !confirm {
            return None;
        }

        let ids = match picker.mode {
            // A cursor sitting on a filtered-out item means nothing is pickable right now.
            PickSelectMode::Single if !picker.item_matches(picker.cursor) => Vec::new(),
            PickSelectMode::Single => picker
                .items
                .get(picker.cursor)
                .map(|it| vec![it.id])
                .unwrap_or_default(),
            PickSelectMode::Multi => picker.selected,
        };
        Some(ids)
    }

    pub fn move_left(&mut self) {
        let UiState::Open(picker) = &mut self.state else {
            return;
        };
        picker.freeze_view = false;
        if let Some(idx) = picker.next_match(false) {
            picker.cursor = idx;
        }
    }

    pub fn move_right(&mut self) {
        let UiState::Open(picker) = &mut self.state else {
            return;
        };
        picker.freeze_view = false;
        if let Some(idx) = picker.next_match(true) {
            picker.cursor = idx;
        }
    }

    pub fn first(&mut self) {
        let UiState::Open(picker) = &mut self.state else {
            return;
        };
        picker.freeze_view = false;
        if let Some(idx) = (0..picker.items.len()).find(|idx| picker.item_matches(*idx)) {
            picker.cursor = idx;
        }
    }

    pub fn last(&mut self) {
        let UiState::Open(picker) = &mut self.state else {
            return;
        };
        picker.freeze_view = false;
        if let Some(idx) = (0..picker.items.len())
            .rev()
            .find(|idx| picker.item_matches(*idx))
        {
            picker.cursor = idx;
        }
    }

    /// Appends a typed character to the search query.
    pub fn insert_char(&mut self, c: char) {
        self.update_query(|query| query.push(c));
    }

    /// Removes the last character from the search query.
    pub fn delete_char(&mut self) {
        self.update_query(|query| {
            query.pop();
        });
    }

    /// Removes the last word from the search query.
    pub fn delete_word(&mut self) {
        self.update_query(|query| {
            // Trailing whitespace belongs to the word being deleted, otherwise this would only eat
            // the space.
            let trimmed = query.trim_end();
            let start = trimmed
                .char_indices()
                .rev()
                .find(|(_, c)| c.is_whitespace())
                .map_or(0, |(idx, c)| idx + c.len_utf8());
            query.truncate(start);
        });
    }

    /// Clears the search query.
    pub fn clear_query(&mut self) {
        self.update_query(String::clear);
    }

    fn update_query(&mut self, f: impl FnOnce(&mut String)) {
        let UiState::Open(picker) = &mut self.state else {
            return;
        };
        f(&mut picker.query);
        picker.query_changed();
    }

    /// Toggles the cursor item in/out of the selection (multi mode).
    pub fn toggle_current(&mut self) {
        let UiState::Open(picker) = &mut self.state else {
            return;
        };
        if picker.mode != PickSelectMode::Multi {
            return;
        }
        // Nothing to toggle when the query filtered every item out.
        if !picker.item_matches(picker.cursor) {
            return;
        }
        let id = picker.items[picker.cursor].id;
        if let Some(pos) = picker.selected.iter().position(|x| *x == id) {
            picker.selected.remove(pos);
        } else {
            picker.selected.push(id);
        }
    }

    /// Moves the cursor to the item under the pointer, if any. Returns its index.
    ///
    /// Freezes auto-panning so the strip doesn't jump around under the pointer.
    pub fn pointer_motion(&mut self, pos: Point<f64, Logical>) -> Option<usize> {
        let UiState::Open(picker) = &mut self.state else {
            return None;
        };
        picker.freeze_view = true;
        let idx = picker.item_under(pos);
        if let Some(idx) = idx {
            picker.cursor = idx;
        }
        idx
    }

    /// Drops a window from the picker. Returns `true` if the picker is now empty.
    pub fn remove_window(&mut self, id: MappedId) -> bool {
        let UiState::Open(picker) = &mut self.state else {
            return false;
        };
        picker.remove_window(id)
    }

    pub fn mode(&self) -> Option<PickSelectMode> {
        match &self.state {
            UiState::Open(picker) => Some(picker.mode),
            UiState::Closed => None,
        }
    }

    pub fn output(&self) -> Option<&Output> {
        match &self.state {
            UiState::Open(picker) => Some(&picker.output),
            UiState::Closed => None,
        }
    }

    pub fn advance_animations(&mut self) {
        let UiState::Open(picker) = &mut self.state else {
            return;
        };
        picker.advance_animations();
    }

    pub fn are_animations_ongoing(&self) -> bool {
        match &self.state {
            UiState::Open(picker) => picker.view_pos.are_animations_ongoing(),
            UiState::Closed => false,
        }
    }

    pub fn render_output<R: NiriRenderer>(
        &self,
        niri: &Niri,
        output: &Output,
        mut ctx: RenderCtx<R>,
        push: &mut dyn FnMut(WindowPickerUiRenderElement<R>),
    ) {
        let UiState::Open(picker) = &self.state else {
            return;
        };

        let _span = tracy_client::span!("WindowPickerUi::render_output");

        // Backdrop above the desktop view to contrast the thumbnails. Drawn on every output.
        let mut buffers = picker.backdrop_buffers.borrow_mut();
        let buffer = buffers.entry(output.clone()).or_default();
        buffer.resize(output_size(output));
        buffer.set_color(BACKDROP_COLOR);

        if *output == picker.output {
            picker.render(niri, ctx.r(), push);
        }

        push(WindowPickerUiRenderElement::SolidColor(
            SolidColorRenderElement::from_buffer(buffer, Point::new(0., 0.), 1., Kind::Unspecified),
        ));
    }
}

// -- Keyboard handling ------------------------------------------------------------------------
//
// The picker's binds live here rather than in `input`, both to keep them next to the state they
// drive and to keep this fork's footprint in `input/mod.rs` down to the intercept branch that
// calls in here. Everything below this point would be the seam if the text field ever grows a
// second consumer and moves to its own module.

/// Handles a key press while the IPC-driven window picker is open.
///
/// Keybindings are fixed for v1 (arrows / `Tab` / `Shift+Tab` / `Home` / `End` / `Enter` / `Esc`,
/// plus `Ctrl+Space` to toggle in multi mode); honoring config binds is a later option. Every
/// other printable key types into the search query, which is why there are no plain letter binds
/// here and why `Space` no longer confirms.
///
/// `raw` drives the binds (it's the Latin-layout keysym, so navigation works on non-Latin
/// layouts), while `modified` drives text entry (it's the keysym the layout and modifiers actually
/// produce).
pub fn handle_key(state: &mut State, raw: Option<Keysym>, modified: Keysym, mods: ModifiersState) {
    match dispatch_key(state, raw, modified, mods) {
        KeyOutcome::Repeatable => start_key_repeat(state, raw, modified, mods),
        // A key that ended the pick, or did nothing, also ends any repeat in flight.
        KeyOutcome::Final | KeyOutcome::Ignored => stop_key_repeat(&mut state.niri),
    }
}

/// What a keypress did, which decides whether holding the key repeats it.
enum KeyOutcome {
    /// Nothing happened, so there's nothing to repeat.
    Ignored,
    /// The picker is still open and holding the key should keep applying the effect.
    Repeatable,
    /// The key ended the pick, or must otherwise fire once per press.
    Final,
}

fn dispatch_key(
    state: &mut State,
    raw: Option<Keysym>,
    modified: Keysym,
    mods: ModifiersState,
) -> KeyOutcome {
    // AltGr and friends are part of typing, so only Ctrl/Alt/Super suppress text entry.
    let is_command = mods.ctrl || mods.alt || mods.logo;

    let outcome = if is_command {
        match raw {
            // Ctrl+Space does what plain Space used to, now that Space types. Neither confirming
            // nor toggling is meaningful to repeat.
            Some(Keysym::space) if mods.ctrl => {
                if state.niri.window_picker_ui.mode() == Some(PickSelectMode::Multi) {
                    state.niri.window_picker_ui.toggle_current();
                } else {
                    state.niri.close_window_picker(true);
                    return KeyOutcome::Final;
                }
                KeyOutcome::Final
            }
            Some(Keysym::u) if mods.ctrl => {
                state.niri.window_picker_ui.clear_query();
                // Repeating a clear is a no-op, but it costs nothing to allow it.
                KeyOutcome::Repeatable
            }
            Some(Keysym::w) | Some(Keysym::BackSpace) if mods.ctrl => {
                state.niri.window_picker_ui.delete_word();
                KeyOutcome::Repeatable
            }
            _ => return KeyOutcome::Ignored,
        }
    } else {
        match raw {
            Some(Keysym::Escape) => {
                state.niri.cancel_window_picker();
                return KeyOutcome::Final;
            }
            Some(Keysym::Return) | Some(Keysym::KP_Enter) => {
                state.niri.close_window_picker(true);
                return KeyOutcome::Final;
            }
            Some(Keysym::Left) => {
                state.niri.window_picker_ui.move_left();
                KeyOutcome::Repeatable
            }
            Some(Keysym::Right) => {
                state.niri.window_picker_ui.move_right();
                KeyOutcome::Repeatable
            }
            // Shift has to be read off `mods` here: `raw` is the level-0 keysym, so Shift+Tab
            // arrives as a shifted `Tab` and never as `ISO_Left_Tab`.
            Some(Keysym::Tab) => {
                if mods.shift {
                    state.niri.window_picker_ui.move_left();
                } else {
                    state.niri.window_picker_ui.move_right();
                }
                KeyOutcome::Repeatable
            }
            Some(Keysym::Home) => {
                state.niri.window_picker_ui.first();
                KeyOutcome::Repeatable
            }
            Some(Keysym::End) => {
                state.niri.window_picker_ui.last();
                KeyOutcome::Repeatable
            }
            Some(Keysym::BackSpace) => {
                state.niri.window_picker_ui.delete_char();
                KeyOutcome::Repeatable
            }
            _ => {
                // Anything else that produces a printable character types into the query.
                let Some(c) = modified.key_char().filter(|c| !c.is_control()) else {
                    return KeyOutcome::Ignored;
                };
                state.niri.window_picker_ui.insert_char(c);
                KeyOutcome::Repeatable
            }
        }
    };

    state.niri.queue_redraw_window_picker_output();
    outcome
}

/// Arms the picker's own key repeat for a keypress.
///
/// The picker intercepts keys before they can become binds, so `bind_repeat_timer` never sees them
/// and this duplicates its timing. A separate timer costs a few lines but leaves `input`'s repeat
/// path untouched, which is the cheaper trade for a fork to carry.
fn start_key_repeat(
    state: &mut State,
    raw: Option<Keysym>,
    modified: Keysym,
    mods: ModifiersState,
) {
    stop_key_repeat(&mut state.niri);

    let config = state.niri.config.borrow();
    let config = &config.input.keyboard;

    let repeat_rate = config.repeat_rate;
    if repeat_rate == 0 {
        return;
    }
    let repeat_duration = Duration::from_secs_f64(1. / f64::from(repeat_rate));

    let repeat_timer = Timer::from_duration(Duration::from_millis(u64::from(config.repeat_delay)));

    let token = state
        .niri
        .event_loop
        .insert_source(repeat_timer, move |_, _, state| {
            // Closing the picker stops the timer, so this guard is belt and braces. Drop the
            // source rather than re-arming it, and clear the token so nothing tries to remove an
            // already-removed source later.
            if !state.niri.window_picker_ui.is_open() {
                state.niri.window_picker_repeat_timer = None;
                return TimeoutAction::Drop;
            }

            dispatch_key(state, raw, modified, mods);
            TimeoutAction::ToDuration(repeat_duration)
        })
        .unwrap();

    state.niri.window_picker_repeat_timer = Some(token);
}

/// Stops the picker's key repeat, if one is in flight.
///
/// Must be called when the picker closes as well as on key release: a window vanishing can cancel
/// the pick while a key is still held, and that release then takes the normal path rather than the
/// picker's.
pub fn stop_key_repeat(niri: &mut Niri) {
    if let Some(token) = niri.window_picker_repeat_timer.take() {
        niri.event_loop.remove(token);
    }
}

impl ViewPos {
    fn current(&self) -> f64 {
        match self {
            ViewPos::Static(pos) => *pos,
            ViewPos::Animation(anim) => anim.value(),
        }
    }

    fn target(&self) -> f64 {
        match self {
            ViewPos::Static(pos) => *pos,
            ViewPos::Animation(anim) => anim.to(),
        }
    }

    fn are_animations_ongoing(&self) -> bool {
        matches!(self, ViewPos::Animation(_))
    }

    fn advance_animations(&mut self) {
        if let ViewPos::Animation(anim) = self {
            if anim.is_done() {
                *self = ViewPos::Static(anim.to());
            }
        }
    }

    fn animate_from_with_config(
        &mut self,
        from: f64,
        config: niri_config::Animation,
        clock: Clock,
    ) {
        let anim = Animation::new(clock, self.current() + from, self.target(), 0., config);
        *self = ViewPos::Animation(anim);
    }

    fn offset(&mut self, delta: f64) {
        match self {
            ViewPos::Static(pos) => *pos += delta,
            ViewPos::Animation(anim) => anim.offset(delta),
        }
    }
}

impl PickerItem {
    fn new(init: PickerInit) -> Self {
        let fill = FocusRing::new(niri_config::FocusRing {
            off: false,
            width: 0.,
            active_color: SELECTED_FILL_COLOR,
            active_gradient: None,
            ..Default::default()
        });
        let border = FocusRing::new(niri_config::FocusRing {
            off: false,
            active_color: CURSOR_COLOR,
            active_gradient: None,
            ..Default::default()
        });

        // The label takes precedence over the title for display, so search the same text the user
        // is actually looking at.
        let search_text = init
            .label
            .as_deref()
            .or(init.title.as_deref())
            .unwrap_or_default()
            .to_lowercase();

        Self {
            id: init.id,
            label: init.label,
            color: init.color,
            size: init.size,
            search_text,
            title_texture: Default::default(),
            color_strip: RefCell::new(SolidColorBuffer::default()),
            fill: RefCell::new(fill),
            border: RefCell::new(border),
        }
    }

    /// Computes the preview size for this window.
    ///
    /// `scale_override` is the caller-requested thumbnail size as a fraction of the window's real
    /// size (`1.0` = real size). When `None`, a default heuristic size is used instead. The result
    /// is always kept within the output.
    fn preview_size(
        &self,
        output_size: Size<f64, Logical>,
        output_scale: f64,
        scale_override: Option<f64>,
    ) -> Size<f64, Logical> {
        let size = self.size.to_f64();
        let min_scale = f64::min(1., PREVIEW_MIN_SIZE / f64::max(size.w, size.h));

        let thumb_scale = match scale_override {
            // Explicit scale: thumbnail size relative to the window's real size, bounded only so
            // it stays within a safe fraction of the output.
            Some(s) => {
                let max_w = output_size.w * MAX_PREVIEW_OUTPUT_FRACTION;
                let max_h = output_size.h * MAX_PREVIEW_OUTPUT_FRACTION;
                let fit = f64::min(max_w / size.w, max_h / size.h);
                s.min(fit).max(min_scale)
            }
            // Default heuristic sizing: at most MAX_PREVIEW_SCALE of the real size, and within an
            // absolute height cap / half the output.
            None => {
                let max_height = f64::min(MAX_PREVIEW_HEIGHT, output_size.h * MAX_PREVIEW_SCALE);
                let max_width = max_height * (output_size.w / output_size.h);
                let fit = f64::min(max_width / size.w, max_height / size.h);
                f64::min(MAX_PREVIEW_SCALE, fit).max(min_scale)
            }
        };

        let size = size.upscale(thumb_scale);

        // Round to physical pixels.
        size.to_physical_precise_round(output_scale)
            .to_logical(output_scale)
    }

    fn label_texture(
        &self,
        renderer: &mut GlesRenderer,
        mapped: &crate::window::Mapped,
        scale: f64,
    ) -> Option<PickerTexture> {
        let text = match &self.label {
            Some(label) => Some(label.clone()),
            None => with_toplevel_role(mapped.toplevel(), |role| role.title.clone()),
        };
        let text = text?;
        if text.is_empty() {
            return None;
        }
        self.title_texture
            .borrow_mut()
            .get(renderer, &text, scale, FONT)
    }
}

impl WindowPicker {
    fn advance_animations(&mut self) {
        self.view_pos.advance_animations();

        if !self.freeze_view {
            let new_view_pos = self.compute_view_pos();
            let delta = new_view_pos - self.view_pos.target();
            let pixel = 1. / self.output.current_scale().fractional_scale();
            if delta.abs() > pixel {
                let config = self.config.borrow().animations.window_movement.0;
                self.view_pos
                    .animate_from_with_config(-delta, config, self.clock.clone());
            }
            self.view_pos.offset(delta);
        }
    }

    /// Whether the item at `idx` passes the current search query.
    ///
    /// Term order doesn't matter: every term must appear somewhere in the item's text, so
    /// `"world hello"` matches `"this is a hello welcome world"`. An out-of-range index never
    /// matches.
    fn item_matches(&self, idx: usize) -> bool {
        let Some(item) = self.items.get(idx) else {
            return false;
        };
        self.query_terms
            .iter()
            .all(|term| item.search_text.contains(term))
    }

    fn has_matches(&self) -> bool {
        (0..self.items.len()).any(|idx| self.item_matches(idx))
    }

    /// Index of the next matching item in the given direction, wrapping around.
    ///
    /// Returns the cursor itself when it's the only match, and `None` when nothing matches.
    fn next_match(&self, forward: bool) -> Option<usize> {
        let len = self.items.len();
        (1..=len).find_map(|dist| {
            let idx = if forward {
                (self.cursor + dist) % len
            } else {
                (self.cursor + len - dist) % len
            };
            self.item_matches(idx).then_some(idx)
        })
    }

    /// Updates the derived match state after `query` changed.
    fn query_changed(&mut self) {
        self.query_terms = self
            .query
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();

        // Filtering moves the thumbnails around, so pan the cursor back into view even if the
        // pointer had frozen the view earlier.
        self.freeze_view = false;
        self.fix_up_cursor();
    }

    /// Moves the cursor back onto a matching item.
    ///
    /// Prefers the match nearest the current cursor, so narrowing the query doesn't throw the
    /// selection across the strip. Leaves the cursor where it is when nothing matches: it becomes
    /// valid again as soon as the query is widened.
    fn fix_up_cursor(&mut self) {
        if self.item_matches(self.cursor) {
            return;
        }

        let nearest = (0..self.items.len())
            .filter(|idx| self.item_matches(*idx))
            .min_by_key(|idx| idx.abs_diff(self.cursor));
        if let Some(idx) = nearest {
            self.cursor = idx;
        }
    }

    fn gap(&self, scale: f64) -> f64 {
        let round = |logical: f64| round_logical_in_physical(scale, logical);
        let padding = round(PADDING) + round(CURSOR_BORDER);
        padding + round(GAP) + padding
    }

    /// Thumbnail geometries in absolute strip coordinates (before applying the view position).
    ///
    /// Items filtered out by the search query are skipped, so the strip closes up around them. The
    /// yielded index is the item's index in `items`, not its position in the strip.
    fn thumbnails(&self) -> impl Iterator<Item = (usize, &PickerItem, Rectangle<f64, Logical>)> {
        let output_size = output_size(&self.output);
        let scale = self.output.current_scale().fractional_scale();
        let round = move |logical: f64| round_logical_in_physical(scale, logical);
        let gap = self.gap(scale);

        let scale_override = self.scale_override;
        let mut x = 0.;
        self.items
            .iter()
            .enumerate()
            .filter(|(idx, _)| self.item_matches(*idx))
            .map(move |(idx, item)| {
                let size = item.preview_size(output_size, scale, scale_override);
                let y = round((output_size.h - size.h) / 2.);

                let loc = Point::new(x, y);
                x += size.w + gap;

                (idx, item, Rectangle::new(loc, size))
            })
    }

    fn thumbnails_in_view(
        &self,
    ) -> impl Iterator<Item = (usize, &PickerItem, Rectangle<f64, Logical>)> {
        let output_size = output_size(&self.output);
        let scale = self.output.current_scale().fractional_scale();
        let round = move |logical: f64| round_logical_in_physical(scale, logical);
        let view_pos = round(self.view_pos.current());

        self.thumbnails().filter_map(move |(idx, item, mut geo)| {
            geo.loc.x -= view_pos;
            if geo.loc.x + geo.size.w < 0. || output_size.w < geo.loc.x {
                return None;
            }
            Some((idx, item, geo))
        })
    }

    fn compute_view_pos(&self) -> f64 {
        let output_size = output_size(&self.output);

        let working_x = STRUT + GAP;
        let working_width = (output_size.w - working_x * 2.).max(0.);

        let mut cursor_geo = Rectangle::default();
        let mut strip_width = 0.;
        for (idx, _, geo) in self.thumbnails() {
            if idx == self.cursor {
                cursor_geo = geo;
            }
            strip_width = geo.loc.x + geo.size.w;
        }

        // If the whole strip fits on screen, center it.
        if strip_width <= working_width {
            return -(output_size.w - strip_width) / 2.;
        }

        compute_view_offset(
            self.view_pos.target() + working_x,
            working_width,
            cursor_geo.loc.x,
            cursor_geo.size.w,
        ) + cursor_geo.loc.x
            - working_x
    }

    fn render<R: NiriRenderer>(
        &self,
        niri: &Niri,
        mut ctx: RenderCtx<R>,
        push: &mut dyn FnMut(WindowPickerUiRenderElement<R>),
    ) {
        let scale = self.output.current_scale().fractional_scale();

        // Pushed first, so it stays on top of any thumbnail large enough to reach it.
        self.render_query(ctx.r(), scale, push);

        for (idx, item, geo) in self.thumbnails_in_view() {
            let id = item.id;
            let Some((_, mapped)) = niri.layout.windows().find(|(_, m)| m.id() == id) else {
                error!("window in the picker must be present in the layout");
                continue;
            };

            let is_cursor = idx == self.cursor;
            let is_selected = self.selected.contains(&id);
            item.render(ctx.r(), mapped, geo, scale, is_cursor, is_selected, push);
        }
    }

    /// Draws the search query along the top of the output. Nothing is drawn for an empty query.
    fn render_query<R: NiriRenderer>(
        &self,
        mut ctx: RenderCtx<R>,
        scale: f64,
        push: &mut dyn FnMut(WindowPickerUiRenderElement<R>),
    ) {
        if self.query.is_empty() {
            return;
        }

        // The caret goes between the query and the suffix, so it marks the insertion point rather
        // than trailing the whole line. Being part of the same text run is what keeps that free:
        // no measuring the query's width separately to position a bar after it.
        let mut text = self.query.clone();
        text.push(CARET);
        if !self.has_matches() {
            text.push_str(NO_MATCHES_SUFFIX);
        }

        let texture =
            self.query_texture
                .borrow_mut()
                .get(ctx.as_gles().renderer, &text, scale, QUERY_FONT);
        let Some(texture) = texture else {
            return;
        };

        let output_size = output_size(&self.output);
        let mut size = texture.logical_size();
        size.w = f64::min(size.w, output_size.w);
        let src = Rectangle::from_size(size);

        let loc = Point::new((output_size.w - size.w) / 2., QUERY_MARGIN);
        let loc = loc.to_physical_precise_round(scale).to_logical(scale);

        let texture = TextureRenderElement::from_texture_buffer(
            texture,
            loc,
            1.,
            Some(src),
            None,
            Kind::Unspecified,
        );
        push(WindowPickerUiRenderElement::TextureElement(
            PrimaryGpuTextureRenderElement(texture),
        ));
    }

    fn item_under(&self, pos: Point<f64, Logical>) -> Option<usize> {
        let scale = self.output.current_scale().fractional_scale();
        let round = move |logical: f64| round_logical_in_physical(scale, logical);
        let padding = round(PADDING) + round(CURSOR_BORDER);
        let padding = Point::new(padding, padding);

        for (idx, _item, mut geo) in self.thumbnails_in_view() {
            geo.loc -= padding;
            geo.size += padding.to_size().upscale(2.);
            if geo.contains(pos) {
                return Some(idx);
            }
        }
        None
    }

    fn remove_window(&mut self, id: MappedId) -> bool {
        let Some(idx) = self.items.iter().position(|it| it.id == id) else {
            return false;
        };

        self.items.remove(idx);
        self.selected.retain(|x| *x != id);

        if self.items.is_empty() {
            return true;
        }

        // Keep the cursor pointing at a valid item.
        if idx < self.cursor || (idx == self.cursor && self.cursor == self.items.len()) {
            self.cursor -= 1;
        }
        // Removing the item the cursor landed on can leave it on a filtered-out one.
        self.fix_up_cursor();
        false
    }
}

impl PickerItem {
    #[allow(clippy::too_many_arguments)]
    fn render<R: NiriRenderer>(
        &self,
        mut ctx: RenderCtx<R>,
        mapped: &crate::window::Mapped,
        preview_geo: Rectangle<f64, Logical>,
        scale: f64,
        is_cursor: bool,
        is_selected: bool,
        push: &mut dyn FnMut(WindowPickerUiRenderElement<R>),
    ) {
        let _span = tracy_client::span!("PickerItem::render");

        let round = move |logical: f64| round_logical_in_physical(scale, logical);
        let padding = round(PADDING);
        let title_gap = round(TITLE_GAP);

        let s = Scale::from(scale);

        // Clip thumbnails to their geometry.
        let radius = if mapped.sizing_mode().is_normal() {
            mapped.geometry_corner_radius()
        } else {
            CornerRadius::default()
        };

        let has_border_shader = BorderRenderElement::has_shader(ctx.renderer);
        let clip_shader = ClippedSurfaceRenderElement::shader(ctx.renderer).cloned();
        let geo = Rectangle::from_size(self.size.to_f64());
        let clip = move |elem| match elem {
            LayoutElementRenderElement::Wayland(elem) => {
                if let Some(shader) = clip_shader.clone() {
                    if ClippedSurfaceRenderElement::will_clip(&elem, s, geo, radius) {
                        let elem =
                            ClippedSurfaceRenderElement::new(elem, s, geo, shader.clone(), radius);
                        return PickerThumbnailRenderElement::ClippedSurface(elem);
                    }
                }

                let elem = LayoutElementRenderElement::Wayland(elem);
                PickerThumbnailRenderElement::LayoutElement(elem)
            }
            LayoutElementRenderElement::SolidColor(elem) => {
                if radius != CornerRadius::default() && has_border_shader {
                    return BorderRenderElement::new(
                        geo.size,
                        Rectangle::from_size(geo.size),
                        GradientInterpolation::default(),
                        Color::from_color32f(elem.color()),
                        Color::from_color32f(elem.color()),
                        0.,
                        Rectangle::from_size(geo.size),
                        0.,
                        radius,
                        scale as f32,
                        1.,
                    )
                    .into();
                }

                LayoutElementRenderElement::SolidColor(elem).into()
            }
            elem @ LayoutElementRenderElement::BackgroundEffect(_) => {
                error!("background effect clipping is unimplemented");
                elem.into()
            }
        };

        let downscale = move |elem| {
            let thumb_scale = Scale {
                x: preview_geo.size.w / geo.size.w,
                y: preview_geo.size.h / geo.size.h,
            };
            let elem = RescaleRenderElement::from_element(elem, Point::new(0, 0), thumb_scale);
            let elem = RelocateRenderElement::from_element(
                elem,
                preview_geo.loc.to_physical_precise_round(scale),
                Relocate::Relative,
            );
            WindowPickerUiRenderElement::Thumbnail(elem)
        };

        // Cursor border (drawn around the highlighted item).
        if is_cursor {
            let pad = Point::new(padding, padding);
            let size = preview_geo.size + pad.to_size().upscale(2.);
            let loc = preview_geo.loc - pad;

            let mut border = self.border.borrow_mut();
            let mut config = *border.config();
            config.width = round(CURSOR_BORDER);
            border.update_config(config);
            border.set_thicken_corners(false);
            border.update_render_elements(
                size,
                true,
                true,
                false,
                Rectangle::default(),
                CornerRadius::default().expanded_by(config.width as f32),
                scale,
                1.,
            );
            border.render(ctx.renderer, loc, &mut |elem| {
                push(WindowPickerUiRenderElement::FocusRing(elem))
            });
        }

        // Note on stacking: in niri, the first-pushed element is the topmost. So the order below
        // goes from top to bottom: cursor border, color strip, selected tint, then the live
        // preview underneath.

        // Caller color strip along the bottom of the preview.
        if let Some([r, g, b, a]) = self.color {
            let strip_h = round(f64::min(COLOR_STRIP_HEIGHT, preview_geo.size.h));
            let mut strip = self.color_strip.borrow_mut();
            strip.resize(Size::from((preview_geo.size.w, strip_h)));
            strip.set_color(Color32F::new(
                r as f32 / 255.,
                g as f32 / 255.,
                b as f32 / 255.,
                a as f32 / 255.,
            ));
            let loc = preview_geo.loc + Point::new(0., preview_geo.size.h - strip_h);
            push(WindowPickerUiRenderElement::SolidColor(
                SolidColorRenderElement::from_buffer(&strip, loc, 1., Kind::Unspecified),
            ));
        }

        // Selected (chosen) fill overlay in multi mode.
        if is_selected {
            let mut fill = self.fill.borrow_mut();
            fill.update_render_elements(
                preview_geo.size,
                true,
                false,
                false,
                Rectangle::default(),
                CornerRadius::default(),
                scale,
                1.,
            );
            fill.render(ctx.renderer, preview_geo.loc, &mut |elem| {
                push(WindowPickerUiRenderElement::FocusRing(elem))
            });
        }

        // Live preview, downscaled into preview_geo. Pushed last so it sits under the overlays.
        mapped.render_normal(ctx.r(), Point::new(0., 0.), s, 1., &mut |elem| {
            let elem = clip(elem);
            let elem = downscale(elem);
            push(elem)
        });

        // Label / title texture below the preview.
        let should_block_out = ctx.target.should_block_out(mapped.rules().block_out_from);
        if !should_block_out {
            let texture = self.label_texture(ctx.as_gles().renderer, mapped, scale);
            if let Some(texture) = texture {
                let mut size = texture.logical_size();
                size.w = f64::min(size.w, preview_geo.size.w);
                let src = Rectangle::from_size(size);

                let loc = preview_geo.loc
                    + Point::new(
                        (preview_geo.size.w - size.w) / 2.,
                        preview_geo.size.h + title_gap,
                    );
                let loc = loc.to_physical_precise_round(scale).to_logical(scale);
                let texture = TextureRenderElement::from_texture_buffer(
                    texture,
                    loc,
                    1.,
                    Some(src),
                    None,
                    Kind::Unspecified,
                );
                push(WindowPickerUiRenderElement::TextureElement(
                    PrimaryGpuTextureRenderElement(texture),
                ));
            }
        }
    }
}

fn compute_view_offset(cur_x: f64, working_width: f64, new_col_x: f64, new_col_width: f64) -> f64 {
    let new_x = new_col_x;
    let new_right_x = new_col_x + new_col_width;

    // If the column is already fully visible, leave the view as is.
    if cur_x <= new_x && new_right_x <= cur_x + working_width {
        return -(new_col_x - cur_x);
    }

    // Otherwise, prefer the alignment that results in less motion from the current position.
    let dist_to_left = (cur_x - new_x).abs();
    let dist_to_right = ((cur_x + working_width) - new_right_x).abs();
    if dist_to_left <= dist_to_right {
        0.
    } else {
        -(working_width - new_col_width)
    }
}

impl TitleTexture {
    /// `font` is constant for any given cache instance, so it isn't part of the cache key.
    fn get(
        &mut self,
        renderer: &mut GlesRenderer,
        title: &str,
        scale: f64,
        font: &str,
    ) -> Option<PickerTexture> {
        if self.title != title || self.scale != scale {
            self.texture = None;
            self.title = title.to_owned();
            self.scale = scale;
        }

        self.texture
            .get_or_insert_with(|| generate_title_texture(renderer, title, scale, font).ok())
            .clone()
    }
}

fn generate_title_texture(
    renderer: &mut GlesRenderer,
    title: &str,
    scale: f64,
    font: &str,
) -> anyhow::Result<PickerTexture> {
    let _span = tracy_client::span!("window_picker::generate_title_texture");

    let mut font = FontDescription::from_string(font);
    font.set_absolute_size(to_physical_precise_round(scale, font.size()));

    let surface = ImageSurface::create(cairo::Format::ARgb32, 0, 0)?;
    let cr = cairo::Context::new(&surface)?;
    let layout = pangocairo::functions::create_layout(&cr);
    layout.context().set_round_glyph_positions(false);
    layout.set_single_paragraph_mode(true);
    layout.set_font_description(Some(&font));
    layout.set_text(title);

    let (width, height) = layout.pixel_size();
    ensure!(width > 0 && height > 0);

    // Guard against overly long titles.
    let width = min(width, 16383);
    let height = min(height, 16383);

    let surface = ImageSurface::create(cairo::Format::ARgb32, width, height)?;
    let cr = cairo::Context::new(&surface)?;
    cr.set_source_rgb(1., 1., 1.);
    pangocairo::functions::show_layout(&cr, &layout);

    drop(cr);
    let data = surface.take_data().unwrap();
    let buffer = TextureBuffer::from_memory(
        renderer,
        &data,
        Fourcc::Argb8888,
        (width, height),
        false,
        scale,
        Transform::Normal,
        Vec::new(),
    )?;

    Ok(buffer)
}

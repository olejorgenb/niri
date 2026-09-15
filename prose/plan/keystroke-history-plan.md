# Plan: per-window keystroke timestamp history

Status: **proposed** (not yet implemented).

## Goal

For every mapped Wayland window, maintain an ordered list of **monotonic
timestamps, one per key *press* that niri forwards to that window's client**.
Expose the history over the IPC socket via a **new dedicated RPC request** (no
event-stream integration, no CLI subcommand).

This is the recording side of a low-overhead key-activity tracker: it lets an
external tool ask "when, and how much, was the user typing in window X?" The
very first question that motivated it — *how low overhead can this get* — is
answered below in `## Overhead`.

## Context for a fresh session

- **Repo**: niri (scrollable-tiling Wayland compositor, Rust, built on
  [Smithay](https://github.com/Smithay/smithay)). Architecture, build/test and
  per-file responsibilities are in `AGENT.md` at the repo root. MSRV **1.85**.
- **Line numbers below are anchors and will drift.** Every `file:line` should be
  read as "find this symbol near here" — grep by the **named symbol/id** rather
  than trusting the number.
- **Build/test**: `cargo build`; `cargo test --all --exclude niri-visual-tests`.

## How keyboard input reaches a client (the hook's context)

The entire keyboard path is in `src/input/mod.rs`, entering at **`on_keyboard`**
(a `KeyboardHandler` callback). The important part is the filter closure passed
to `KeyboardHandle::input()` (`src/input/mod.rs:394`). Smithay updates the XKB
state there, then the closure decides what happens to each key via
`FilterResult`:

- `FilterResult::Forward` → the key is **delivered to the focused client**.
- `FilterResult::Intercept(Some(bind))` → niri runs a binding; key suppressed.
- `FilterResult::Intercept(None)` → swallowed (releases of bound keys, UI keys).

Classification happens in **`should_intercept_key`** (`src/input/mod.rs:4468`):
a `HashSet<Keycode>` (`suppressed_keys`) tracks which releases to swallow, and
an *un-matched press* is the terminal `(None, true)` arm → `Forward`.

The precise "the key was forwarded to a client" marker — and the natural hook —
is the block right after classification, inside the closure
(`src/input/mod.rs:564`):

```rust
if matches!(res, FilterResult::Forward) {
    // ... existing logic ...
    this.niri.mru_apply_keyboard_commit(); // flush debounced focus timestamp
}
```

`mru_apply_keyboard_commit()` is what makes this the *right* place to record
keystrokes: it is already a per-forwarded-key hot path that knows "a key was
delivered to a client". Recording there adds a hashmap-free, allocation-cheap
push (see `## Overhead`).

## Design decisions (and why)

1. **Dedicated RPC request, not a field on `niri_ipc::Window`.**
   Adding the list to the `Window` struct would break the *diff-based* event
   stream: `ipc_refresh_windows` (`src/ipc/server.rs:703`) compares and
   re-sends window state **every render frame**. A growing `Vec` per window
   would be re-sent in full on any change and compared in full every refresh —
   exactly the overhead we designed out. The event stream polls; this feature
   is meant to be *read on demand*. A standalone request is zero-cost when
   unread and trivially fast when requested, and keeps "no CLI" clean.

2. **Storage lives on the window (`src/window/mapped.rs`).**
   Add the history to `Mapped`, next to the existing
   `focus_timestamp: Option<Duration>` (`mapped.rs:195`). This gives automatic
   cleanup on window close and avoids a separate id-keyed map that would need
   pruning. The IPC reader only needs immutable access (`&self`).

3. **Record only `pressed` keys** (skip releases/key-repeat) *delivered to the
   focused window's client*.

4. **Attribution by resolving the actual keyboard-focus surface.**
   Use `keyboard_focus.is_layout()` plus `find_window_and_output` to map the
   focus surface to a window. Cheap at keystroke rates; precision beats the
   cheaper `layout.focus()` shortcut there.

## Data model

Compositor side (`Mapped`):

```rust
/// Monotonic timestamps of every key press forwarded to this window, in order.
keystroke_timestamps: Vec<Duration>,
```

- `Duration` (copies of `get_monotonic_time()`) — cheapest to store and exactly
  mirrors the existing `focus_timestamp`.
- ~8 bytes/entry. Grows unboundedly *by design* (per the request: "appending the
  timestamp of every keystroke"); a soft guard is offered as a following
  decision if that becomes a concern.

Public IPC types (`niri-ipc/src/lib.rs`), mirroring the existing
`Timestamp`/`focus_timestamp` serialization (`lib.rs:1436`; `From<Duration> for
Timestamp` at `lib.rs:1804`):

```rust
/// Keystroke history for one window.
#[derive(Serialize, Deserialize, Debug, Clone)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct WindowKeystrokeHistory {
    /// Id of the window this history belongs to.
    pub window_id: u64,
    /// Monotonic-clock timestamps of every key press forwarded to the client, in order.
    pub timestamps: Vec<Timestamp>,
}
```

New enum variants:

- `Request::WindowKeystrokeHistory { id: u64 }` (add near `Request::FocusedWindow`)
- `Response::WindowKeystrokeHistory(WindowKeystrokeHistory)` (in `Response`)

## Implementation steps (in order)

### Step 1 — IPC types (`niri-ipc/src/lib.rs`)
Add the `WindowKeystrokeHistory` struct and the two enum variants above. Reuse
`Timestamp`. No new module, no event-stream change.

### Step 2 — Storage on the window (`src/window/mapped.rs`)
- Add `keystroke_timestamps: Vec<Duration>` to `Mapped`, initialized empty in
  `Mapped::new`.
- Add accessors mirroring the `focus_timestamp` ones (`mapped.rs:560`):
  - `pub fn push_keystroke_timestamp(&mut self, t: Duration)`
  - `pub fn keystroke_timestamps(&self) -> &[Duration]`

### Step 3 — Hot path: record the keystroke (`src/input/mod.rs`)
Insert the recording inside the `matches!(res, FilterResult::Forward)` block
(`src/input/mod.rs:564`) of the `on_keyboard` filter closure:

```rust
if matches!(res, FilterResult::Forward) {
    if pressed && this.niri.keyboard_focus.is_layout() {
        if let Some(surface) = this.niri.keyboard_focus.surface() {
            if let Some((mapped, _)) = this.niri.layout.find_window_and_output(surface) {
                mapped.push_keystroke_timestamp(get_monotonic_time());
            }
        }
    }
    this.niri.mru_apply_keyboard_commit();
}
```

Notes:
- `find_window_and_output` (`src/layout/mod.rs:1377`) is O(windows), irrelevant
  at human keystroke rates; preferred here because it is precise over the
  `layout.focus()` shortcut.
- `get_monotonic_time()` is already used for `focus_timestamp`, so
  `Duration`/`Timestamp` conversions stay consistent.
- Edge cases the guard intentionally excludes (worth a code comment): the
  a11y/exit-dialog early-return `Forward`s happen *before* this block, so they
  are not counted; layer-shell/overview/UI focus never reaches here because
  `is_layout()` is false.
- Record inside the closure, not after `handle_bind`: only `Forward` is actually
  delivered to the client, and we want exactly "forwarded to a window's client".

### Step 4 — Server handler (`src/ipc/server.rs`)
Add an arm in the `handle_request` match using the established
`insert_idle` + channel pattern (see `Request::FocusedOutput` at
`src/ipc/server.rs:446` and `Request::PickColor`): the data lives in live
compositor state and must be read on the main loop.

```rust
Request::WindowKeystrokeHistory { id } => {
    let (tx, rx) = async_channel::bounded(1);
    ctx.event_loop.insert_idle(move |state| {
        let mut history = None;
        state.niri.layout.with_windows(|mapped, _, _, _| {
            if mapped.id().get() == id {
                let timestamps = mapped.keystroke_timestamps().iter()
                    .copied().map(Timestamp::from).collect();
                history = Some(WindowKeystrokeHistory { window_id: id, timestamps });
            }
        });
        let _ = tx.send_blocking(history);
    });
    let history = rx.recv().await
        .map_err(|_| String::from("error getting window keystroke history"))?
        .ok_or_else(|| format!("window with id {id} does not exist"))?;
    Response::WindowKeystrokeHistory(history)
}
```

`with_windows` (`src/layout/mod.rs:1680`) is the standard iteration hook already
used by `ipc_refresh_windows`.

### Step 5 — Tests
- **Recording:** add a unit test alongside the existing `should_intercept_key`
  tests (`src/input/mod.rs:5250`+) asserting a `Forward` press is recorded and an
  intercepted bind is not. Extract the small record logic into a testable helper
  if that helps.
- **End-to-end IPC:** no existing IPC-request tests or keyboard-injection helper
  exist in `src/tests/`; the headless harness has no keyboard-event entry point
  today. Flag as optional / a small harness extension.

### Step 6 — Docs
- Doc comments + schema (the `json-schema` feature derives `JsonSchema`
  automatically).
- `docs/` IPC wiki: new request + example reply.

## Overhead

| Variant | Per-keystroke cost |
|---|---|
| This plan (timestamps only) | one `is_layout()` check + surface→window scan (tiny) + `Vec::push` per *delivered press* |
| + key identity (keysym/keycode) | + store a small `(Duration, u32)` instead of `Duration` |
| + bucketed time series | replace `Vec` with a fixed-size ring of `(second, count)` buckets |

- **Recording (hot path):** negligible next to the already-per-keystroke
  `mru_apply_keyboard_commit`. Raw keystroke rate is ~10–100/s; this is far from a
  bottleneck.
- **Reading (IPC):** allocates and clones `Vec<Timestamp>` on the main loop only
  when a request arrives — fully off the hot path.
- **Memory:** ~8 B/press, freed automatically on window close; unbounded by design.

## Following decisions (for you to make)

1. **Unbounded growth.** The plan appends every forward forever. To bound it,
   cap entries per window (ring buffer / last N) — a `VecDeque` with a max length
   is a drop-in — or bucket into `(second, count)` series.
2. **Key identity.** Later, change the element from `Duration` to a
   `(Duration, u32)` struct; the rest of the pipeline is unchanged.
3. **Real keys = sensitive.** If identity is added, treat replies as a keylogger
   artifact: keep the existing authenticated Unix-socket model, and consider not
   logging compositor-suppressed keys.
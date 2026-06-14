---
last-aligned: 79a3c8381038a31f2775ac7cb591a9a1f3fd52cf
---

# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What is niri

Niri is a scrollable-tiling Wayland compositor written in Rust. Windows are arranged in columns on an infinite horizontal strip. It is built on top of the [Smithay](https://github.com/Smithay/smithay.git) library. MSRV is **1.85**.

## Build Commands

```sh
cargo build                   # debug build
cargo build --release         # release build
cargo clippy --all --all-targets
cargo fmt --all               # requires nightly rustfmt
cargo fmt --all -- --check    # CI format check (nightly)
```

Feature flags (default: `dbus systemd xdp-gnome-screencast`):
- `dbus` — D-Bus / freedesktop interfaces / accessibility
- `systemd` — systemd integration (depends on `dbus`)
- `xdp-gnome-screencast` — PipeWire screencasting
- `profile-with-tracy` — Tracy profiler instrumentation
- `dinit` — Dinit init system integration

## Testing

```sh
# Run all tests
cargo test --all --exclude niri-visual-tests -- --nocapture

# Run a single test by name
cargo test --all --exclude niri-visual-tests -- test_name_here --nocapture

# Slow/randomized tests (run in CI at release profile)
RUN_SLOW_TESTS=1 PROPTEST_CASES=200000 cargo test --all --exclude niri-visual-tests --release

# Build (but don't run) the visual tests
cargo build --package niri-visual-tests
```

Tests use `proptest` for property-based testing and `insta` for snapshot testing. Snapshot files are in `src/tests/snapshots/`.

## Workspace Structure

The root `Cargo.toml` is both the workspace manifest and the `niri` crate:

| Crate | Path | Purpose |
|---|---|---|
| `niri` | `.` | The compositor binary |
| `niri-config` | `niri-config/` | Config file parsing |
| `niri-ipc` | `niri-ipc/` | IPC protocol types and socket |
| `niri-visual-tests` | `niri-visual-tests/` | GTK visual rendering tests |

## Architecture

### Core compositor (`src/`)

- **`niri.rs`** — Central `State` struct holding all compositor state; owns the event loop and dispatches Wayland/input events.
- **`main.rs` / `cli.rs`** — Binary entry point and CLI argument parsing.
- **`backend/`** — Three backends: `tty.rs` (real hardware, DRM/KMS), `winit.rs` (nested window, for development), `headless.rs` (for tests).
- **`layout/`** — The tiling layout engine. Key files:
  - `scrolling.rs` — Scrollable column logic (the defining feature)
  - `workspace.rs` — Per-workspace layout management
  - `monitor.rs` — Per-monitor layout state
  - `floating.rs` — Floating window layout
  - `tile.rs` — Individual window tile (wraps a window + decorations)
  - `tests.rs` / `tests/` — Layout unit/integration tests
- **`handlers/`** — Smithay Wayland protocol handler implementations (xdg-shell, layer-shell, compositor, etc.).
- **`window/`** — Window abstractions (mapped/unmapped surfaces) layered on top of Smithay.
- **`layer/`** — Layer-shell surface management (panels, backgrounds, overlays).
- **`input/`** — Input event processing (keyboard, pointer, touch, gestures).
- **`ipc/`** — IPC server (used by `niri msg` CLI commands).
- **`render_helpers/`** — GPU rendering utilities built on Smithay's renderer.
- **`animation/`** — Animation engine with physics-based spring/rubber-band curves.
- **`ui/`** — Built-in UIs (screenshot overlay, workspace overview).
- **`screencasting/`** — PipeWire screencasting integration.
- **`dbus/`** — D-Bus service implementations.
- **`protocols/`** — Custom Wayland protocol implementations.
- **`utils/`** — Shared utility helpers used across the compositor.
- **`tests/`** — Integration tests using a headless compositor + test Wayland client (`client.rs`, `server.rs`, `fixture.rs`).

### Supporting crates

- **`niri-config/`** — KDL-based config file parser. Each config section (layout, input, binds, outputs, window rules, etc.) has its own file.
- **`niri-ipc/`** — Shared IPC types (serialized over a Unix socket). `socket.rs` handles the framing protocol; `state.rs` defines compositor state snapshots.

## Implementing a New Action

Touch these files in order, following the pattern of a nearby existing action:

1. `niri-ipc/src/lib.rs` — Add variant to `Action` enum (this is the public API/IPC surface).
2. `niri-config/src/binds.rs` — Add variant to config `Action` enum + a `From<niri_ipc::Action>` arm.
3. `src/input/mod.rs` — Add dispatch arm in the big `match` that calls into the layout.
4. `src/layout/mod.rs` — Add method on `Layout`, delegating to the active workspace.
5. `src/layout/workspace.rs` — Add method on `Workspace`, guard on `floating_is_active`, delegate to `scrolling`.
6. `src/layout/scrolling.rs` — Core implementation on `ScrollingSpace`. Model after `expand_column_to_available_width` for column-resize actions.
7. `src/layout/tests.rs` — Add variant to `Op` enum and a dispatch arm; used by proptest fuzzing.

### Key patterns

- The layout engine is largely functional: operations return new state or events rather than mutating in place.
- The `workspace.rs` and `scrolling.rs` interaction is the heart of the scrollable-tiling model.
- Smithay's `Desktop` and `Space` abstractions are used for surface management, but niri implements its own layout on top.
- Animation state is decoupled from layout state and driven by `frame_clock.rs`.

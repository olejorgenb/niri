# Request: window-rule property to honor xdg-activation for matched windows

Status: **request / proposal** (general-purpose; upstreamable). Motivated against
niri `4ac964d6` (piri branch). Intended to be filed/championed upstream
(niri-wm/niri); carried as a piri fork patch in the meantime — see
`## piri fork note`.

## Status update 2026-09-16

Still unbuilt in piri (`rg allow.self.activation src niri-config` is empty at
`110c556d`). The anchors below were re-checked: `token_created` is at
`src/handlers/mod.rs:778`, the global-flag short-circuit at `:799`,
`request_activation` at `:818`.

Two developments on the Zed side, neither of which removes the need for this
rule:

- Upstream Zed `7c3160b7bf` (2026-06-29) makes gpui redeem an
  `XDG_ACTIVATION_TOKEN` from the environment on a **fresh instance's first
  window**. That covers launcher/spawn cold-launches. It does nothing for the
  case this request is about: a **running** instance asked to open a file from
  a terminal, which still self-mints with a stale serial and is rejected here.
- Zed's Wayland `activate()` is now `request_activation(intent)`; the `Focus`
  intent still calls `set_surface` on the token, which this design depends on
  (design fact 2 below). The `Urgency` intent omits the serial and is handled by
  niri's existing urgency-only path, unaffected by this rule.

Observed trigger the same day: `zed DIR FILE` from kitty, with zed's
`cli_default_open_behavior: "existing_window"`, added `DIR` to an existing zed
window on another niri workspace and self-activated it. niri rejected the
activation, so nothing switched and the file appeared to open nowhere. This rule
would have made niri switch to that window and focus it.

## Summary

Add a **window-rule property** that lets matched windows have their
`xdg-activation` requests honored **even when the activation serial is
stale/invalid** — i.e. a per-window, rule-matched version of the existing global
`debug.honor-xdg-activation-with-invalid-serial`.

```kdl
window-rule {
    match app-id="dev.zed.Zed"
    allow-self-activation true
}
```

Because it's a window rule, it composes with niri's existing matchers (app-id
**and** title, regex, `exclude`, `at-startup`, …) for free, and lives next to the
rest of the per-window policy. Focus-stealing prevention stays fully strict for
every window that doesn't match such a rule.

> Naming is the one open bikeshed — `allow-self-activation` reads well;
> `honor-xdg-activation-with-invalid-serial` mirrors the existing debug flag
> exactly. See `## Naming`. Everything else below is a concrete, verified design.

## Problem / motivation

Wayland's focus-stealing prevention (rightly) requires an activation token to
carry a serial from a surface that currently/recently held input focus. niri
enforces this in `token_created` (`src/handlers/mod.rs:778`): a token with no
serial is urgency-only, and a token with a serial is honored only if that serial
is no older than the seat's last keyboard/pointer enter.

Correct in general, but it breaks a legitimate, common pattern: **"open something
in my already-running instance and bring that instance to the front."**

- **Editor/IDE CLIs** — `zed FILE:LINE`, `code -r`, etc. The CLI hands the path to
  the existing GUI instance over its own IPC socket and asks it to focus. The GUI
  instance is unfocused and has only a stale serial, so its self-activation is
  rejected and the file opens *behind* the current window. This is the motivating
  case (the Zed-side counterpart is
  `prose/plan/2026-06-25-honor-supplied-activation-token.md` in the Zed fork).
- **Tray-icon / notification clients** — Discord, Telegram, et al. mint fresh
  (serial-less or stale) tokens on tray/notification click and expect to be
  raised. This is exactly the case the existing global flag was added for, per the
  comment at `src/handlers/mod.rs:792`.

The protocol-correct fix (the *focused* client mints the token and hands it over)
is often unavailable: terminals don't mint `XDG_ACTIVATION_TOKEN` for interactive
commands, and many apps ignore the good token a notification daemon already gave
them. So today the user must choose between "focus never works for app X" and a
global override that disables prevention for everything.

## Why the existing knobs don't fit

niri has both endpoints of the spectrum and is missing the useful middle:

1. **Strict (default).** Correct, no per-app relief.
2. **`debug.honor-xdg-activation-with-invalid-serial` (global).** Works, but
   disables serial validation for **every** client, and lives under `debug`,
   signalling "escape hatch, not policy."

The missing piece is **per-window policy**, and niri already has the right vehicle
for per-window policy: window rules. Expressing it as a rule (rather than a flat
top-level app-id list) means it inherits the full matcher and naturally extends
to title-based matching, excludes, etc.

## Proposed design

This is feasible as a small, additive change because of three facts I verified:

1. **`token_created` is the single grant gate.** smithay only inserts a token
   into `known_tokens` if `token_created` returns true, and the `Activate`
   request fires `request_activation` **only** for tokens in `known_tokens`
   (smithay `xdg_activation/dispatch.rs`: grant at `Commit`, lookup at the
   `Activate` arm). So the allow/deny decision belongs in `token_created`.
2. **The token carries its target surface.** `XdgActivationTokenData.surface`
   (`Option<WlSurface>`) is populated from the client's `set_surface`. Self-
   activating apps set it to their own window — Zed does
   (`gpui_linux/.../wayland/window.rs:1284`).
3. **A matched window already has its rules resolved.** `Mapped` stores
   `rules: ResolvedWindowRules` (`src/window/mapped.rs:64`), computed against the
   window's real app-id/title at map time. So we don't re-run matching at
   activation time — we read the resolved flag off the window.

### The check (in `token_created`)

After the urgency-only early return and the global-flag short-circuit
(`src/handlers/mod.rs:~799`), before falling through to the serial-vs-last-enter
checks:

```rust
// Honor self-activation for windows whose resolved rules opt in.
if let Some(surface) = &data.surface {
    if let Some((mapped, _)) = self.niri.layout.find_window_and_output(surface) {
        if mapped.rules().allow_self_activation == Some(true) {
            return true;
        }
    }
}
```

`find_window_and_output` already exists (`src/layout/mod.rs:1377`) and is the same
lookup `request_activation` uses on redemption. `request_activation` itself is
**unchanged**: once `token_created` returns true, the existing path finds the
window via the redeemed surface and activates it within the 10s
`XDG_ACTIVATION_TOKEN_TIMEOUT`.

### Config + resolution plumbing

Mirror an existing `Option<bool>` window-rule property (`open_focused`,
`baba_is_float`, `tiled_state`):

- `niri-config/src/window_rule.rs` (`WindowRule`, `:12`):
  ```rust
  #[knuffel(child, unwrap(argument))]
  pub allow_self_activation: Option<bool>,
  ```
- `src/window/mod.rs` (`ResolvedWindowRules`, `:34`): add
  `pub allow_self_activation: Option<bool>,` and a merge arm in the resolve loop
  (alongside `:287`–`:303`):
  ```rust
  if let Some(x) = rule.allow_self_activation {
      resolved.allow_self_activation = Some(x);
  }
  ```

### Semantics & edge cases

- **Matched window + any serial → honored** (treated as a valid token). Timeout
  and single-use semantics unchanged.
- **Valid serial → always honored** regardless of the rule (unchanged path).
- **Token without `set_surface` → falls through** to the strict serial check. The
  rule only governs activations that name a target surface. This is the right
  scope for "allow *this window* to be self-activated"; the activator must
  identify the window. (Self-activating apps always set their surface.)
- **Target surface not a mapped toplevel → falls through.** No window, no rule,
  strict behavior.
- **Matching uses the real window's resolved rules**, so `match title="..."` and
  `exclude` compose exactly as they do for every other property — strictly more
  expressive than a top-level app-id list.

## Naming

The mechanism is settled; the property name is the only choice left:

- **`allow-self-activation`** (recommended) — reads as policy, concise. Document
  the precise meaning: "honor xdg-activation requests targeting this window even
  when the activation serial is stale/invalid; valid-serial activations are
  always honored."
- **`honor-xdg-activation-with-invalid-serial`** — verbatim match to the debug
  flag; maximally discoverable for anyone who found that flag, but long for a
  window rule.

Leaning `allow-self-activation`; defer to upstream taste.

## Security / correctness considerations

- Weakens focus-stealing prevention **only for windows the user explicitly
  matched** — strictly narrower than the existing global flag.
- `app_id`/`title` are client-asserted (a spoofing client could claim
  `app-id="dev.zed.Zed"` to opt itself in). This is the same trust model every
  `window-rule` match already relies on, and the blast radius is "a spoofer can
  raise itself," which is what the user opted into for that match. One sentence in
  the docs; not a blocker.
- No change to redemption timeout or single-use semantics; `request_activation`
  untouched.

## Rejected alternative: flat top-level app-id list

An earlier draft proposed a flat `Vec<String>` of honored app-ids (à la
`ignore-drm-device`). Rejected: it's a parallel, weaker matching system bolted
beside the real one — app-id-only, no title/regex/`exclude`, and detached from
the per-window policy it logically belongs to. The window-rule property subsumes
it (`match app-id="..."` is the same thing, plus everything else for free).

## Prior art / references

- niri `token_created` / `request_activation`: `src/handlers/mod.rs:778`–`:843`.
- Global flag: `debug.honor_xdg_activation_with_invalid_serial`
  (`niri-config/src/debug.rs`; used at `src/handlers/mod.rs:799`), with the
  Discord/Telegram rationale in the surrounding comment.
- smithay grant/redeem flow: `xdg_activation/dispatch.rs` (`Commit` →
  `token_created` → `known_tokens`; `Activate` → `request_activation`);
  `XdgActivationTokenData` fields (`serial`, `app_id`, `surface`) in
  `xdg_activation/mod.rs`.
- Window-rule precedent: `WindowRule`/`ResolvedWindowRules` `Option<bool>`
  properties (`niri-config/src/window_rule.rs:12`, `src/window/mod.rs:34`).
- xdg-activation serial discussion:
  https://gitlab.freedesktop.org/wayland/wayland-protocols/-/issues/150

## piri fork note

Entirely additive: one config field, one `ResolvedWindowRules` field + merge arm,
one ~5-line check in `token_created`. The only existing function touched is
`token_created`; the resolve-loop edit follows the established per-property
pattern. Re-sync cost is minimal, and the change is a clean upstream candidate.

Build/test: `cargo build`; `cargo test --all --exclude niri-visual-tests`;
`cargo clippy --all --all-targets`; `cargo fmt --all` (nightly). MSRV 1.85. A
focused test in `src/handlers/` (mapped window + matching rule + stale-serial
token ⇒ granted; non-matching ⇒ rejected) mirrors existing handler tests.

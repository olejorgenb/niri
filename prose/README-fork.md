# This checkout is a soft fork of niri

This is a personal soft fork of `YaLTeR/niri` ("piri"). Personal work lives on
an integration branch named after the upstream release it sits on, currently
`piri-v26.04`. Some of it may be offered upstream, but none of it is assumed to
land.

`CLAUDE.md` and `AGENT.md` are the **fork's** agent guidance (upstream has
neither): build commands, architecture, and how to add an action. For upstream's
own conventions see `docs/wiki/Development:-*.md`. For branch work, this
document wins where they conflict. It does *not* apply to anything headed for an
upstream PR; see "The inversion" at the end.

## Premises

1. **The work may never land upstream.** Merging is a hope, not a plan.
2. **Rebase cost is recurring; review cost is one-off.** Every line the fork
   changes in a file upstream also edits is a conflict paid again on each
   rebase. Every line it merely *adds* is nearly free.
3. **Not all conflicts are bad.** Some surface real drift that a clean textual
   rebase would hide.
4. **Duplication hides drift.** A copied helper silently keeps the old behaviour
   when upstream fixes the original. It is a trade, not a free win.

## Topology

| Ref | Role |
|---|---|
| `origin` | `git@github.com:YaLTeR/niri.git`, the real niri. Note: **upstream is `origin` here**, unlike the zed, kitty and pi forks. |
| `ole` | `git@github.com:olejorgenb/niri.git`, the personal GitHub fork. Publishes and backs up the integration branch. |
| `desktop-work` | The same checkout on the work desktop. Used to exchange branches. |
| `th` | `hedning/niri`, another fork. Reference only. |
| `main` | Mirror of `origin/main`. Never commit here. |
| `piri-vX.Y` | The integration branch. Sits **directly on the upstream release tag** `vX.Y`. Its first-parent history is: the tag, small fork commits, `--no-ff` merges of feature branches, more small commits. |
| feature branches | One feature each, with a plain name (`dynamic-window-rules`; the older `feat/collapse-column` and `feat/labels` predate dropping the prefix). Branched off the integration branch and merged back with `--no-ff`, possibly more than once. Kept after merging, so fixups can be squashed into them. |
| `<name>.plan` | Prose-only branch holding a plan under review. The feature branch is built on top of it. |
| `running-version` | Worktree in `git-worktrees/running-version` (excluded via `.git/info/exclude`), pinned to the upstream base tag. |
| `prose/` | Notes, ideas, plans, requests, this file. Tracked on the integration branch; upstream has no such directory. Plans are retired when their feature is done (see "Retiring plans"). |
| `prose/spec/` | Finished features as built: rules, reasons, what was left out. Written when the plan (and its request or idea, if fully covered) is retired. |
| `prose/next-rebase/` | Conflicts already known to be waiting in upstream `main`, written ahead of the next hop. |
| `AGENT.md`, `CLAUDE.md`, `PROJECT.md` | Fork-only files. Never conflict. |

There are no `vX.Y-ole`-style fork tags; the branch name carries the base.
Rebasing destroys the fork's history, so the cycle below creates the new branch
as a copy and leaves `piri-<old-tag>` untouched. That old branch is the only
record of the fork on the previous release: don't delete it.

## Catching up with upstream

niri's release tags sit **on `main`** (`v26.04` is reachable from
`origin/main`), so following a release means one rebase onto the new tag.
Releases are a few months apart (v25.08, v25.11, v26.04), and each is a large
hop. Rebase onto each one; stay on stable tags, not `main`.

### The cycle

```sh
git fetch origin --tags
git tag -l 'v*' | sort -V | tail                     # pick the new tag from the list
git switch -c piri-<new-tag> piri-<old-tag>
GIT_SEQUENCE_EDITOR=: git rebase -i --rebase-merges --autosquash \
    --onto <new-tag> <old-tag> piri-<new-tag>
cargo build && cargo test --all --exclude niri-visual-tests
# semantic review (see below), then build and install
```

`<old-tag>..piri-<old-tag>` is always exactly the fork's own commits.
`--rebase-merges` keeps the feature merges as merges. Point each feature branch
at its rebased tip afterwards (`git branch -f`) if you'll keep working on it.

Read `prose/next-rebase/` first. It lists where upstream `main` already rewrites
code the fork extends, written while the fork code was fresh. Re-check it against
the actual tag; later upstream commits change the picture.

`rerere` is enabled. Check what it reapplied (`git diff` after "Resolved … using
previous resolution") rather than trusting it blindly.

### Fixups across a merge

A `fixup!` for a commit inside an already-merged feature branch can't be
autosquashed on the integration branch without rewriting the merge. Either do it
as part of the next catch-up (`--rebase-merges --autosquash` handles it), or redo
it by hand:

1. Commit the fixup on the feature branch, and autosquash it there.
2. Recreate the merge on the old merge's first parent, reusing its message
   (`git merge --no-ff -m "$(git show -s --format=%B <old-merge>)" <feature-branch>`).
3. Rebase the rest of the first-parent history on top of it.

Merges that were automatic can be checked first with
`git merge-tree --write-tree <merge>^1 <merge>^2`. If that gives the merge's
own tree, recreating the merge is safe. Afterwards, the tree of the new tip
should equal the old tip plus the fixups.

### Recurring conflicts, and how to resolve them

From `prose/next-rebase/2026-10-04-upstream-main-conflicts.md`:

- **`src/layout/scrolling.rs`.** The hot spot. Column collapse and labels hook
  into `window_under`, `active_window_visual_rectangle`, `Column::new` and the
  column render path, all of which upstream reworked after v26.04. Find where
  the logic went before resolving.
- **`src/input/mod.rs`.** Pointer-button and tablet handlers, plus the test
  module.
- **`niri-config/src/lib.rs`.** The re-export list and tests: both sides add
  entries. Keep both.
- **`Cargo.toml` / `Cargo.lock`.** The fork adds one dependency
  (`unicode-segmentation`). Upstream bumps Smithay and friends. Take upstream's
  side, re-add the fork's line, and let cargo regenerate the lock.
- **`src/tests/mod.rs`.** Module list: keep both.

### Semantic review

A clean rebase that compiles only proves the fork's changes still *fit*
textually. Before installing:

1. **Overlapping files.** For each file both sides touch
   (`comm -12 <(git diff --name-only <old-tag> <new-tag> | sort) <(git diff --name-only <new-tag> HEAD | sort)`),
   read upstream's incoming changes next to the fork's.
2. **Things the fork calls but does not edit**, such as tile sizing, render
   element types and IPC structs. These can't produce a textual conflict.
3. **Conceptual overlap.** Did upstream ship an action, window rule or layout
   option that does the job of a fork feature, or claim its name in the config or
   IPC?
4. **Tests**, including `RUN_SLOW_TESTS=1 PROPTEST_CASES=20000 cargo test --release`
   for the layout, then a nested session (below).

Fix findings in the commit they belong to (`git commit --fixup` +
`--autosquash`), so the next rebase does not carry a separate patch over the
same hunks.

## Building, testing and installing locally

### Building

Build output lives outside the checkout, under `/var/fungible/...`
(`~/bin/externalize`). It sets `CARGO_TARGET_DIR` there and makes `target/` in
the repo a symlink to the same directory, so `target/release/niri` and
`$CARGO_TARGET_DIR/release/niri` are the same file. The Claude Code sandbox
can't write there; cargo commands run unsandboxed.

The build and test commands are in `AGENT.md`. Format with nightly `rustfmt`:
stable ignores the repo's `rustfmt.toml` options and reports unrelated diffs.

### Trying it in a nested session

```sh
scripts/smoke-nested.sh [--debug] [-c some-config.kdl]
```

It builds and starts niri as a window inside the running session. It
deliberately skips `niri-session`/`--session`, so the nested compositor leaves
the host's systemd and D-Bus environment alone. Nested niri uses `Alt` as Mod,
so it doesn't fight the host's bindings; `Alt+Shift+E` quits it. Most features
are checked this way before they're installed; the `prose/` plans record what
was checked.

### Installing

There are two routes. Both replace `/usr/bin/niri`, and both take effect at the
next login: niri has no in-place restart.

**RPM (what is installed).** Packaging lives in `~/contrib/niri-fedora` (see its
`README.md`):

```sh
cd ~/contrib/niri-fedora
./build-branch.sh piri-v26.04          # git archive + cargo vendor + rpmbuild
sudo dnf install "$(rpm --eval %_rpmdir)"/*/niri-26.04^<n>.g<sha>-*.rpm
```

It builds the **branch**, not the working tree. The RPM version comes from
`git describe` (`v26.04-82-g5636054` becomes `26.04^82.g5636054`), so it sorts
above Fedora's `26.04-N` and below an official `26.05`. The spec has no
`%postun` restart and ships `niri.service.d/50-reload-is-a-noop.conf`, so
installing never kills the running session. `rpm -q niri` and `niri --version`
then name the exact fork commit.

**Binary copy (quick).** For trying a build without packaging it:

```sh
scripts/install-binary.sh [--label NAME]
```

It builds a release binary from the **working tree** (it warns about
uncommitted changes), backs up `/usr/bin/niri` to `/usr/bin/niri.<NAME>-bak`
and installs the new one. `NAME` defaults to the version being replaced, from
`niri --version` (e.g. `v26.04-116-g844d7ed1`). It prints the rollback command.

The spec builds with default features, so this binary is equivalent to the RPM's.
But `rpm -V niri` flags the file, and any `dnf` reinstall or upgrade of `niri`
silently puts the packaged binary back. Roll back by copying the `-bak` file
over it. Older backups sit next to it (`niri.rpm-backup` is stock 26.04).

## Writing code here

- **Additive over refactoring.** New modules (`collapsed_column.rs`, `label.rs`,
  `ui/window_picker.rs`), new actions, new config sections and new test modules
  are nearly free. Edits *inside* upstream functions in `scrolling.rs`, `tile.rs`
  and `input/mod.rs` are paid for on every rebase.
- **Keep the fork's lines in upstream functions to one call.** For example,
  `Column::set_fullscreen` starts with `self.restore_all();` rather than four
  inline lines of collapse handling. Put helpers next to other fork code, and
  avoid moving upstream code around.
- **Don't change upstream signatures** that many callers use (`with_windows`,
  `tiles_with_ipc_layouts`, render element enums). Add a fork method beside them
  instead.
- **The drift threshold.** Copy a small helper (around 8 readable lines) rather
  than extract a shared one. For anything long or tricky, share it and accept
  the conflicts, so drift surfaces. Label deliberate duplication with a comment
  naming the original.
- **Rank the touches you can't avoid**, worst first:
  - `src/layout/scrolling.rs`, especially `Column` and the render and hit-test
    paths, which upstream is actively reworking.
  - `Cargo.toml` dependencies, which drag `Cargo.lock` along. Avoid new deps.
  - `niri-ipc` types: new fields on shared structs touch every consumer.
  - `niri-config` re-exports and `resources/default-config.kdl`: trivial
    conflicts.
  - `docs/wiki` pages: the fork documents its features there. Easy conflicts,
    but check the text still matches the code after a rebase.
  - New files, new enum variants, appended tests: effectively free.
- **Small corrections are `--fixup` commits** against the commit they correct,
  so features stay one coherent series to carry through rebases.

## Retiring plans

A plan in `prose/plan/` describes work in progress. It lives on the feature
branch while the feature is built ("as built" notes included), and is retired
when the feature is done:

1. Move anything the plan leaves open that is still wanted (deferred
   milestones, "Open, not blocking") to the idea doc the plan implements, or
   to a new idea or request. What is dropped is just dropped.
2. Delete the plan in the last commit on the feature branch,
   `prose: retire the <feature> plan`, then make the final `--no-ff` merge.
   The integration branch never carries a finished plan.

A feature merged in stages keeps its plan until its last merge. The plan stays
in history: `git log --diff-filter=D --stat -- prose/plan/` lists retired
plans, and `git show <retiring-commit>^:<path>` prints one.

## Reviewing code here

Review for correctness, style, simplicity **and rebasability**. A review should
include a *rebase surface* section: which upstream files are touched, and how
much each will hurt on the next rebase. Recommending the upstream-idiomatic
refactor without pricing its rebase cost misses the point.

## The inversion

If a change is going to become an upstream PR, drop these rules and follow
upstream's conventions: base it on `origin/main`, follow
`docs/wiki/Development:-*.md`, and expect review of the shared-helper,
refactored shape this document steers away from.

#!/bin/sh
# Build niri from the working tree (release) and copy it over the distro
# binary at /usr/bin/niri, keeping a backup of what was installed.
# Takes effect at the next login: niri has no in-place restart.
#
#   scripts/install-binary.sh [--label NAME]
#
# The backup is /usr/bin/niri.<NAME>-bak. NAME defaults to the git-describe
# version of the binary being replaced (from `niri --version`).
# Roll back with: sudo cp -a /usr/bin/niri.<NAME>-bak /usr/bin/niri
#
# Note: any dnf reinstall/upgrade of niri silently restores the packaged binary.
set -eu

repo_root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$repo_root"

label=
while [ $# -gt 0 ]; do
    case "$1" in
        --label) label=${2:?--label needs a value}; shift 2 ;;
        *) echo "usage: $0 [--label NAME]" >&2; exit 2 ;;
    esac
done

dest=/usr/bin/niri
target_dir=${CARGO_TARGET_DIR:-$repo_root/target}

if [ -n "$(git status --porcelain --untracked-files=no)" ]; then
    echo "warning: working tree has uncommitted changes; they will be in the binary" >&2
fi

cargo build --release
new=$target_dir/release/niri

if [ -z "$label" ]; then
    # "niri 26.04 (v26.04-116-g844d7ed1)" -> "v26.04-116-g844d7ed1"
    label=$("$dest" --version 2>/dev/null | sed -n 's/.*(\(.*\)).*/\1/p' | tr -c 'A-Za-z0-9._\n-' '_')
    [ -n "$label" ] || label=$(date +%Y%m%d-%H%M%S)
fi
backup=$dest.$label-bak

if cmp -s "$new" "$dest"; then
    echo "$dest is already this build; nothing to do."
    exit 0
fi

if [ -e "$backup" ]; then
    echo "backup $backup exists; keeping it"
else
    sudo cp -a "$dest" "$backup"
    echo "backed up $dest -> $backup"
fi
sudo install -m0755 "$new" "$dest"

echo "installed: $("$dest" --version)"
echo "rollback:  sudo cp -a $backup $dest"
echo "Takes effect at the next login."

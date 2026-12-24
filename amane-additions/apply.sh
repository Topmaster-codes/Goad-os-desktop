#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Puts Goad-OS's additions onto an Amane source tree: links the new files in and
# applies hooks.patch, a few lines in Amane's own files. Safe to run again.
#
# To move to a newer Amane: replace vendor/amane with the new release, keep the
# "changed for Goad-OS" edits (Vulkan, low power gpu) in gpu/shared.rs, then run this script.
# If the patch no longer applies, only the hooks need updating by hand.
set -euo pipefail

HERE="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
TREE="${1:-$HERE/../vendor/amane}"
GPU="$TREE/src/graphics/gpu"

[[ -d "$GPU" ]] || { echo "apply.sh: $TREE is not an Amane source tree" >&2; exit 1; }

for file in particles.rs particles.wgsl; do
    ln -sfn "$(realpath --relative-to="$GPU" "$HERE/$file")" "$GPU/$file"
done

if patch -p0 -R --dry-run -s -d "$TREE" <"$HERE/hooks.patch" >/dev/null 2>&1; then
    echo "amane-additions: hooks already applied"
elif patch -p0 --dry-run -s -d "$TREE" <"$HERE/hooks.patch" >/dev/null; then
    patch -p0 -s -d "$TREE" <"$HERE/hooks.patch"
    echo "amane-additions: hooks applied"
else
    echo "apply.sh: hooks.patch does not fit this Amane; see amane-additions/README.md" >&2
    exit 1
fi

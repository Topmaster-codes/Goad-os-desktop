# Goad-OS additions to Amane

`vendor/amane` is upstream Amane (MIT) plus two Goad-OS changes: it draws with
Vulkan unless `WGPU_BACKEND` says otherwise (`gpu/shared.rs`), and it can run
particles on the GPU. The particle code lives here, apart from upstream:

- `particles.rs`, `particles.wgsl`: a compute step that moves particles kept in a
  GPU buffer every frame, and what draws them. Linked into
  `vendor/amane/src/graphics/gpu/`.
- `hooks.patch`: the few lines in Amane's own files that call them
  (`Rectangle::particles`, a draw command, its routing, a capability check).
- `apply.sh [amane-dir]`: links the files and applies the patch. Safe to run again;
  CI checks `vendor/amane` already has it.

## Updating Amane

1. Replace `vendor/amane` with the new release.
2. Put the Vulkan default and the low power gpu choice back in
   `src/graphics/gpu/shared.rs` (the lines marked "changed for Goad-OS").
3. Run `amane-additions/apply.sh`. If the patch no longer fits, make its small
   edits by hand (every one is marked "changed for Goad-OS") and regenerate
   `hooks.patch` from the difference.

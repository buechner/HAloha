# Changes by HAloha

This is `i-slint-backend-linuxkms` 1.19.1 from crates.io (https://github.com/slint-ui/slint,
commit `5d235f5`), changed on 2026-12-26 and 2026-12-30. Slint is by SixtyFPS GmbH. HAloha uses this copy
under GPL-3.0-only. Only the kiosk build contains it.

## Why

The display takes turns with three buffers, so a buffer that comes back holds the picture
of three frames ago. The software renderer only knew how to reuse one of one or two frames
ago, and drew the whole screen again for every small change. It also drew straight into
memory that is slow to read, which soft edges and transparent colours have to do.

## What

- `renderer/sw/shadow.rs` (new): a copy of the picture in normal memory, and what the
  latest three frames changed.
- `renderer/sw.rs`: if the memory of the display is slow to read, it draws only what
  changed into that copy. The buffer of the display then gets what changed since it was
  on the screen last. With `SLINT_BACKEND_LINUXFB`, all is as before.
- `calloop_backend.rs`: opens `/dev/fb0` itself instead of asking `seatd`, which refuses it.
  So `SLINT_BACKEND_LINUXFB` also works with `seatd`, if the user is in the group `video`.
- `calloop_backend/input.rs`, `display.rs`, `fullscreenwindowadapter.rs`: touches and other
  absolute positions are turned like the picture if `SLINT_KMS_ROTATION` is set. Relative
  motion and scrolling are not, because a mouse is not turned together with the screen.
- `renderer/sw/tests.rs`: also tests three buffers, turned and not, and that a touch arrives
  where the picture shows its target.
- Removed: `Cargo.lock`, `Cargo.toml.orig`.

The copy needs 4 bytes per pixel, for example 2.3 MB at 1024 x 600.

## A new version of Slint

`Cargo.toml` of HAloha takes this folder in place of the package of the same version. With
another version of Slint, Cargo warns that the patch is not used, and the change is lost.
Then see whether Slint does this itself by now. If not, copy the new version here and make
the same changes. The three buffers are in `display/swdisplay/dumbbuffer.rs`.

## The tests

They need Linux, and `slint` itself, which the published package leaves out. In a copy of
this folder, add to `Cargo.toml`:

```toml
[dev-dependencies.slint]
version = "=1.19.1"
default-features = false
features = ["compat-1-2", "std", "renderer-software"]

[workspace]
```

and run `cargo test --features renderer-software,libinput,libseat,drm`.

# Licence

Copperweft uses **two licence layers** (see [DESIGN.md](DESIGN.md#licence-layers)).

| Layer | Crates | Licence |
|-------|--------|---------|
| **Permissive** | every crate under `crates/` except `copperweft-app` | **MIT OR Apache-2.0** |
| **GPL** | `copperweft-app` | **GPL-3.0-or-later** |

The `license` field of each crate's `Cargo.toml` is the formal declaration.
The licence texts are [`LICENSE-MIT`](LICENSE-MIT), [`LICENSE-APACHE`](LICENSE-APACHE) and
[`LICENSE-GPL`](LICENSE-GPL).

## Why two layers

- The **permissive layer** is meant to be reused. A Gerber writer or an integer
  geometry kernel is useful to PCB tools in general, and fencing them in with
  the GPL would cost them that use.
- The **GPL layer** is the application.

## The dependency rule

> **A crate in the permissive layer must not depend on a crate in the GPL layer.**

If it did, the permissive crate would in effect be GPL and the two layers would
collapse. The rule is checked mechanically in CI (`cargo xtask licenses`).

A new crate belongs in the permissive layer unless it contains GPL-derived code
or depends on the GPL layer.

## Third-party components

The example circuits, their part libraries, the icons and the silkscreen lettering were all
made here and are under the licences above.

The [Japanese UI test font](crates/copperweft-app/tests/fonts/README.md) is a
subset of Noto Sans CJK JP Regular, © 2014–2021 Adobe, licensed under the
[SIL Open Font License 1.1](crates/copperweft-app/tests/fonts/OFL.txt).
It is embedded only in the test binary.

What a build links in from crates.io:

| Component | Licence | Use |
|-----------|---------|-----|
| `clipper2-rust` (a Rust port of Clipper2) | BSL-1.0 | polygon clipping and offsetting, in the permissive layer |
| egui / eframe and the crates they bring in | MIT OR Apache-2.0, and other permissive licences | the window, in `copperweft-app` only |
| The fonts built into egui (`epaint_default_fonts`): Ubuntu Light, Hack, Noto Emoji, emoji-icon-font | Ubuntu Font Licence 1.0, MIT, OFL-1.1, MIT | embedded in the `copperweft-app` binary |
| Every other crate | MIT, Apache-2.0, BSD, ISC, Zlib, Unicode-3.0, CC0-1.0 and similar | see `Cargo.lock` |

The complete list of licences a dependency may carry is `deny.toml`, and
`cargo deny check licenses` fails on anything else. No dependency is under a
copyleft licence; all of them can be combined with GPL-3.0-or-later.

A binary of `copperweft-app` that is passed on has to come with the notices of
the crates built into it. `cargo about` or `cargo license` produces that list
from `Cargo.lock`.

What the program reads but does not ship:

| Component | Licence | Use |
|-----------|---------|-----|
| KiCad symbol, footprint and 3D model libraries | CC-BY-SA-4.0 with KiCad's exception | read from the copy on your machine, or fetched when you import a part; a part you import is copied into your own project |

# Copperweft

An open-source PCB CAD built around one division of work: **an AI assistant
builds the circuit, and a person leads the layout** — especially routing and
ground.

A circuit's correctness can be checked by a machine, so an assistant can be left
to generate, check and repair. A layout's quality cannot: EMI, return paths,
antenna efficiency and heat have no complete automatic measure. So the person
draws, and the machine is kept to tools and checks. The reasoning and the
structure are in [DESIGN.md](DESIGN.md).

## What it does

Reading, editing, checking and writing fabrication files all happen in one
window.

- **Schematic and layout are two views of one netlist.** Switch at any time
  (the tabs under the top bar, or X). A component selected on one page is selected
  on the other, and there is one undo history.
- **Edit the circuit on the schematic.** With the wire tool (W), click two pins
  to put them on the same net. Wires are not drawn by hand: they are derived
  from the netlist, so the drawing cannot disagree with the circuit.
- **Lay out by hand**: board outline, keepouts, 45° routing with snapping, layer
  changes and vias, zones with refill, component placement, rotation (R) and
  flipping (B), net roles, design rules, live DRC and ratsnest.
- **Let the machine fill in the rest.** Auto-placement and autorouting return a
  *proposal*: you see what it moves or adds, choose item by item, and accept.
  It never moves a component that is already on the board, and never touches
  copper you drew or locked.
- **Ask an AI assistant.** Write an instruction in the bar under the canvas. The
  assistant runs as a separate process and changes the design with the same
  commands you can type at a terminal.
- **Look at the board in 3D** (the "3D" tab): the object that will come back
  from the fab — solder mask, bare pads, silkscreen, holes — with a body
  standing on each component. Drag to turn it over. The surfaces are computed
  from the shapes the fabrication files are written from. A part is drawn
  from the 3D model its footprint refers to (KiCad's `(model …)`, a STEP
  file); where there is none, or the file is not on this machine, its body is
  approximate, sized from the pads.
- **Write fabrication files**: Gerber X2, Excellon, Gerber job file,
  pick-and-place and BOM. The "Fabrication files" button asks for the folder
  in the system's file dialog, offering `<project name>-fab` beside the project
  (`logger.cwft` → `logger-fab`), and removes the copper and drill files
  another export left there under other layer numbers. It does what the `fab` command does:
  the zones are refilled first, and a board with no outline, a short, copper
  in a keepout or copper at the edge of the board is refused.

## Run it

```sh
cargo run -p copperweft-app -- --demo            # a small four-layer board to try the window on
cargo run -p copperweft-app -- myboard.cwft      # open a project, or create one with that name
```

A project created by name this way starts on the schematic page; "New" (Ctrl+N) and a start with no argument begin with an empty board on the layout page.

The window's text is available in English, Japanese, Simplified Chinese,
Korean, Spanish, French, German and Brazilian Portuguese. It starts in your
operating system's language and can be switched from the top bar;
`COPPERWEFT_LANG=ja` forces one. The command-line tools always answer in
English. The translations other than Japanese are machine-made and unreviewed —
corrections are welcome (`crates/copperweft-i18n/src/locales/`).

### The window

| Where | What |
|-------|------|
| Top bar | New (Ctrl+N), Open (Ctrl+O), project name, undo/redo, the schematic/layout tabs and the 3D tab, language, on the layout page the unplaced, DRC and unrouted counts (click the last two for the list), save (Ctrl+S; the first save, and Ctrl+Shift+S at any time, choose the place in the system's file dialog), fabrication files |
| Left column | Tools for the page you are on — layout: select S, route W, zone Z, outline O, keepout K; schematic: select S, wire W — fit (F), zoom, key list (?) |
| Bar above the canvas | Settings of the current tool |
| Bar below the canvas | What to click next |
| Bar under the canvas | The AI assistant: instruction, ask, restore, log |
| Right panel | Layers, and the tabs: Selection, Overview, Components, Nets, Rules, Checks, Auto |
| Bottom bar | Result of the last action, cursor position, grid, snap, zoom |

### Drawing

| Action | Result |
|--------|--------|
| Route: click a pad, a track end or a via | Finishes there. Clicking empty space adds a bend and continues |
| Route: destination not in a straight line | Reached with "straight, then 45°" |
| Zone, outline, keepout: click the start point again | Closes the shape |
| Right-click / Enter | Finishes what is being drawn where it is |
| Esc | Discards what is being drawn |
| Select tool: drag from empty space | Selects what is wholly inside the box (Shift adds) |
| Select tool: drag one segment of a track | The segment moves parallel to itself; its neighbours keep their direction, and what is joined to it follows. The track becomes yours, so the next autoroute run keeps it |
| Select tool: drag or rotate (R) a component | Tracks on its pads and vias inside them follow. One undo for the lot |

### The 3D preview

| Action | Result |
|--------|--------|
| Drag | Turns the board; past the edge it shows the bottom |
| Right-drag / middle-drag | Moves it |
| Scroll / pinch | Zooms |
| Double-click, F, "Whole board" | Brings the whole board back into view |
| "Top" / "Bottom" | Looks straight at that face |
| Esc, or a page tab | Back to the page (X goes to the schematic) |

Nothing is edited in the preview; undo, redo and save still work, and the
picture follows the board. From a terminal,
`copperweft-app do myboard.cwft board png3d out.png [--turn <yaw> <pitch>] [--closer <times>]`
writes the same view as a picture.

**Part models.** A footprint refers to its 3D models the way KiCad's do, and
a footprint imported from a KiCad library keeps the reference it came with
(`${KICAD10_3DMODEL_DIR}/Capacitor_SMD.3dshapes/C_0402_1005Metric.step`).
The files are looked for where KiCad is installed, or where
`KICAD10_3DMODEL_DIR` (any version number) points; a relative path is taken
from the project's directory. They are not copied into the project. The note
over the picture says whether the parts shown are their models or bodies
sized from the pads.

## Working with an AI assistant

1. Write the instruction in the bar under the canvas and press "Ask the AI".
2. The assistant runs as your local `claude` command and builds the library,
   circuit and board with `copperweft-app do …` / `lib …`.
3. While it works, editing is locked; you can look around, write the next
   instruction, or stop it. Each step it takes appears in the window as it
   happens, and the log under the canvas lists what it is doing — what it
   says, the commands it runs, the files and pages it reads, what failed —
   newest first. "Hide the steps" folds the list down to its newest line.
4. When it finishes, the lock is released. Fix things by hand or keep asking.
   "Revert to before asking" undoes the whole run.

The guide given to the assistant is [docs/AI_DESIGN.md](docs/AI_DESIGN.md)
(`copperweft-app guide` prints it). To use something other than `claude`, put
the command in `COPPERWEFT_AI_COMMAND`; the instruction arrives on standard
input, and each line the command prints is shown as a step while it runs.

The default assistant is started with a fixed set of permissions: it may run
`copperweft-app`, read and write files under the folder the project is in, and
read the web — nothing else, and nothing asks you for more while it works. To
bring in a file a manufacturer publishes (a reference layout as a `.zip`, a
datasheet PDF) it uses `copperweft-app fetch <https URL> <folder>`, which
downloads over https into a folder under the current one and unpacks a `.zip`
there. You can run it yourself the same way. From a terminal, `copperweft-app do myboard.cwft ai "<instruction>"` does
the same.

### Parts

The part library sits next to the project as `library/`, in KiCad's formats
(`symbols/*.kicad_sym`, `footprints.pretty/*.kicad_mod`) with a ledger,
`parts.json`, that records where each part came from and the datasheet evidence
for it. `lib --library <dir> verify` lists symbol pins that do not match
footprint pads and parts with no evidence.

An assistant places keepouts with `board keepout <keepouts.json>` (a rectangle
or a polygon, the layers, and what is kept out: tracks, vias, zone fill,
components); `board keepouts` lists them, a person's and the antenna's
included.

In the window, the zone tool (the polygon in the tool rail) takes the net of
the zone you are about to draw from the tool bar at the top of the canvas ("Zone's net") — any net, not only
ground — and a zone drawn inside a zone of another net becomes an island in
it. Two nets that may be joined can be tied in one place (`board tie <net>
<net> <x> <y>`), so that a second touch elsewhere is still reported.

What an assistant can do to a board from the command line matches what the
window offers: an outline of any shape (`board outline <outline.json>`), zones
of any shape beside the planes (`board zone add`, `board zones`, `board zone
remove`), pairs of nets that may be joined (`board tie`), locking copper so
that re-routing keeps it (`board lock`), a check that says where each violation
is (`board check`), and the fabrication files (`fab <folder>`), refused — as
the button is — while the board has no outline, or a short, a keepout
violation or copper at the edge of the board remains. In the files these
commands take, a length is a string with its unit (`"1.27mm"`); a bare number
is refused. `copperweft-app guide` prints what the assistant is told,
and `copperweft-app guide <topic>` the description of one command's file
(`library`, `outline`, `zone`, `keepout`, `antenna`).

KiCad parts can be imported from the window ("Components" tab → "Import a
KiCad part") from a file or an `https` URL, or from a terminal with
`lib --library <dir> import-symbols <where> [names…]` / `import-footprint <where>`.
Parts that cannot be downloaded are drawn from datasheet dimensions with
`lib --library <dir> author-footprint …` / `author-symbol …`.

### A complete example

[examples/nrf54l15-flash-ifa/](examples/nrf54l15-flash-ifa/) builds a 30 mm
four-layer board (nRF54L15, MX25R512F flash, edge-clip debug pads, a printed
inverted-F antenna) from commands alone:

```sh
cargo build --release -p copperweft-app
sh examples/nrf54l15-flash-ifa/build.sh /tmp/ble/ble.cwft    # ends with 0 unrouted, 0 DRC errors
```

[examples/loop-logger/](examples/loop-logger/) is a circuit with no
radio in it: a module that measures four 4-20 mA current loops and answers on
an RS-485 bus (75 parts, 48 nets, through-hole terminals), built on two, four
or six layers. It is a fixture for checking the router on boards of more than
four layers, not a design to manufacture:

```sh
sh examples/loop-logger/build.sh /tmp/logger/logger.cwft target/release/copperweft-app 6
```

[examples/pattern-player/](examples/pattern-player/) is the board that needs
six layers: a 100-pin controller, two memories on its 35-line bus, four output
latches and two 40-pin connectors (82 parts, 130 nets). On six layers — two
planes, four signal layers — it routes completely; on four, where the planes
leave two signal layers, it does not:

```sh
sh examples/pattern-player/build.sh /tmp/player/player.cwft target/release/copperweft-app 6   # or 4
```

## Build and test

```sh
cargo test --workspace              # debug; speed checks are skipped
cargo test --workspace --release    # speed checks are measured here
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
cargo xtask licenses                # the two licence layers
```

`rust-toolchain.toml` pins the toolchain, so CI and your machine run the same
compiler.

Some of the larger tests:

```sh
cargo test -p copperweft-autoroute --test benchmark         # autorouting four layers, 100 nets
cargo test -p copperweft-view  --test by_hand               # routing four layers through the window's own entry points
cargo test -p copperweft-project                           # save and reload gives the same board
```

Whether a board is routed correctly is decided by reading its fabrication
files back as plain shapes and comparing what touches what with the netlist
(no opens, no shorts), on the examples and on any project:

```sh
cargo test -p copperweft-app --release example_board::the_example_routes_completely -- --ignored   # seconds
cargo test -p copperweft-app --release loop_logger -- --ignored --nocapture                 # 2, 4 and 6 layers; minutes
cargo test -p copperweft-app --release pattern_player -- --ignored --nocapture              # signals on inner layers; six layers route, four do not
CW_FAB_CHECK=path/to/board.cwft \
  cargo test -p copperweft-app --release fab_check::a_project_reads_back_as_its_netlist -- --ignored --nocapture
```

The window can be exercised without a display. This feeds raw input events and
writes every tab and tool to `target/shots/` as images:

```sh
cargo test -p copperweft-app shots -- --ignored --nocapture
```

### CI

`.github/workflows/ci.yml` runs on pull requests: build and test on Linux, the
application's tests in an optimised build (speed thresholds only mean something
there), and `fmt` + `clippy` + `cargo xtask licenses`. macOS runs weekly and on
demand, because development happens on macOS and the tests are run locally
before a pull request. `deny.yml` checks third-party licences and advisories
when dependencies change.

## Limits

The main ones are listed in [DESIGN.md](DESIGN.md#known-limits). In the window:
a proposal is shown as a list and is not drawn on the board before it is
accepted, there is no hover highlight or context menu, and nobody but the tests
has confirmed how every tool feels in the hand.

## Licence

Two layers: the libraries are MIT OR Apache-2.0, the application is
GPL-3.0-or-later. See [LICENSING.md](LICENSING.md).

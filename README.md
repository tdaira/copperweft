# Copperweft

An open-source PCB CAD built around one division of work: **an AI assistant
builds the circuit, and a person leads the layout** — especially routing and
ground.

A circuit's correctness can be checked by a machine, so an assistant can be left
to generate, check and repair. A layout's quality cannot: EMI, return paths,
antenna efficiency and heat have no complete automatic measure. So the person
draws, and the machine is kept to tools and checks. The reasoning and the
structure are in [DESIGN.md](DESIGN.md).

![The layout page, with the routed example board open](docs/images/layout.png)

Reading, editing, checking and writing fabrication files all happen in this one
window. This page walks through it region by region; every label in quotes is
what the window shows in English.

## Run it

```sh
cargo run -p copperweft-app -- --demo            # a small four-layer board to try the window on
cargo run -p copperweft-app -- myboard.cwft      # open a project, or create one with that name
cargo run -p copperweft-app                      # an empty board
```

On Windows, use the x64 MSVC toolchain and build from the repository root
so Cargo picks up the static runtime setting. If you override Cargo's
rustflags, keep `-C target-feature=+crt-static` for the standalone executable.
The window uses Direct3D 12 through wgpu. The manual **Windows UI verification**
workflow checks DLL dependencies, opens a native window and runs the headless
window and KiCad import tests.

A project is a folder whose name ends in `.cwft`. A name that does not exist
yet starts on the schematic page and is created by the first save; `--demo`
and a start with no argument start on the layout page.

To see a finished board at once, build the example and open it:

```sh
cargo build --release -p copperweft-app
sh examples/nrf54l15-flash-ifa/build.sh /tmp/ble/ble.cwft    # ends with 0 unrouted, 0 DRC errors
target/release/copperweft-app /tmp/ble/ble.cwft
```

The pictures on this page are that project.

## The window

```
┌───────────────────────────────────────────────────────────────────────────┐
│ Top bar: New · Open · name · undo/redo        language · counts · Save ·  │
│                                                         Fabrication files │
├───────────────────────────────────────────────────────────────────────────┤
│ Pages: Schematic | Layout | 3D                                            │
├────┬──────────────────────────────────────────────────┬───────────────────┤
│ T  │ [tool bar: settings of the current tool]         │ Layers            │
│ o  │                                                  ├───────────────────┤
│ o  │                    canvas                        │ Tabs: Selection · │
│ l  │                                                  │ Overview ·        │
│ s  │         [hint: what to click next]               │ Components · Nets │
│    ├──────────────────────────────────────────────────┤ · Rules · Checks  │
│ ?  │ AI bar: instruction · Ask the AI · log           │ · Auto            │
├────┴──────────────────────────────────────────────────┴───────────────────┤
│ Status bar: last result · selection · cursor · grid · snap · zoom         │
└───────────────────────────────────────────────────────────────────────────┘
```

| Region | What it is for |
|--------|----------------|
| [Top bar](#top-bar) | The project as a whole: new, open, save, undo, language, what is left to do, fabrication files |
| [Pages](#pages) | The three views of the one design: "Schematic", "Layout", "3D" |
| Tool strip | The tools of the page you are on, then fit and zoom, and "?" (hover for the keys) |
| Canvas | The drawing. The bar floating at its top holds the settings of the current tool; the line at its bottom says what to click next |
| Right panel | On the layout page the "Layers" card, and on both pages the tabs: what is selected, the design as a whole, parts, nets, rules, checks, automation |
| [AI bar](#the-ai-bar) | An instruction for the assistant, and the log of what it did |
| [Status bar](#status-bar) | The result of the last action, the cursor position, grid and snap |

### Top bar

| Control | What it does |
|---------|--------------|
| "New" (Ctrl+N) | Starts an empty board. Asks first if there are unsaved changes, as closing the window or quitting does |
| "Open" (Ctrl+O) | Opens a project: choose its `.cwft` folder in the system's dialog |
| Project name | The folder's name, or "Untitled board"; "● Unsaved" beside it while there are changes not yet saved |
| Undo / redo (Ctrl+Z / Ctrl+Shift+Z) | One history for both pages: Ctrl+Z takes back the last step wherever it was made |
| Language (`en`, `ja`, …) | Switches the window's language at once |
| "Unplaced N" (layout page) | Components still piled at the origin or outside the board outline |
| "DRC N" and "Unrouted N" (layout page) | Design-rule violations, and pin pairs not yet connected. Click either to open the "Checks" tab. With the live check off there is one chip, "DRC off"; click it to switch the check on |
| "Components N" (schematic page) | The number of components in the circuit |
| "Save" (Ctrl+S) | Saves. The first save, and Ctrl+Shift+S at any time, choose the place in the system's dialog |
| "Fabrication files" | Writes the files a fab needs; see [below](#fabrication-files) |

On macOS, Ctrl is Cmd.

The window's text is available in English, Japanese, Simplified Chinese,
Korean, Spanish, French, German and Brazilian Portuguese. It starts in your
operating system's language; the choice made in the top bar lasts until the
window is closed, and `COPPERWEFT_LANG=ja` forces one. The command-line tools
always answer in English. The translations other than Japanese are machine-made
and unreviewed — corrections are welcome (`crates/copperweft-i18n/src/locales/`).

### Save recovery

Copperweft stages edits inside the project before replacing files. If a file
operation fails during replacement, it restores the files already changed.
After a successful update, `.cwft-previous.json` holds the previous text of
each changed file. A null value means the file was newly created. This covers
one save, including saves by the AI. Exclude this private file from shared
archives if you do not want to share earlier edits or logs.

If preparation is interrupted, the next save automatically clears the abandoned
staging directory after checking that its owner lock is free and installation
has not started. A leftover `.cwft-saving.done-*` directory is no longer in use
and may be removed once all writers have closed. `.cwft-saving.lock` stays
beside it: a save holds a lock on it while it runs, and the empty file is
reused by the next save.

File replacement is sequential. A forced shutdown or a second disk failure
during rollback can leave `.cwft-saving/` behind and block further saves.
Older staging directories without a recognised owner marker also require
manual review. Close all writers and copy the entire folder before recovery.
On a copy, use the staged `.cwft-saving/new/.cwft-previous.json` if present
to restore the listed project files to their prior contents. Check paths
before restoring. Move the staging folder out of the copy and verify that
the project opens before continuing. Keep separate backups of your projects.

### Pages

The schematic and the layout are two views of one netlist, so they cannot
disagree. Switch with the tabs or with X. A component selected on one page is
selected on the other.

"3D" shows the layout page's board as the object that will come back from the
fab. Nothing is edited there.

## The schematic page

Below 3 pixels per millimetre on sheets with at least 40 symbols, the
overview prioritises highlighted nets, selected references and block titles.
Zoom in to see pin details, values and overlapping labels. PNG captures
keep full detail by default. Use `schematic png <out> --detail overview`
to apply the same zoom-dependent filtering as the interactive viewer.

![The schematic page](docs/images/schematic.png)

The circuit is edited here: which parts there are, and which pins are joined.
Wires are not drawn by hand. They are derived from the netlist each time it
changes, so the drawing cannot disagree with the circuit; a net that is not
drawn as a wire is shown as labels of the same name (power and ground as a
symbol on each pin). The frames group the parts by functional block.

### Tools

| Tool | Key | What it does |
|------|-----|--------------|
| Select | S | Click a pin, a component or a net (a wire or a label). Drag a component to move it; R rotates it. Del removes the selected component from the circuit and the board — or, when a pin is selected, takes that pin off its net |
| Wire | W | Click two pins, one after the other, to put them on the same net: a new net if neither had one, the existing net if one did, and the two nets merged if both did. Esc or right-click cancels |
| Fit, zoom | F, wheel | Right-drag or middle-drag pans |

A symbol you moved stays where you put it when the schematic is rearranged.

### Right panel

| Tab | What is in it |
|-----|---------------|
| "Selection" | For a component: its value ("Change value"), "Remove from circuit", and the list of its pins with the net each is on. For a pin: "Disconnect from net". For a net: its role and its pins |
| "Overview" | Counts of components and nets, and "Rearrange the schematic" |
| "Components" | **"Add to the circuit from the library"**: the parts in `library/` beside the project; pick one and press "Add to the schematic". **"Import a KiCad part"**: a symbol (`.kicad_sym`), a footprint (`.kicad_mod`) and a part number, each from a file or an `https` URL, then "Import into the library". Files dropped on the window fill these fields |
| "Nets" | Create a net, and set a net's role (ground, power, RF, clock, …). The design rules follow from the role |
| "Checks" | **"ERC (circuit check)"**: "Run ERC" checks the circuit against the pin types of the symbols. **"Symbols"**: "Import symbols" brings in symbols for the parts on the board, and shows each so its pins can be checked by eye |

## The layout page

The picture at the top of this page. The board is drawn here: outline,
placement, routing, zones.

### Tools

Each tool shows its settings in the bar at the top of the canvas.

| Tool | Key | What it does | Settings in the tool bar |
|------|-----|--------------|--------------------------|
| Select | S | Click to select (Shift+click adds, Ctrl+click toggles). Drag from empty space to select what is wholly inside the box. Drag a component to move it, and one segment of a track to slide it | Rotate (R), flip to the other side (B), delete |
| Route | W | Click a pad or a start point, then a corner at a time. Clicking a pad, a track end or a via finishes there | "Width", the layer, and the net the track took from the pad it started on |
| Zone | Z | Click the corners of a copper area; click the start point again to close it | The layer and "Zone's net" — any net, not only ground |
| Board outline | O | Click the board's corners; closing replaces the outline | Width × height and "Make it this rectangle" |
| Keepout | K | Click the corners of an area copper must stay out of | "Name", "All layers" or the current layer only, and what is kept out: "All copper", or "Tracks and vias" (zones may still fill) |

For all drawing tools, right-click or Enter finishes what is being drawn where
it is, and Esc discards it. Below the tools: fit (F), zoom in, zoom out. The
wheel zooms about the cursor; right-drag or middle-drag pans.

**Routing.** A destination that is not on a straight or 45° line is reached
"straight, then 45°". The digits 1–9 change the layer; while a track is being
drawn they drop a via at the last corner and continue on that layer. The via goes
through the whole board and takes its size from the "Rules" tab. What you draw
is recorded as yours: the autorouter routes around it, and `board remove`
refuses to delete it. A track
is not allowed into a keepout, and the status bar says so.

**Moving.** When a component is dragged or rotated, the tracks on its pads and
the vias inside them follow, in one undo step. When one segment of a track is
dragged it moves parallel to itself, its neighbours keep their direction, and
that track becomes yours — the next autoroute run keeps it.

**Deleting.** The Del key deletes the selected tracks, vias and zones, never a
component: a selected one stays selected, and the status bar says so. The
delete button in the tool bar and in the "Selection" tab also deletes components
that only the board has. A component on the schematic cannot be deleted here:
its connections would stay in the circuit. Remove it on the schematic page,
which takes it off the board too.

**Zones.** A zone drawn inside a zone of another net becomes an island in it.
Drawing a zone records its boundary; the copper is filled by "Refill zones" in
the "Overview" tab, when a proposal is accepted, and always before fabrication
files are written.

**Snapping.** The cursor snaps to pad centres, track ends and corners, and via
centres within ten pixels, before it snaps to the grid. Each of the four can be switched off in
the [status bar](#status-bar).

### Layers

The "Layers" card at the top of the right panel has one row per copper layer:
its colour, "L1 front" … "L4 back", and how many tracks and zones are on it.
Click a row (or press its digit) to make it the layer you draw on. The eye
hides a layer or shows it again; that is only a way of looking, and is not
saved.

### Right panel

| Tab | What is in it |
|-----|---------------|
| "Selection" | Rotate, flip, **lock** and unlock, delete. Locked copper and components are moved neither by the machine nor by a drag. Select one component to edit its value and part number or enable **Silkscreen offset (mm)**. X and Y move the reference centre relative to the component origin along the board axes. Use **Compact (0.5 mm)** for smaller lettering and **Rotate 90°** for vertical text. Clear the offset checkbox to restore automatic placement. Layout shows nominal sizes (0.8 mm or 0.5 mm with 0.12 mm strokes). Check clearances before fabrication. The offset is saved in `placement.json` and used in Layout, 3D and fabrication output. JLC assembly uses its minimum text size and may relocate or omit a label that does not fit. For a zone: its net, and "Connect to this net and refill" |
| "Overview" | **"Outline"** as a rectangle of a typed size. **"Board contents"**: the counts. **"Keepouts"**: the list, each with a delete button. **"Zones"**: "Refill zones". **"Number of layers"**: inner layers are added or removed between the front and the back |
| "Components" | **"Build from the library"**: generic footprints made from dimensions (chip 0402–1206, SOIC-8, QFN-24, a 1×4 pin header), placed at the centre of the view. **"Footprints on this board"**: place another of one already in use. **"Placed components"**: click one to select it and bring it into view |
| "Nets" | Create a net, set a net's role, and connect the pad you last clicked or the selected zone to the selected net |
| "Rules" | **"Default dimensions (mm)"**: clearance, track width, via diameter and drill for nets with no role; RF and power dimensions follow from the role. **"Fabrication limits (mm)"**: what the board house can make — minimum track width, clearance, drill and annular ring, edge clearance and hole-to-hole spacing; the standard limits by default, "Back to the standard limits" restores them. **"Dimensions by role (mm)"**: the switch "Fine pitch (ICs below 0.5 mm pitch)", and each role's own clearance and track width (an empty field takes the default dimension). **"Nets that may be joined (net ties)"**: pairs of nets allowed to touch |
| "Checks" | **"DRC (copper check)"**: the switch "Check while drawing (live DRC)", the counts, and the list of violations — click one to bring it into view and ring it on the board. **"ERC (circuit check)"** and **"Symbols"** as on the schematic page |
| "Auto" | **"Auto-placement"**: "Place the rest". **"Autorouting"**: "Route the rest". Each returns a **proposal** |

A tab that does not fit is under "…". "Checks" shows the number of violations
beside its name, and "Auto" a dot while a proposal is waiting.

**Proposals.** The machine never changes the board by itself in the window.
"Place the rest" and "Route the rest" return a list — the components it would
move, or the tracks and vias it would add, each with a tick box — and nothing
happens until "Accept" (one undo step) or "Discard". Auto-placement moves only
components that are not placed yet, and autorouting leaves alone the copper you
drew or locked.

### Fabrication files

"Fabrication files" in the top bar writes Gerber X2 (copper, solder mask,
paste, silkscreen, board profile), an Excellon drill file, a Gerber job file,
pick-and-place and a BOM — fifteen files for a four-layer board with parts on
the top. It asks for the folder in the system's dialog, offering `<project
name>-fab` beside the project (`logger.cwft` → `logger-fab`).

Use a dedicated folder. Copperweft keeps a local `.copperweft-fab` record of
the last export. On re-export it replaces that set and removes obsolete files
only after checking their names and contents. Choose a fresh folder if you edited an output, removed part of the set,
or exported with an older version without a record.
After archiving all outputs, the folder with its record can be reused.
With a valid record, extra files such as a supplier's `drill_1_2.xln` stay in
place unless the new export needs the same name. In that case the export stops
before overwriting anything. Without a record, existing layer or drill files
with Copperweft output names also stop the export. Send only the listed
fabrication files to the manufacturer. Exclude hidden metadata and unrelated files.

If an export is interrupted, keep the folder including `.copperweft-export`
for recovery. It can contain earlier files moved aside during the update.
Export again to a new folder before sending anything to the manufacturer.
Directories named `.copperweft-export.done-*` contain retired files after a
successful export. They can be removed after closing any files still in use.

The zones are refilled and the board is checked first. Nothing is written, and
the status bar says why, while the board has no outline, or while copper of two
nets is closer than the required clearance (a short included), copper is in a
keepout, copper is too close to the board's edge, or a track or a gap is
below what the fab can make, whatever the rules allow. Those limits are set
under "Fabrication limits (mm)" in the "Rules" tab; they are the standard ones
(0.127 mm for both) until changed. Production export also stops on open connections,
any DRC error, unplaced, overlapping or out-of-bounds parts and antenna strip
intrusions. For projects with symbols or a schematic it checks ERC errors,
missing connected symbols and missing board pads. Board-only projects have no schematic ERC.
For work in progress, use `fab --preview <folder>` in a separate folder.
It still enforces outline and fabrication limits. The JSON response identifies
a preview and lists outstanding production blockers. Never order a preview.


Production checks honour the configured ERC severities. Every netlist pin
needs a physical board pad. Mechanical parts without pins need no symbol.
DNP components retain copper checks but do not count as assembly overlaps.
Lock both parts only after verifying an intentional overlap, or lock an
edge part for a deliberate overhang. Copper DRC remains in force. Preview
folders contain PREVIEW-DO-NOT-MANUFACTURE.txt and cannot replace a production set.

### Stock and cost estimate

Ask the in-app assistant to “Check Mouser stock for ten boards and list
shortages” or run these read-only commands with your saved credentials.

```sh
copperweft-app do project.cwft board stock mouser 10
copperweft-app do project.cwft board stock digikey
copperweft-app do project.cwft board stock both part "Texas Instruments" TPS63021DSJR 10
```

The optional count (1–1,000,000, default 1) means boards for the BOM or
total units for a single candidate. Only selected distributors receive part
numbers. The command requires network access and uses saved keys, independent
of temporary GUI entries. Results enter the AI context when invoked by an
assistant. Each supplier has a status, lines and currency subtotals. Check
for partial results even on success. Unknown stock is null. If all attempted
lookups fail, the command exits with an error. Nothing is written to the BOM
or approval records.

Open **Layout → Rules → Mouser / DigiKey estimate**. Enter the board count and a
[Mouser Search API key](https://www.mouser.com/api-search/), then choose
**Check stock and prices**. This uses the system `curl` and sends only part
numbers from your design to the selected distributors. Enable DigiKey to check
both suppliers concurrently, or disable Mouser to use DigiKey alone. Enter a
[DigiKey Client ID and Client Secret](https://developer.digikey.com/tutorials-and-resources/oauth-20-2-legged-flow)
and the [Account ID](https://developer.digikey.com/products/product-information-v4/productsearch/productpricing) for Product Information v4 in the dialog or save them in **DigiKey API settings**.
The DigiKey lookup requests JP/JPY standard prices, uses the returned currency,
and compares direct, non-fee package offers for exact manufacturer and part
matches in the first ten search results. It uses the minimum order as the
package increment and prefers priced offers, then sufficient stock, then lower line cost.
Unit prices are rounded to six decimal places. Hover
over the supplier in the stock column for the selected SKU. Totals are
separate per distributor and currency. Use **Mouser API settings** to save, replace or delete a
shared key in macOS Keychain, Windows Credential Manager or Linux Secret
Service. Leave the estimate key blank to use
the saved key. A temporary key overrides it for this dialog and works even if
the OS store is unavailable. Credentials are never written to project files.
Results stay in this dialog. Closing it stops further batches after any in-flight request.

Each populated part contributes to the required quantity. The estimate skips
DNP parts, rounds orders up to the minimum and order multiple, and selects
the quantity price for that order. Compare available stock with both required
and order quantities. A shortage counts missing parts for the actual build.
Prices include out-of-stock lines and exclude shipping and taxes. Subtotals
are separate by currency, with no exchange conversion.

A match requires a unique manufacturer and part number. Missing identifiers,
conflicting variants, ambiguous matches and unavailable stock figures leave
stock unverified. Missing prices prevent a complete total. A lookup does
not place an order or update the manually verified BOM stock quotes used
by production checks.

## The 3D page

![The 3D page](docs/images/3d.png)

The board as it will be made — solder mask, bare pads, silkscreen, holes — with
a body standing on each component. The surfaces are computed from the shapes
the fabrication files are written from.

| Action | Result |
|--------|--------|
| Drag | Turns the board; past the edge it shows the bottom |
| Right-drag / middle-drag | Moves it |
| Scroll / pinch | Zooms |
| Double-click, F, "Whole board" | Brings the whole board back into view |
| "Top" / "Bottom" | Looks straight at that face |
| Esc, or a page tab | Back to the page (X goes to the schematic) |

Undo, redo and save still work, and the picture follows the board.

**Part models.** A footprint refers to its 3D models the way KiCad's do, and
a footprint imported from a KiCad library keeps the reference it came with
(`${KICAD10_3DMODEL_DIR}/Capacitor_SMD.3dshapes/C_0402_1005Metric.step`).
The files are looked for where KiCad is installed, or where
`KICAD10_3DMODEL_DIR` (any version number) points; a relative path is taken
from the project's folder. They are not copied into the project. Where there
is no model, or the file is not on this machine, the body is approximate,
sized from the pads; the note beside "Whole board" says which you are looking
at.

### Printed antenna design

In **3D → Antenna design**, select an edge, feed pin (e.g. `L4.2`), ground net and dimensions in mm. The root coordinate is Y on the left/right edges and X on the top/bottom edges. Switching away from the inverted F moves the root to the feed and subtracts the feed gap from the path length. The folded option folds the tip back toward the feed. **Apply antenna** replaces the generated antenna, updates its ground tie and planes and preserves other routes. Undo restores the previous geometry and tie. Check connectivity and tuning again after editing.

The `board antenna` JSON accepts `pattern` values `inverted_f` (default), `inverted_l`, `folded_monopole`, `branched_monopole` or `meander`. For monopoles `short_at` sets the feed coordinate and `length` follows the radiating path. Only the inverted F uses `feed_gap` and `ground_vias`. As before, CLI regeneration clears machine routes.

**3D → Length tuning · FDTD** compares the current path and ±1 and ±2 steps on independent board copies. Set the target frequency (0.125–10 GHz), length step and grid pitch. The sweep uses 50 Ω over ±20% around the target and double decay time. Large grids enable longer runs (T ×2 or ×4). Reducing the grid pitch can separate candidates that look identical on a coarse grid.

The table shows the nearest reactance zero crossing with positive return loss and RL at the target. Hover over an invalid row for the reason. A star marks incomplete decay or negative RL elsewhere in the sweep. The suggestion prioritizes unflagged crossings, then frequency error, then RL. No crossing means no suggestion. **Use suggested length** changes the preview. Check the result at finer resolution and with longer decay before relying on it. **Apply antenna** commits the design.

Select **Multiple bands** to compare two to four bands. The suggested length maximizes the lowest sampled return loss across all bands, preferring unflagged candidates. With a branched monopole, select **Tune branch length** to vary the second arm. Check matching across every band.

### Antenna · FDTD

The 3D sidebar links directly to design, tuning and analysis. Tuning uses the draft and analysis uses the applied board. Clear **Auto air gap** to enter a minimum distance to the absorbing layer (1–100 mm, shared between both panels for this session). Each axis rounds outward to at least four cells. An oversized manual grid fails without reducing the gap. For the matching CAD commands see [the antenna guide](docs/ai/antenna.md).

In **3D**, open **Antenna · FDTD**. Fill ground zones first. Use the generated
antenna's feed or **Pick feed** on the top copper. Check that the bottom copper
directly below is the intended return. Set the band in GHz and the reference
impedance (50 Ω by default). Start at 1.5 mm and repeat at 1 mm and 0.65 mm.
Custom pitches from 0.25 to 4 mm are available. The BLE preset sweeps
2.2–2.7 GHz and the graph shades the range of [LE channel centres](https://www.bluetooth.com/wp-content/uploads/Files/Specification/HTML/Core_v6.3/out/en/low-energy-controller/radio-physical-layer-specification.html)
from 2.402 to 2.480 GHz when visible. The CPU worker normally limits the grid
to 1.6 million cells, 15,000 steps and 3 billion cell updates. Opt into **Large grids** for up
to 6 million cells, 30,000 steps and 80 billion updates. In that mode
**T** scales the entire observation window after the decay setting. Compare
×1, ×2 and ×4 for stability. A longer window also increases the interval
between saved field frames.
Large runs can take many minutes. Cancel stops the calculation.

**Run FDTD** drives a vertical resistive port with a modulated Gaussian pulse.
The 3D Yee grid uses a Courant factor of 0.96 and seven split-field absorbing
cells per face. Air padding targets the larger of 10% of the shortest
wavelength and 8% of the longest wavelength, bounded to 7–18 mm before
grid rounding. If the extra low-frequency padding exceeds the budget,
a warning appears before running with just the short-wavelength target.
At low frequencies the absorber can still affect near fields.
Check a narrower band and compare grids. The last third of both waves has a half-cosine taper.
Return Loss is −20 log₁₀ |S₁₁| in dB (display ceiling 120 dB). Hover over
the graph for values. Its 201 frequencies sample a finite observation window.
An amber dot marks the strongest interior matching peak. Green rings show
possible resonances where the input reactance X changes sign between samples
with positive return loss. Interpolation can miss narrow features or mark
poles. Inspect X on hover and verify candidates over a narrower band. Check
that the peak persists with **Double decay time** and a finer grid, especially
if the reflected pulse has not decayed or the result goes negative.

Select **Electric field** or **Magnetic field**, choose a height above
the board and play or scrub the pulse. These transparent slices show
instantaneous vectors and magnitude relative to each field's maximum over
the stored slices and times. H trails E by half a time step. Up to 144 frames
are stored on a reduced spatial grid, so fast oscillations can alias.

**Coarsen outer air grid** progressively increases cell size away from the board in both analysis and tuning. Compare against a uniform run when checking convergence.

Enable **Radiation pattern** and choose a frequency inside the sweep. Enter the substrate loss tangent at that frequency. Zero models a lossless board and gives 100% radiation efficiency. Total efficiency includes mismatch. Compare peak directivity, gain and realized gain in dBi. Drag the 3D pattern to rotate or select an XY, XZ or YZ cut. Select **Overlay pattern on board** to turn the pattern with the PCB. The cyan marker shows the antenna feed where the line meets the feed arm, or the selected port for a custom feed. Compare the combined pattern, Eθ and Eφ on a shared scale relative to the combined peak. Choose linear power (default), linear field or a 10, 20 or 30 dB range. See the [antenna guide](docs/ai/antenna.md) for assumptions and commands.

The radiation panel shows power balance error (ΔP) and sensitivity to the observation time (ΔP(t)). A change above 2% of accepted power during the final taper marks the radiation estimate as provisional. Compare longer runs before relying on efficiency, even when the port signal has decayed.

This is an exploratory estimate. Outer copper (including filled zones) and
plated through connections are ideal conductors. The substrate uses a
thickness-weighted uniform permittivity. Inner copper, conductor losses, component
loading and enclosures are omitted. Copper is merged by face. The solver samples
both ends and the midpoint of each grid edge, and separately follows trace
centrelines. An isolated land too small for a full edge can use one free
adjacent edge. This approximation changes its effective size. For the
feed and return the land must fit within one pitch on both axes and
that edge must also have its midpoint on the land. Other isolated lands
can span up to two pitches on each axis. Longer unresolved shapes may
be omitted. A disconnected trace at a feed stops the run rather than
being replaced by a synthetic port edge.
Choose a finer pitch if no such edge fits. Use a pitch smaller than the
narrowest thermal spoke or neck to avoid losing its connection. Small gaps,
narrow necks and diagonal traces can still change connectivity on the grid. Check critical designs with a detailed model and
measurements. Results stay in memory and do not change the board.

## The AI bar

The bar under the canvas is there on every page.

1. Select Claude Code (it is started with the newest Opus, `--model opus`) or
   GPT-6.3 Astra, write the design instruction and press
   "Ask the AI" (Cmd+Enter on macOS, Ctrl+Enter elsewhere). Both can work on the
   schematic and layout of the current project. Save any unnamed edits first:
   if a name is required, pressing "Ask the AI" opens a dialog offering "Save as".
   When Astra starts on a blank untitled board the app creates
   `~/Documents/Copperweft/design-<id>/Design.cwft` (override the root with `COPPERWEFT_OUTPUT_DIR`).
2. The assistant changes the library, circuit and board with the same commands
   you can type at a terminal (`copperweft-app do …` and `lib …`). The request
   includes recent project messages. The model can read the design and library,
   and tool output can be sent to the selected provider.
3. While it works, editing is locked. You can look around, zoom and switch
   pages, write the next instruction ("Ask again" queues it), or press "Stop
   the AI". The window reloads the project after each command, so you watch the
   design change. "Open log" lists what the assistant says, the commands it
   runs, the files and pages it reads and what failed, newest first; "Hide the
   steps" folds the list down to its newest line.
4. When it finishes, the lock is released. Fix things by hand or keep asking.
   "Revert to before asking" puts the project back as it was before the last
   instruction — including anything you changed by hand since, so it asks first.

Click the file icon beside the instruction (**Attach files**) or drop files into the window to give the next instruction
reference material. Select a file chip to remove it. PDF, PNG, JPEG, CSV, TXT,
Markdown and JSON are accepted. The draft and waiting requests share a 64 MiB
limit. Each selection captures the contents at that moment. Reattach a file
to use a newer version or refer to it in a later request.

Copperweft puts temporary copies in a unique directory under `ai-work` for
the running request and removes it when the run ends. After a crash or forced
quit, check for leftover `attachments-*` directories there before sharing the
folder. The provider may receive
file contents. Only attach material you can share. Replies may quote it in the
saved log. Reading PDFs and images depends on the provider and local tools.
The assistant is asked to name files it cannot read and ask before relying on
missing information.

The guide given to the assistant is [docs/AI_DESIGN.md](docs/AI_DESIGN.md)
(`copperweft-app guide` prints it). To use something other than `claude`, put
the command in `COPPERWEFT_AI_COMMAND`; the request arrives on standard input
(it says where to read the guide),
and each line the command prints is shown as a step while it runs.

For a quick layout trial on a dense board, use `board route 1 fast`.
It groups bus signals by connected devices within role priorities and limits
negotiation to eight iterations per grid. It saves a draft without polishing.
For one bounded repair, use `board route local`. It picks a 16 mm square
containing a cluster of open nets. Only nets entirely inside it are eligible.
`board route local R8 R9` also tries moving and turning R8 and R9 when all
their connections are eligible. A rejected repair leaves the project untouched.
A reduction in opens can carry additional warnings. Check the returned
`moved`, opens and DRC results. Finish with `board route` or `board tidy`
and recheck the board before fabrication.

During an AI-run `board route` or `board tidy`, the bar shows the current
stage, work items examined and the last available unrouted and DRC error
counts. The bar is for the current iteration only. Retries and cleanup
restart it. Progress messages in the adjacent `ai-work` folder are temporary.
The board on the canvas changes when the command saves its result.

The assistant is a command, not a desktop app: install Claude Code (`claude`) or
the Codex CLI (`codex`), start it once in a terminal and sign in. Copperweft
looks for it on `PATH` and then where its installers put it, so it is also found
on Windows, where Claude Code's installer does not add itself to `PATH`. An
installation inside WSL is not visible to the Windows program. On Windows the
assistant runs `copperweft-app` from PowerShell; Git for Windows is not needed.

Astra uses `codex exec` and your local Codex login. On macOS Copperweft prefers
the CLI bundled with ChatGPT in /Applications. Otherwise it uses `codex` on PATH.
The app does not pass OPENAI_API_KEY or CODEX_API_KEY to this command. The
session runs in the adjacent `ai-work` folder with workspace-write sandboxing.
Astra shell commands have outbound network access by default, including for
datasheet downloads and URL imports. This applies to all shell commands in
the session. For offline work, launch Copperweft with
`COPPERWEFT_ASTRA_NETWORK=0` and provide files locally. Leaving the variable
unset or setting it to `1` enables access. Other values disable it.
On Windows the session uses Codex's `unelevated` sandbox, which needs no
administrator. Its network isolation is weaker than on macOS and Linux, so do
not rely on `COPPERWEFT_ASTRA_NETWORK=0` there to keep a design private.
The project and its library are added as writable directories. Use a separate
folder for each design when you want independent libraries and work files.
The project backup does not include the adjacent library or work files.
`COPPERWEFT_AI_COMMAND` replaces Claude only.

The default assistant is started with a fixed set of permissions: it may run
`copperweft-app`, read and write files under the folder the project is in, and
read the web — nothing else, and nothing asks you for more while it works. To
bring in a file a manufacturer publishes (a reference layout as a `.zip`, a
datasheet PDF) it uses `copperweft-app fetch <https URL> <folder>`, which
downloads over https into a folder under the current one and unpacks a `.zip`
there. You can run it yourself the same way.

## Status bar

From left to right on the layout page: the result of the last action (hover for
the whole text), "Selected N", the cursor position in millimetres, "Grid" (type
a pitch; 0.05 mm at first), "Snap" with its four switches — "Pads", "Track
ends", "Vias", "Grid" — and the zoom in pixels per millimetre.

On the schematic page there is no grid or snap setting (symbols sit on a fixed
1.27 mm grid), and the current tool is shown.

## Keys

Hover over "?" at the bottom of the tool strip for this list in the window.

| Key | Layout | Schematic |
|-----|--------|-----------|
| X | Switch page | Switch page |
| S / W | Select / route | Select / wire |
| Z / O / K | Zone / board outline / keepout | — |
| 1–9 | Layer (a via while routing) | — |
| R / B | Rotate / flip the selected components | R rotates the symbol |
| Del | Delete the selected tracks, vias and zones | Remove the component, or take the pin off its net |
| Enter, right-click | Finish what is being drawn | Right-click cancels a wire |
| Esc | Discard what is being drawn | Cancel the wire, or clear the selection |
| F | Fit everything in view | The same |
| Ctrl+Z / Ctrl+Shift+Z | Undo / redo | The same |
| Ctrl+S / Ctrl+Shift+S | Save / save somewhere else | The same |
| Ctrl+N / Ctrl+O | New / open | The same |

## The same things from a terminal

Everything the assistant does, it does through the command line, and so can
you. `copperweft-app do <project.cwft> …` opens the project, makes one change,
saves, and answers with one JSON value; an open window notices and reloads.

| In the window | From a terminal (`copperweft-app do P …`) |
|---------------|-------------------------------------------|
| The counts in the top bar | `status` |
| Wire, disconnect, add or remove a part, change a value | `circuit show`, and `circuit apply <circuit.json>` with the whole circuit |
| "Rearrange the schematic"; drag a symbol | `schematic layout`; `schematic move <ref> <x> <y> [angle]` |
| "Run ERC" | `circuit erc` |
| "Make it this rectangle"; the outline tool | `board outline <w> <h>`; `board outline <outline.json>` |
| "Change the number of layers" | `board layers <n>` |
| "Default dimensions", "Fabrication limits", "Dimensions by role (mm)" | `board rules <rules.json>` |
| Net ties | `board tie <a> <b> [<x> <y> [radius]]`, `board untie`, `board ties` |
| Lock, unlock | `board lock <names…>`, `board unlock <names…>` |
| Drag, R, B on components | `board place <placement.json>`; `board placement` lists |
| "Place the rest" and "Accept" | `board autoplace` |
| "Route the rest" and "Accept" | `board route [rounds]` |
| The route tool | `board track …`, `board via <x> <y> <net>`, `board connect <pin> <pin> [width]` |
| Del on copper | `board remove <names…>`, `board unroute [nets…]` |
| The zone tool | `board zone <net> <layers>` (a plane over the whole board), `board zone add <zone.json>`, `board zone remove <names…>`, `board zones` |
| The keepout tool | `board keepout <keepouts.json>`, `board keepout remove <names…>`, `board keepouts` |
| The "Checks" tab | `board check` — says where each violation is, and what would stop the fabrication files |
| "Fabrication files" | `fab <folder>` |
| "Ask the AI" | `ai "<instruction>"` |
| A page as a picture | `schematic png <out>`, `board png <out>`, `board png3d <out> [--turn <yaw> <pitch>] [--closer <times>]` |

The two commands that stand for a proposal accept all of it at once. Only the
command line has `board antenna <antenna.json>` (a printed inverted-F antenna
with its keepouts), `board spread` (push components apart) and `board tidy`
(shorten and straighten autorouted tracks; `board route` runs it too).

In the files these commands take, a length is a string with its unit
(`"1.27mm"`); a JSON number is refused. `copperweft-app guide` prints the whole
description, and `copperweft-app guide <topic>` that of one command's file
(`library`, `outline`, `zone`, `keepout`, `antenna`).

### Parts

The part library sits next to the project as `library/`, in KiCad's formats
(`symbols/*.kicad_sym`, `footprints.pretty/*.kicad_mod`) with a ledger,
`parts.json`, that records where each part came from and the datasheet evidence
for it.

| In the window (schematic page, "Components" tab) | From a terminal (`copperweft-app lib --library <dir> …`) |
|--------------------------------------------------|-----------------------------------------------------------|
| The list under "Add to the circuit from the library" | `list`, `search <word>`, `show <mpn>` |
| "Import a KiCad part" | `import-symbols <file or URL> [names…]`, `import-footprint <file or URL>`, then `put-part <part.json>` |
| — | `author-footprint …`, `author-symbol …`: draw a part from datasheet dimensions when there is nothing to download |
| — | `verify`: pins and pads that do not match each other, parts with no datasheet, authored parts with no evidence, and anything in a footprint file that could not be read |

## Examples

[examples/nrf54l15-flash-ifa/](examples/nrf54l15-flash-ifa/) builds the board
in the pictures — 30 mm, four layers, an nRF54L15, an MX25R512F flash,
edge-clip debug pads and a printed inverted-F antenna — from commands alone
(see [Run it](#run-it)).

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
cargo test -p copperweft-app --release loop_logger -- --ignored --nocapture                 # 2, 4 and 6 layers
cargo test -p copperweft-app --release pattern_player -- --ignored --nocapture              # signals on inner layers; six layers route, four do not
CW_FAB_CHECK=path/to/board.cwft \
  cargo test -p copperweft-app --release fab_check::a_project_reads_back_as_its_netlist -- --ignored --nocapture
```

The window can be exercised without a display. This feeds raw input events and
writes every tab and tool to `target/shots/` as images:

```sh
cargo test -p copperweft-app shots -- --ignored --nocapture
cargo test -p copperweft-app shot_walk -- --ignored --nocapture   # routes, exports and changes language, and checks the board after each step
```

The pictures on this page are made by the `png` commands in the table above.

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

### Importing a KiCad board

Save your work, then choose **KiCad** in the toolbar. Pick a KiCad 9 or 10
`.kicad_pcb` or its same-stem `.kicad_pro`, and choose a **new** `.cwft`
folder. Selecting a project also reads net classes and selected board rules.
Selecting just the PCB uses Copperweft defaults.

To include a schematic, select the same-stem `.kicad_sch`
(20250114 or 20260306).
The PCB is required. Its companion project supplies rules when present.
The importer links embedded symbols by reference and pin number and
preserves their placement. Gates sharing a reference move together.
Connections are redrawn from the **PCB netlist**. Check schematic and
board parity first. Sheet wiring, graphical annotations, power symbols
and schematic-only items are omitted. Hierarchical sheets are flattened
into named blocks. The importer uses the instance path to distinguish
repeated child sheets. Keep child files inside the project directory.
Import supports up to 256 sheet instances, 32 levels and 64 MiB of child
sheet data.

Review the preflight before saving. An error blocks import. Omissions
require explicit approval in the window or with `--allow-loss`. Changes
such as default stackups and flattened curves are informational.
Copperweft DRC errors and unrouted connections are listed separately.

When a project file is loaded, `summary.project_drc_errors` and
`summary.project_errors_by_rule` estimate the supported project checks on
the imported geometry. Compare with the errors in `violations` from
`kicad-cli pcb drc --all-track-errors --format json`. Compare
`unconnected_items` separately with `summary.unrouted`. KiCad normally
reports only a subset of violations on a track.

The estimate uses explicit track and via minima, a 500 nm copper clearance
tolerance and separate clearance for bare round non-plated holes. It
counts partial thermal connections on cached fills by counting crossings
of pad outlines and same-layer track exits. Explicit warning and ignore
severities are filtered for mapped rules. Individual DRC exclusions and
custom rules are not evaluated. This cannot distinguish all isolated spokes, solid pads
and missing reliefs. The estimate excludes factory-specific via process
checks. For a stricter fabrication minimum, `summary.limit_comparison`
shows the effects on hole spacing, drill diameter, via annular ring and
copper-to-edge distance. `summary.drc_errors`, board markers, saved rules
and export gates retain the full Copperweft checks. Import does not run
KiCad or establish electrical equivalence. Review omitted project rules
and check the original and refilled boards before fabrication.

Use `--check` for a JSON preview without writing files. It exits with
status 1 on blocking errors. If parsing fails, dependent checks may be
unavailable. Detection covers known limitations. Review the saved
`kicad-import.json` inside the new project before fabrication.

```sh
copperweft-app import-kicad --check demo.kicad_pro
copperweft-app import-kicad --allow-loss demo.kicad_pro demo.cwft
copperweft-app do demo.cwft board png demo.png --no-overlays
copperweft-app import-kicad --check demo.kicad_sch
copperweft-app import-kicad --allow-loss demo.kicad_sch linked.cwft
copperweft-app do linked.cwft schematic png sheet.png
```

The importer accepts KiCad 9 (20241229) and KiCad 10 (20260206) boards
with 2 to 32 copper layers (even counts). One outer contour can contain disjoint
cutouts. Lines, rectangles, polygons, circles and arcs are supported. Curves are flattened.
Plated and mechanical oval drills retain the tool diameter and travel
and export as Excellon G85 slots. Copper offsets leave the drill in place.
Custom pads support one filled polygon containing the anchor.

Through, blind and buried vias retain their endpoints. Import grants no
fabrication approval for partial spans. Layer-specific rule areas preserve
routing, via, pad, pour and component restrictions. Sheet placement rules
are omitted. Zones with interior holes retain their cutouts. Multilayer
zones become independently editable zones with separate cached fills.

Inner layers follow KiCad’s physical order. The importer reads copper and
dielectric thicknesses, core or prepreg material, relative permittivity,
loss tangent and supported surface finishes. Stack thickness excludes
solder mask. Missing stack data uses standard values for the layer count,
including HASL for an unspecified finish. Identical dielectric materials
within a gap are combined using their total thickness and the individual
thicknesses are shown in the name. Mixed sublayers, microvias and selective
annular ring removal are unsupported. Import also rejects rounded Edge.Cuts
rectangles, backdrilling, tertiary drilling, post-machining, and active
covering, plugging, filling or capping settings. Use separate lines and
arcs for rounded board corners. Stacked pin ranges are unsupported.

Footprint copper drawings are imported as unnumbered copper pads.
Mask and stencil drawings and individual stencil windows move with the
footprint. Lines, arcs, circles, rectangles and polygons are supported on
the front and back. Fabrication text, complex window shapes and unsupported
strokes block import. Pad margins take precedence over footprint and
board defaults. Relative paste margins are applied separately to the
local width and height.

Saved zone copper is imported separately from its editable boundary. Empty
zones stay empty. Refill after edits and compare the result with KiCad.
Imported tracks survive rerouting. The importer reopens the new project and
compares both board and settings.

Project import reads class clearance, track width, via diameter and drill,
exact net assignments and board minima for clearance, track width and via
diameter. Copper-edge, hole spacing, through drill and via annular ring
minima can increase the fabrication limits. The clearance minimum is applied to class values at import.
Use the PCB directly if the project uses wildcards or ambiguous regular
expressions. Unused literal assignments are retained.
Pad clearance is a lower bound in DRC and zone filling. A smaller local
value does not relax board rules. Same-component pads use the fabrication
minimum. Saved copper reflects KiCad rules, so DRC results can differ.

Projects with copper offsets, local pad rules or stored classes require
Copperweft project format 2 to prevent older builds from silently dropping
these fields. Slots, board or zone cutouts and pad-specific keepouts require
version 3. Independent mask or paste openings and relative paste margins
require version 4. Existing versions 1 through 3 remain readable.

**Check before fabrication.** Remaining rules,
drawings (including copper text), teardrops, sourcing and BOM or
placement exclusions are omitted. Check that cached copper is current,
compare connectivity with the source and run DRC.

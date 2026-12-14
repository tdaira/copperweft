# Copperweft design

This document describes the program as it is built today: what the parts are,
how they depend on each other, and why the load-bearing decisions were made.
It is not a roadmap. What is missing is listed at the end, under
[Known limits](#known-limits).

The source is the authority for detail. Every crate and most modules open with
a comment that explains what they do and why; this document ties those together
and is the place they refer back to by section name.

## Who does what

Copperweft is a PCB CAD built around one asymmetry:

- **Whether a circuit is correct can be checked by a machine.** Electrical rule
  checks are deterministic, so an AI assistant can be left to build a circuit,
  run the checks, and repair what they report.
- **Whether a layout is good cannot.** EMI, return paths, antenna efficiency,
  heat and manufacturability have no complete automatic measure. So the person
  leads placement, routing and ground design, and the machine is limited to two
  jobs: tools that make drawing easier, and checks.

Everything below follows from that. A person's work always outranks generated
work ([Provenance and connectivity ownership](#provenance-and-connectivity-ownership)),
generated work arrives in the window as a proposal the person accepts or rejects
([Proposals](#proposals)), and the AI assistant works through the same commands
a person can type ([Working with an AI assistant](#working-with-an-ai-assistant)).

## What a netlist cannot say

A netlist says which pins are joined. It does not say what a piece of copper is
for, and on some boards that is the part that matters most.

### The antenna that is not in the netlist

Take a board with a printed inverted-F antenna, drawn by hand on the top layer.
Under it, the copper of every other layer stops at a line chosen for the
antenna: a share of the board is kept free of copper on purpose. The antenna's
shorting stub touches the ground plane, so a CAD program that writes the
netlist from the copper merges the antenna's feed pin into the `GND` net. A
tuning capacitor next to it can end up with both pins on `GND`.

"The feed pin is on `GND`" is true as topology and fatal as meaning:

> An autorouter given only the netlist destroys this board. It sees the feed
> pin as an unconnected ground pin and draws the shortest track to the nearest
> ground copper. Locking the antenna does not help: the router breaks the
> design by *adding* a track, not by changing an existing one. Meanwhile the
> ratsnest shows the pin as unconnected forever and the connectivity check
> reports it forever.

"Do not modify this" is not enough; the model needs a way to say "the person
has already made this connection — do not add to it either". That is
`ConnectivityOwnership` (below). The same case is why keepouts constrain
placement, routing and zone fill alike, and why a zone boundary drawn by a
person is never recomputed.

## Crates

One Cargo workspace, in layers. A crate depends only on crates in lower rows.

```
 GPL-3.0-or-later    app
 ─────────────────────────────────────────────────────────────────────────
 MIT OR Apache-2.0   project   render   solid
                     circuit   drc   view   library
                     rules   edit   zone   autoroute   place   fab   io-kicad
                     model
                     geom
                     units   i18n
```

Above the base (`units`, `geom`, `model`), the dependencies are few:
`drc → rules`, `circuit → rules`, `view → edit`, `library → io-kicad`,
`project → circuit, rules`, `render → circuit, edit, view`, `solid → fab`. The
application sits on top of the rest. `i18n` depends on nothing, and every crate
that words a sentence for the window depends on it. `autoroute` does not: the
application words the reason for a run that cannot start from the error's kind.

| Crate | What it holds |
|-------|---------------|
| `copperweft-units` | Lengths as integer nanometres, angles as millidegrees, Gerber/Excellon coordinate formats |
| `copperweft-i18n` | The window's text in each language: the `tr!` macro and the catalogues |
| `copperweft-geom` | Exact integer 2D geometry: predicates, polygons, boolean and offset operations (Clipper2), triangulation |
| `copperweft-model` | The board and netlist: typed IDs, provenance, connectivity ownership, net roles, stackup, pads, footprints, symbols, tracks, vias, zones, schematic placement |
| `copperweft-rules` | Constraints, the condition language, net classes, the role policy, the fabrication limits |
| `copperweft-edit` | Changes as values: change set → diff → apply → undo; follow-me geometry when a component or segment is dragged |
| `copperweft-drc` | Design rule check with an R-tree index |
| `copperweft-circuit` | Electrical rule check, and deriving a schematic's wires and labels from the netlist |
| `copperweft-zone` | Zone fill: clearances, thermal relief, minimum width, island removal |
| `copperweft-autoroute` | Multi-layer autorouter: grid A*, preferred direction per layer, negotiated congestion |
| `copperweft-place` | Auto-placement: attract → spread → anneal → repair → polish, minimising half-perimeter wire length |
| `copperweft-fab` | Writing Gerber X2 (millimetres, 3.4) and Excellon, `.gbrjob`, pick-and-place and BOM; readers for those Gerber and Excellon files, to verify what was written |
| `copperweft-project` | The project directory format |
| `copperweft-io-kicad` | Reading and writing KiCad footprints and symbols |
| `copperweft-library` | The part library: KiCad files plus a ledger of where each part came from; footprints and symbols built from dimensions and pin tables (`copperweft_library::generate`) |
| `copperweft-view` | The interaction core, without a window: camera, picking, snapping, selection, the tool state machine |
| `copperweft-render` | Board, schematic or symbol → a list of screen-space shapes (the "scene") |
| `copperweft-solid` | Board → a 3D model (coloured triangles), and a picture of it drawn on the CPU. Reads the STEP models the footprints refer to |
| `copperweft-app` | The window (egui), the command-line tools, the AI bar, and the operations both call: applying a circuit, placing, routing (with pin escape) and tidying, zones and keepouts, the antenna, the fabrication export |

### Licence layers

Two layers. The libraries are `MIT OR Apache-2.0` so that other projects can
reuse them — an integer geometry kernel or a Gerber writer is useful well
beyond this program. The application is `GPL-3.0-or-later`.

**A permissive crate must never depend on a GPL crate.** One such line in a
`Cargo.toml` makes the permissive licence statement false, and it builds and
passes every test. `cargo xtask licenses` checks the direction mechanically and
runs in CI; `cargo deny` (`deny.toml`) checks the licences of third-party
crates.

## Units and coordinates

Every coordinate is an integer number of nanometres (`Nm(i64)`); every angle is
an integer number of millidegrees. No floating point in the stored geometry:
the only stored floats are a 3D model's offset, scale and rotation (kept as
KiCad wrote them) and a dielectric's permittivity and loss tangent.

- Equality, ordering and hashing are exact, so the same input gives the same
  output on every machine. Autorouting and placement can therefore be
  regression-tested, and fabrication files can be compared byte for byte.
- Gerber and Excellon coordinates are produced by exact integer arithmetic,
  rounded once to the format's step (100 nm for Gerber, 1 µm for Excellon).

Floating point appears only at the edges: converting to screen pixels, and
inside numeric algorithms that round back to integers before returning.

## The model

`Board` owns the outline, the origin setting, the stackup, footprints,
components, tracks, vias, zones, keepouts and the netlist. The netlist is the single statement of what is connected to
what; the schematic and the layout are two views of it
([Two pages, one design](#two-pages-one-design)).

### The stackup

`Stackup` lists the copper layers from top to bottom and the dielectrics between
them. **The board owns it, so the number of layers is a property of the design**
and not of the program: checks, zone fill, the router, the layer list in the
window and the fabrication output all read `board.stackup`. A board may have 1 to
32 copper layers (`Stackup::MAX_LAYERS`); a new one starts with four.

A layer is a number (`CopperLayer`, 0 = top), and the bottom is always the last
one. Changing the number of layers is one undoable change
(`Change::SetStackup`):

- **the top and the bottom stay where they are.** Inner layers are added or
  removed between them; what sits on the bottom moves with it, and a through
  via still goes all the way through;
- **nothing is thrown away to make room.** While a track, via, zone or
  layer-scoped keepout sits on a layer that would disappear, the change is
  refused and the layer is named;
- the dielectrics become the standard build for that number of layers
  (`Stackup::standard`: about 1.6 mm up to nine layers, thicker from ten), and zone
  fills are made again.

Dielectric thickness and material can be stored per layer but are not yet
editable in the window, and nothing derives a track width from them.

### Provenance and connectivity ownership

Every physical object carries a `Provenance`: who made it (`Author`: a person,
the autorouter, auto-placement, zone fill, the AI assistant, or an import),
whether it is locked, optionally why (`rationale`), and optionally the command
that made it (`tool`).

**A person's edit always outranks generated work.** `Provenance::is_regenerable`
(made by the autorouter, auto-placement or zone fill, and not locked) decides
which file an object is saved to. The guard in `apply` checks change sets
authored by those three: they may not delete what is locked, a person's or
imported, nor move or lock what is locked or a person's. The command-line
operations make the same test themselves: made by the autorouter and not
locked (`droppable`).

**What made an object is recorded, not read off its reason.** A command may
replace or remove what it made — a keepout applied again, the antenna redrawn
— and it knows its own by `Provenance::tool`, which names the command. A plane
replaces whatever zone on its layer was neither drawn by a person nor made by
`board zone add`. `rationale` is a text a person may rewrite; it is the
reason only, and says nothing about which command made the object.

`ConnectivityOwnership`, on netlist pins and nets, answers the separate question raised
by [the antenna](#the-antenna-that-is-not-in-the-netlist):

| Value | Meaning |
|-------|---------|
| `Auto` | The router is responsible for connecting this (the default) |
| `Manual` | The person has made this connection. Add nothing, remove nothing, and do not show it as unrouted |

The router passes over a pin marked `Manual`, and the DRC does not report it
as unconnected, nor is it counted or drawn as unrouted.

### Net roles

A net class stores an *answer* — "track width 0.4 mm" — and not the reason. A
`NetRole` stores the *fact*: this is a switching node, this is a
high-impedance sense line, this is RF. Roles are inferred from pin function
names in the symbols (`ANT`, `XC1`, `AIN6`), then from net names, then by
following series inductors from an RF net; a person can override any of them.
The evidence for a guess is computed but not kept.

Design rules are derived from roles; see [Design rules](#design-rules).

## Editing

### Proposals

In the window, nothing modifies a `Board` except through a `ChangeSet` value:

1. `diff` shows what it would add and remove;
2. `ChangeSet::accepting` keeps a chosen subset;
3. `apply` commits it and returns an `Undo`, which reverts it as a whole.

**One operation = one undo**, for a person's single track and for an
autorouter run alike; it is one change set, or two joined into one undo
(`Undo::followed_by`). Because both go through `apply`, the window's
protection check lives in one place: a change set authored by the autorouter,
auto-placement or zone fill is refused if it touches anything a person made or
locked. "Re-running the autorouter erased my tracks" is prevented by the type
and the check, not by each caller's care. The command-line operations
(`board …`, `circuit apply`) write to the board directly and are not undoable;
each checks author and lock itself.

In the window, autorouting and auto-placement arrive as a proposal — counts of
what it adds, then a per-item choice. The output of an automatic step is
sometimes nine parts good and one part bad; an all-or-nothing choice teaches
people to stop using it. The commands `board route` and `board autoplace`
accept theirs at once, and tidying and zone fill are applied directly.

### Locking

`locked` turns a track, via, zone or component — machine-made copper included
— into something the machine will not touch. Locked machine copper is saved
with the person's copper. In the window, locking and unlocking act on the
selected objects (`copperweft_edit::plan_lock`) and are a change set like any
other; from the command line, `board lock` and `board unlock` take the objects
by name, and `board unroute` leaves locked copper where it is. `board place` changes a
component's lock only when its position says `locked`: a position written
without it leaves the lock alone.

### Following

Dragging a component moves the tracks attached to its pads and the vias inside
them; dragging one segment of a track keeps its neighbours' directions and
moves what is joined to it. This geometry lives in `copperweft-edit` (`follow`)
and produces an ordinary change set. The track whose segment a person drags
becomes the person's; tracks that merely follow keep their author. `board place` takes the kept copper along in the same way: tracks and
vias placed by name, locked, or drawn by a person are reshaped to reach the
pads where they are after the move.

## Design rules

```
pin function names ─▶ NetRole ─▶ RolePolicy ─▶ RuleSet ─▶ DRC, autorouter
   (symbols)          a fact     role → class    derived
                                 and conditions
```

`RolePolicy` turns roles into net classes and conditional rules. Two stages are
needed because a class alone cannot say "keep the switching node 0.5 mm from
sense lines, but 0.2 mm between power nets is fine": a class clearance applies
to every pair the class is in, so writing 0.5 mm on the switching node widens
power-to-power as well. A condition can name the pair, and roles are the
vocabulary for naming it.

Generated rules are appended after the rules a person wrote, and earlier rules
win, so a hand-written exception is never overridden.

**What is saved is the input, not the answer.** `rules.json` holds the default
class dimensions, named net classes, the role policy, hand-written exceptions,
the fabrication limits and the net ties. The `RuleSet` is
rebuilt from them on load (`StoredRules::resolve`). Saving the derived rules
would allow a file whose policy was edited but whose old rules remain, and would
lose the reason behind each number.

The fabrication limits (`FabProfile`: minimum track, clearance, drill, annular
ring, edge clearance, hole spacing) are part of the project's `rules.json` and
are edited like the other rules: in the "Rules" tab, or with `board rules`. A
project that has not set them has the standard profile; limits that differ
from it are saved under the name "Custom" unless given a name of their own.
They are checked beside the rules, whatever a rule or a net class allows. A rule below the fab's minimum is not clamped; the
copper drawn to it is reported, as `fab_track_width` (a track narrower than
the minimum; a neck-down is allowed down to it) or `fab_clearance` (two nets
closer than the minimum). Two pads of one component with the same number are
one pin, and are never reported against each other; nor is drawn copper on
no net against the net-less copper it touches (a track begun on bare board
and the via dropped on it).

## Checks

**DRC** (`copperweft-drc`) runs continuously while drawing. It checks
clearance (with role-pair conditions), track width, via diameter, annular
ring, hole size, hole-to-hole spacing, vias drilled in a solder land, edge
clearance, keepouts and disallowed layers, and unconnected pins. Shapes are
indexed in an R-tree.

A via and a through-hole pad carry their hole into the checks, so the drill
size, the annular ring and the distance between two holes are measured on the
board itself — the distance between holes of one net too, since the web of
laminate between them breaks in the drill whatever they are connected to. **A
via drilled in a surface-mount land is an error** (`via_in_pad`), on its own
net as well: the hole draws the solder away from the joint. A land at least
twice the via's land in both directions is left out: that is the exposed pad
of a QFN, whose vias are how its heat reaches the planes.

Two nets that are joined on purpose are a net tie (`NetTie`), and **a net tie
has a place**. `NetTie::place` is a circle; the clearance check leaves out
what each net has inside it and holds the rest to the clearance like any two
nets, so a join meant at one point does not excuse a second touch elsewhere. A
tie without a place holds anywhere — the antenna's is one, since its two nets
meet along the shorting stub.

**ERC** (`copperweft-circuit`) runs only when asked. It needs symbols (pin
electrical types) to mean anything; run automatically on a half-built circuit
it would list only "undecided" and give a false sense of having checked. The
window disables the button until symbols exist and shows how many nets it could
not judge — hiding that number would let "ERC passed" be read as "everything was
checked". Its findings: conflicting outputs, conflicting power outputs,
connected no-connect pins, single-pin nets, nets with no driver, supply nets
with no source, and pins the symbol does not have.

The severity of each kind of ERC check, "ignore" included, is the person's and
is saved (`checks.json`), in a file separate from the design data so that
changing a setting does not show up as a design change. It is changed by
editing that file.

## Routing

By hand: tracks constrained to 45°, snapping, layer changes with vias. A
destination that cannot be reached in a straight line is reached with "straight,
then 45°". Hand routing does not push existing copper aside; DRC marks what
collides.

Autorouting (`copperweft-autoroute`, driven by `copperweft-app`'s `propose`)
routes what is left:

1. per net, take width, clearance and allowed layers from the rule set and
   priority from the role policy (an RF net stays on the top layer; a net with
   no role takes the width and clearance chosen in the window). The order is
   tightest layer restriction, then priority, then name;
2. build the obstacles: pads, every track and via already on the board,
   keepouts, the outline — not zone fills, which are refilled afterwards;
3. lead the pins out of what the grid cannot leave (in `propose`): the pins
   of a fine-pitch part get a short track straight out to a grid point, and
   **the balls of an area array get their way out drawn from the array
   itself** (below). Then every pin of a net with a plane that the plane has
   not reached gets a short track and a via beside it — for all such nets,
   before any signal is searched: a via beside the pad is the one thing a
   decoupling capacitor needs, and after the signals of a dense board the
   place for it is under somebody's track. In a fine-pitch row the via stands
   on the pin's own line, close to the pad, where its land is as far from the
   lines of the neighbouring pins as it can be; and the short track of a pin
   whose lane holds such vias is drawn on past them, so that it does not end
   in the pocket between two lands;
4. search a uniform grid with A* — eight directions, a via cost for changing
   layer, a preferred direction per layer. The grid has the signal layers of
   the board: the top, the bottom, and **every inner layer with no zone on
   it**. An inner layer with a zone is a plane: no track is laid on it, and it
   is reached only by dropping a pin to it with a via. A via goes through the
   whole board, so one via changes to any signal layer, at one via's cost, and
   needs room on every one of them;
5. resolve conflicts by negotiation (PathFinder): nets that overlap are ripped
   up and re-routed with the contested cells made more expensive. A search
   that has not improved on its best state for 50 iterations is stopped: it is
   trading the same few cells back and forth, and the nets left over are
   reported as not routed;
6. straighten the result.

`board route` tidies after each attempt (`tidy`): copper that joins nothing
is removed, tracks that meet end to end are merged, bends that need not be
there are taken out — and all three again, up to three times, until a pass
finds nothing: taking a bend out can leave a track end with nothing to hold.

A net is joined place by place, each to the nearest of what is joined
already. **When one place cannot be reached, what was joined is kept**: the
net is reported as not routed, the places left start a tree of their own if
they reach each other, and the copper of all of it is written out. One pin
walled in by its neighbours used to cost a supply every pin it has. For a net
with a plane and sixteen or more pins left without a via of their own, the
vias already standing in the plane are one place together
(`Terminal::joined`): each pin left over goes to the nearest of them instead
of into one tree across the board.

**Area arrays.** Under a ball grid array the places a via or a track fits
are fixed by the balls — a via in the middle of four balls, a track between
two rows of balls or two rows of vias — and they repeat at the ball pitch,
not at the grid's. Most of those channels hold no grid point, and the search
got a ball inside the array out only by dropping a via on the ball's own
land. So a footprint whose lands sit on one square lattice (at least four
rows and columns, a third of it filled) is led out before any grid is built
(`propose/array_exit.rs`): a ball of the outer row straight out on its own
layer; a ball one row in between two lands of the outer row; a ball further
in through a via in the middle of four balls (a dog-bone) and out on another
layer along its own column or row, between two rows of vias. A ball of a net
that has a plane gets the via alone, inside the fill of its plane (two
neighbouring balls of the net share one when the places around the second
are taken); where
the array has a place with no ball beside the ball (the open middle of a
memory, the rows left out of a processor's array) the via may stand there,
with a whole pitch around it. A supply ball that its plane does not reach —
the plane of a split layer ends short of some of the balls it feeds — and a
signal ball with no channel left are given a via beside them and nothing
more, and the search goes on from the via on whichever layer has a way. The
balls are taken from the outer row inwards, in each row the supply balls first (a via is all they can use);
every candidate is checked against the copper already there and the first
that fits is taken, so a channel on a layer goes to the outermost ball that
needs it and the balls further in move to the next layer. The search is
handed the end of each way out, one pitch outside the array. Roughly, the
top layer takes the two outer rows and every further signal layer one more
row; a ball with no way out is reported as not routed, and the board needs
another signal layer, a smaller via or a narrower track.

**No via in a land.** The router places no via on a surface-mount land
smaller than twice the via's land, its own net's included, nor under a
keepout that forbids vias; and a via it places keeps the fab's hole-to-hole
distance from the other holes of its net (other nets' holes are kept away by
the clearance of their lands). A pad at the centre of a part is dropped to
its plane through a via in the pad only when the pad is large enough to take
one; a narrower one is led out past its end.

`CW_ROUTE_WHY=1` prints why each net that failed did, `CW_ROUTE_PROGRESS=1`
prints each round and each tidying as it ends, and `CW_ROUTE_TRACE=1` prints
the contested cells of every iteration and where the last ones are.

In the window the result is a proposal. The benchmark (four layers, 100 nets,
`crates/copperweft-autoroute/tests/benchmark.rs`) is routed completely, with no
contested cells left.

## Placement

`copperweft-place` minimises half-perimeter wire length (HPWL), the usual lower
bound on routed length that can be measured without routing:

1. **attract** each part towards the centroid of what it connects to;
2. **spread** overlaps apart and bring everything inside the board;
3. **anneal** — moves, swaps and rotations, accepting some that make things
   worse — to leave the local minimum steps 1 and 2 fell into;
4. **repair** remaining overlaps: spread once more, then settle what is left
   by a method that always ends;
5. **polish** — shorten the wires the repair stretched, without allowing
   overlap.

**Overlap is a matter of one face of the board.** A component on the back
lies under the ones on the front — a coin-cell holder under the circuit it
powers — so the placer, the placement check (`overlapping`, and "piled at the
same point" as the mark of unplaced) and the spread before routing
(`board spread`) each compare only what stands on the same face. A component
with pins through the board stands on both: for the check, the spread and the
placer it takes up its pins on the far face, each by itself, and the board
between them is free.

Locked parts are not candidates for moving at all; that is structural, not a
check afterwards. The annealer uses its own seeded generator, so the same input
gives the same placement.

In the window ("Auto" tab → "Place the rest") and at the command line
(`board autoplace`) the placer is given **only the components that are not
placed yet** — those still piled on one another and those waiting outside the
outline. The board does not record whether a component on it was put there by
a person, so everything on the board is treated as a person's: it is an
obstacle and the other end of a net, never a candidate. In the window the
result is a proposal like the autorouter's: a list of moves to look at, untick
and accept, undone in one step; the command accepts it at once. A component that overhangs the outline on purpose (an edge
connector) counts as not placed; lock it to keep it where it is.

**The board is its outline, not the rectangle around it.** The placement check
asks the outline whether a component is on the board, and auto-placement is
handed what the outline cuts away from its bounding rectangle as areas to stay
out of (`autoplace::outside_outline`). The antenna, `board spread` and the
extent of a plane work from the rectangle; a plane is cut to the outline when
it is filled.

## Zones

A zone is a polygon on one or more layers for a net: a person draws it, or
`board plane` or `board zone add` makes it. Filling it (`copperweft-zone`)
subtracts clearances around other copper, adds thermal relief at pads, drops
slivers below the minimum width and removes islands.

The fill is machine output. It is redone after each board command, before
fabrication output, and in the window on accepting a proposal, changing a
zone's net, removing a keepout, changing the layer count or pressing "Refill
zones" — not after each edit by hand. It is still saved with the zone, so that
a project read back is the board that was written.

**Zone priority is honoured by the fill.** Where zones of different nets
overlap, the higher priority is filled and the other stays clear of its
outline: a pour drawn inside a plane is an island in it, not a short. In the
window the zone tool has a net chooser, so a zone is drawn on a net — any net,
not only ground — and a zone drawn over a zone of another net is given the
priority above it.

Keepouts are region objects with a layer scope and a list of what they forbid;
the router, zone fill, auto-placement and the DRC honour them. The window's
keepout tool draws them, and `board keepout` gives the command line the same.
A keepout made by the command carries its mark (`Provenance::tool`) and a
name: applying one of the same name replaces it, `board keepout remove` takes
away only those, and a keepout a person drew or the antenna's is listed and
never touched. The reply names what the keepout runs into —
`components_inside`, and `pads_cut_off` (pads no track can reach, which is
nearly always a keepout put in the wrong place).

## Project format

A project is a directory of JSON files, readable in a diff:

```
myboard.cwft/
├── project.json           format version, outline, origin, stackup, ID counters, digest of each file
├── netlist.json           connections, with roles
├── schematic.json         where each symbol sits on the schematic (no wires)
├── symbols.json           symbols used by the checks (pin electrical types)
├── placement.json         components; footprints by reference
├── library.json           footprints this board uses, with digests
├── library/               a copy of each footprint as it was when resolved
├── routing.locked.json    tracks and vias a person drew or locked
├── routing.auto.json      autorouter output (may be thrown away and regenerated)
├── zones.locked.json      zone shapes a person drew
├── zones.auto.json        generated zones
├── keepouts.json
├── rules.json             class dimensions, role policy, hand-written exceptions, fab limits, net ties
├── checks.json            check settings (ERC severities)
├── workflow.json          page last shown, and the log of instructions and replies (not part of the design; no digest)
└── revision.json          write counter and who wrote last (no digest)
```

- **Reading back gives the same board.** IDs and their allocation counters,
  provenance, connectivity ownership and zone fills all return; writing a
  second time produces identical bytes. IDs are saved because undo refers to
  them, and counters because a recycled ID would collide with one that undo
  brings back.
- **`locked` / `auto` are separate files.** "Keep my routing and ground, redo
  the rest" becomes: discard `auto`, hand `locked` to the router as obstacles
  and connection points, run again. Which file an object goes to is decided by
  `Provenance::is_regenerable`, so there is no extra state to keep in step.
- **Footprints are held by reference**, plus a copy and a digest. A bare
  reference would let a library update silently change what an old board
  means; with the copy, loading always gives the same shape. When a project
  is opened, each copy is compared with the part library's footprint of the
  same name, and the ones that differ are named (in the window's status line
  and as `footprints_differ_from_library` in `status`). Nothing is updated by
  itself.
- **One format, version 1.** A project that states any other version is
  refused: reading it would silently drop settings this build does not know.
- **Which files must be there is fixed.** `project.json` (with the stackup),
  `netlist.json`, `placement.json`, `library.json`, `routing.locked.json`,
  `zones.locked.json`, `keepouts.json`, `rules.json` and `checks.json` are
  required. `routing.auto.json` and `zones.auto.json` may be absent — deleting
  them is how the machine's work is discarded — and `symbols.json` and
  `schematic.json` are written only when they have contents.
- **A file whose digest does not match is refused by name**, and so is a
  design file with no digest recorded in `project.json`. `project.json`
  itself, `workflow.json` and `revision.json` are not covered; a broken one of
  the last two is read as empty.
- **One serialiser.** Everything is JSON so that the round-trip guarantee has
  one place to hold.
- **This format is the only way to open a design.** No board is imported
  from Gerber: Gerber is a list of drawing commands with no connectivity, and
  opening it would mean guessing nets every time. The Gerber and Excellon
  readers in `copperweft-fab` read only what its own writers produce
  ([Fabrication output](#fabrication-output)).

Because another process may be writing (the AI assistant, or a person at a
terminal), every tool read and every save holds a pen — a directory
`<project>.pen` beside the project, taken over if its holder died — and each
write bumps `revision.json`; a tool refuses to write if the revision changed
since it read.

## Parts and KiCad

The part library sits next to the project as `library/`, **in KiCad's own
formats** (`symbols/*.kicad_sym`, `footprints.pretty/*.kicad_mod`) plus a
ledger, `parts.json`. For each part the ledger records where it came from
(downloaded, or drawn from datasheet dimensions) and the datasheet evidence.
`lib verify` reports pins and pads that do not match each other, a part with
no datasheet URL, an authored part with no evidence, and anything in the
footprint file the model cannot represent.

Symbols are read as facts, not pictures: pad number ↔ function name, and each
pin's electrical type. Those feed role inference and ERC.

Footprints that cannot be downloaded are generated from dimensions
(`copperweft_library::generate`, through `lib author-footprint`; `lib
author-symbol` builds a symbol from a pin table).
Footprint features the model cannot represent (slotted holes, split custom
shapes, per-pad zone connection, special pad attributes) are returned as
`Unsupported` and shown by `lib import-footprint` (`not_read`), `lib verify`
and `lib put-part`.

## Fabrication output

`copperweft-fab` writes Gerber X2, Excellon, the Gerber
job file, pick-and-place and BOM: fifteen files for a four-layer board with
parts on the top only (parts on the bottom add `PnP_bottom.txt`). There is
one copper file per layer of the board's stackup (`copper_top_l1.gbr`,
`copper_inner_l2.gbr`, …, `copper_bottom_l<n>.gbr`), and the job file carries
the same stackup.

Every file of the set is written in one coordinate system: millimetres measured
from the board's origin (the centre of the outline by default; the model's own
origin or an auxiliary point if the project says so), +x right and +y up as seen
from the top, with nothing mirrored for the bottom side. A component's X/Y in
the pick-and-place file therefore lies on its own pads in the Gerbers and on its
holes in the drill file, wherever the outline was drawn.

The writers are verified by reading back. The Gerber and Excellon readers exist
for that: write a board, read the result, and compare the geometry — and what
it connects — with the board that was written. They are written for what the
writers produce (millimetres, the 3.4 and 3.3 coordinate formats, circular
apertures, straight segments, regions, the X2 file function). Both
readers answer `Unsupported`, naming the command, to anything the writers do
not produce: another coordinate format or unit, an aperture macro, an arc,
step-and-repeat, an Excellon header in inches.

A via that does not go through the whole board is drilled in a file of its own
span, `drill_<from>_<to>.xln`, beside the through file `drill_1_<n>.xln`.

**There is one way out to the board house**, for the window's "Fabrication
files" button and for the `fab` command (`write_fab_files`). The zones are
refilled first, so that the check is of the copper that would be written. A
board with no outline is refused, and the files wait for these errors:
copper of two nets closer than the required clearance (a short included),
copper in a keepout, copper closer to the board edge than the fab's edge
clearance, and a track or a gap below the fab's minimum
(`board_tools::FAB_STOPPERS`) — each is a board that comes back not
working, or not as drawn. Unrouted connections do not stop the output.

## The window

### Rendering

`copperweft-render` turns a board into a `Scene`: a list of screen-space
strokes, filled triangles, discs and thin lines, plus the positions of text
labels. What is drawn, in what order, colour and width, is decided there and is
tested without a window. `copperweft-app` passes the scene to egui's painter.

Decisions that matter: shapes outside the view are not emitted; a line too thin
to see is widened to one pixel (a 0.09 mm track that vanishes when zoomed out
reads as "no track"); the layer being edited is drawn last.

### The 3D preview

The "3D" tab shows the board as the object that comes back from the fab. The
layout page draws copper layer by layer in an editor's colours; it cannot show
where the mask opens, whether a designator is printed across a pad, or what
the bottom looks like turned over.

`copperweft-solid` builds it in two steps, each tested without a window:

1. **Board → model**: a list of coloured triangles, in millimetres. Each face
   of the board is cut into four sets — mask over laminate, mask over copper,
   bare laminate, bare copper — with boolean operations, and all four are laid
   at the same height. They are a partition, so nothing is left to a depth
   buffer to decide between two nearly coincident sheets. **The shapes are the
   fab's**: copper is collected the way the copper Gerbers are, the openings
   are the pads grown by the export's mask expansion, and the legend is the
   silkscreen layer the export writes, clipped by the openings as a fab clips
   it. A preview that drew its own idea of the mask could look right while the
   files were wrong. Inner layers are not built.
2. **Model → picture**: a depth-buffered rasteriser **on the CPU**. The window
   can be driven without a display, and every frame can be turned into an
   image with no GPU; a view drawn by the GPU would be a hole in each of those
   pictures. Both sides of every triangle are drawn, the light travels with
   the camera (the board is turned over to look at its bottom), and the rows
   are shared out between threads. The board of `examples/nrf54l15-flash-ifa`
   is about sixty thousand triangles with every body guessed and about eighty
   thousand with KiCad's models, and a picture of it takes about 25 ms.

**A part is drawn from the 3D model its footprint refers to.** A footprint
holds references to model files (`Footprint::models`), the way a KiCad
footprint does in `(model "path" (offset …) (scale …) (rotate …))`: the path
as the library wrote it, and how the model sits on the footprint. The
reference is read from and written to `.kicad_mod`, saved with the project's
copy of the footprint, and given to `lib author-footprint` beside the
dimensions (`"models": [{"path": "…"}]`). **The model itself is not copied**:
it stays in the library it belongs to, which for KiCad's own is three
gigabytes under a licence of its own.

- **Finding the file.** `${KICADn_3DMODEL_DIR}` of any `n` stands for where
  KiCad's models are on this machine (the environment variable if it is set,
  otherwise the place an installed KiCad puts them), `${KIPRJMOD}` and a
  relative path for the project's directory. Whatever the reference ends in,
  the STEP file of that name is read: older libraries name the `.wrl`, and
  KiCad ships the `.step` beside it (since KiCad 9, only the `.step`).
- **Reading it.** A STEP model is solids — faces that are pieces of planes,
  cylinders, cones, spheres, tori and spline surfaces, bounded by lines, arcs
  and spline curves — not triangles. `copperweft-solid::step` cuts each face
  into triangles itself: the loops of a face are carried onto the surface's
  own two coordinates and unrolled there, the flat shape is cut into strips
  narrow enough to follow the surface, and the corners are carried back. The
  colours come from the file; parts assembled from other parts are put
  together. All 7245 models KiCad 10 ships are read, the largest (a 1295-ball
  BGA) in about two seconds; a file is read once a session. A face on a kind
  of surface the reader does not know is drawn flat between its edges rather
  than left out.
- **Seating it.** Stretched, turned about x, y and z, and moved, in the order
  and the directions of KiCad's 3D viewer (a positive angle is clockwise seen
  from the tip of the axis), then placed with the component: a footprint
  taken from a KiCad library sits here as it does there.

**Without the file, the body is guessed.** A footprint drawn up from a
datasheet may name no model, and a reference is a path into a library that
may not be on the machine the project is opened on. Such a component gets
blocks derived from its pads, the letters of its reference designator and its
footprint's name (a chip between two metal ends, a leadless package over its
pads, a leaded one between its rows of pads, a header with pins through the
board), and copper-only footprints (test pads, edge contacts) get none. The
window says beside the picture which of the two it is showing, and
`board png3d` lists the references it could not show, with the reason.
`copperweft_solid::build(board, None)` is the board from the design alone
(every body guessed, the same on every machine); `build(board, Some(shapes))`
is the one that reads model files.

The preview is the window's, not the design's: it is not a page, nothing is
edited in it, and it is not saved. The model is rebuilt when the board changes
and the picture when the model, the camera or the size of the canvas does;
while the camera moves it is drawn with one sample per pixel and smoothed once
it rests. `board png3d` writes the same view from the command line.

### Interaction

`copperweft-view` holds the camera, picking, snapping, selection and the tool
state machine (`Editor`). A person's click becomes a change set through the
same `apply` as everything else.

`copperweft-app` is the window and everything the window and the commands
share. Its canvas turns mouse and keyboard events into `Editor` calls and
hands the scene to the painter; what gets selected, where things snap and what
is drawn in which colour and order are decided below it, in `copperweft-view`
and `copperweft-render`. Beside the window it holds the operations on a
design, each called by a button and by a command alike: applying a circuit,
placing by name and auto-placement (`autoplace`), routing orchestration
(`propose`) and tidying (`tidy`), zones, keepouts and net ties, drawing the
antenna, and the fabrication export — and the command line (`cli`), `fetch`
and the AI bar.

The window can also be driven without a display: tests feed raw input events and
write each frame to `target/shots/` as an image, with no GPU and no window.

### Two pages, one design

The window has a schematic page and a layout page. They are two views of one
netlist, so there is nothing to synchronise and no gate between them:

- the schematic stores only where symbols sit; its wires and labels are derived
  from the netlist every time (`copperweft_circuit::derive`), so the drawing
  cannot disagree with the circuit;
- a selected component is selected on both pages; there is one undo history;
- changing the circuit leaves visible work on the board — new components line
  up outside the outline, and only machine-made tracks of the changed nets are
  discarded. The layout page's top bar counts what is unplaced and what is
  unrouted, and `status` reports both (`board_left`). The tabs themselves carry no counts: text that
  came and went beside them moved the 3D tab about.

There is no "approve the schematic" step. How finished a design is is stated by
the checks and by the work left, not by a flag someone has to maintain.

### Text and languages

The window speaks English, Japanese, Simplified Chinese, Korean, Spanish,
French, German and Brazilian Portuguese. It starts in the first of the
operating system's preferred languages that it has (`COPPERWEFT_LANG=ja`
overrides this), falls back to English, and can be switched from the top bar.
The choice is not saved.

- **English is the source, and the key.** Code writes
  `tr!("Deleted {count} tracks", count = n)`; a catalogue maps that sentence to
  its translation, and a sentence with no entry is shown in English. There are
  no message IDs to invent or keep in step.
- **One catalogue per language**, as plain Rust tables under
  `copperweft-i18n/src/locales/`, split by the part of the program they serve.
  Nothing is loaded at run time.
- **Tests hold the catalogues to the code.** They read the workspace's source:
  every sentence must be in every catalogue, no catalogue may keep a sentence
  the code dropped, and placeholders must match.
- **Only what a person reads in the window is translated.** The command-line
  tools, their JSON, error types' messages, the guide given to the AI and
  everything written to a design file stay in English, so that a design and a
  script mean the same on every machine. The log in `workflow.json` holds what
  the person and the assistant wrote as they wrote it, and the window's own
  notes (stopped, reverted, failed) as a kind that is worded when shown. Code does
  not recognise a sentence: what must be recognised is a flag or a type.
- **Fonts follow the language.** Chinese, Japanese and Korean text is set in
  the system's font for that script, placed first so that Latin letters and
  digits on the same line share its metrics; the other scripts are loaded
  behind it.

The translations other than Japanese were made by machine and have not been
reviewed by native speakers.

## Working with an AI assistant

The window does not contain an AI. It starts one as a separate process (by
default the local `claude` command; `COPPERWEFT_AI_COMMAND` replaces it) and
gives it the request on standard input. The default command also gets the
guide in `docs/AI_DESIGN.md` as its system prompt; a replacement reads it with
`copperweft-app guide`.

**What the assistant is doing is shown while it does it.** A run takes
minutes; with only a clock to look at, an assistant reading a datasheet and
one going round in circles look the same, and there is nothing to decide
"stop it" on. `claude` is asked for its output as a stream of events
(`--output-format stream-json`), read a line at a time: what it says, each
command it runs, each file it reads or writes, each search, and each tool
that failed become the steps of the run, listed in the log under the canvas,
newest first, with the time since it was asked. The list can be folded down
to its newest step, and opened again under the reply once the run is over
(the steps of the last run are kept in the window, not in the project). A
replacement command prints plain text: each line is a step, and everything
printed is the reply.

**The assistant is told what it was started with.** The default command
allows it this program, files under the project's folder, and reading the
web; nothing asks the person for more during a run, so anything else is
refused. An assistant that does not know this tries `ls`, `mkdir` and `curl`
and loses a turn to each refusal, so the request states the limits outright
(a replacement command, which has its own, is told nothing). The guide does
not point at files outside the project's folder, such as this repository's
examples: they cannot be read from there.

**`fetch` is the one way to an arbitrary file on the web**: `copperweft-app
fetch <https URL> <folder>` downloads one file over https into a folder under
the one it is run in, and unpacks it there if it is a `.zip` — what
manufacturers publish reference layouts as. (KiCad symbol and footprint files
can also be given to `lib import-symbols` and `lib import-footprint` by https
URL.) A shell would do the same and anything else
besides; this does only that. The unpacker is the program's own
(`fetch.rs`: stored and deflated entries, sizes and checksums verified, names
that climb out of the folder left in the archive, an archive that declares
more than 400 MB or 5000 files refused whole). The check that a download
stays under the folder the command is run in follows the part of the path
that exists to where it really is, so a link inside the folder that points
out of it is refused.

**What a person can do to a board in the window, the tools can do too.** An
assistant has only the commands, so anything the window alone offered would be
a board it could not finish. The commands therefore cover the fabrication
files (`fab <folder>`, with the button's refusals), zones of any shape
(`board zone add` and its listing and removal), keepouts (`board keepout`),
a join of two nets that the check accepts (`board tie`), an outline of any
shape (`board outline <outline.json>`), keeping a good track through a
re-route (`board lock`), and where each violation is (`at`, `layer` and
`items` in `board check`).

**The guide is what is needed for every request; the rest is read when it
is needed.** The guide goes to the assistant whole each time, so it keeps to
the rules, the steps, the table of commands and the files every design writes
(circuit, rules, placement). The descriptions of the files of five commands
are in `docs/ai/`, printed by `copperweft-app guide <topic>`. A test holds
the two together: every topic the guide names exists, and every topic is
named.

The assistant changes the design with the command-line tools:

```sh
copperweft-app lib [--library DIR] <command…>            # the part library
copperweft-app do <project.cwft> [--library DIR] <command…>   # the design
```

- **Same door for everyone.** Each command calls the same operation as the
  window. There is no back door for the AI, so a person can reproduce at a
  terminal anything the AI did.
- **One command opens, changes and saves.** No state is carried between
  commands. The reply is one JSON object.
- **One writer at a time.** While the assistant works, the window locks
  editing. The person can look, write the next instruction, or stop it. The
  window reloads after each command, so progress is visible and a bad run can
  be stopped early.
- **Reversible.** The window saves and takes a backup before starting the
  assistant; "Revert to before asking" returns to it.

## Known limits

- Hand routing does not push existing copper aside, and bend points of a drawn
  track cannot be dragged afterwards.
- The autorouter has no global routing stage. The balls of an area array are
  led out along straight channels, one ring of balls a layer after the two the
  top takes; it does not weave two tracks through one channel, lead a ball out
  towards the centre of the array, or handle a staggered or mixed-pitch array
  (those are routed like any other part, and will not get out). Every via goes
  through the board, so an array whose balls leave no room for a through via
  between them (0.5 mm pitch and below, in practice) cannot be led out at all.
  It routes signals on the top, the bottom and the inner layers that carry no
  zone; it does not route across a plane. A fine-pitch supply pin with signals
  on both neighbouring pins can be left without a via to its plane. Nets are
  searched group by group, a group being the nets of one track width; a group
  that comes later finds the pads of small parts walled in by the tracks of
  the groups before it, so on a dense board the supplies are best drawn at the
  width of the signals and left to the planes for their current. A plane
  made by `board zone <net> <layers>` keeps 0.2 mm from other nets' copper,
  which under an array of 0.65 mm pitch joins the clearance holes of
  neighbouring vias and cuts a supply via off its plane; there the plane has to
  be added with `board zone add` and the clearance of the rules. Routing and
  tidying a 75-part six-layer board (`examples/loop-logger`) takes about ten
  seconds, and an 82-part one with a 35-line memory bus on four signal layers
  (`examples/pattern-player`) two to three minutes, measured with a release
  build on a recent laptop. A board the size of a phone's
  (`examples/a64-handset`: 183 parts, a 396-ball processor at 0.65 mm, eight
  layers) takes half an hour, most of it tidying, and is left with a handful
  of its 931 connections open — single pins walled in by their neighbours'
  tracks, which the search does not move out of the way for.
- The checks take copper that touches for connected, contact at an edge alone
  included. Tidying guards against trimming a joint down to such a contact, and
  the tests read the fabrication files back as plain shapes, which is stricter;
  the checks themselves are not.
- Every via the program places goes through the whole board. Blind and buried
  vias are kept if a design has them, and drilled in files of their own span,
  but cannot be drawn.
- Changing the number of layers resets the dielectrics to the standard build;
  their thickness and material cannot be edited in the window.
- Differential pairs, length matching and impedance-controlled widths are not
  implemented. `board lengths` measures what came out — the length of each
  net, the spread over a bus, the skew of each `_P` / `_N` pair — and nothing
  acts on it: the two halves of a pair are routed as two nets that know
  nothing of each other.
- The inverted-F antenna is drawn from dimensions; resonance and matching are
  not computed.
- Schematic wires are derived, so their path cannot be chosen; a signal net
  with two or three pins inside one frame becomes a wire when its pins can be
  reached, power and ground get a symbol on each pin, and every other net a
  label.
- ERC is the only circuit check. There is no power budget, absolute maximum
  rating or simulation check.
- Loading a design the AI assistant changed starts a new undo history.
- The 3D preview draws a part from the STEP model its footprint refers to.
  The model files are not kept with the project: on a machine without the
  library, and for a footprint that names no model, the body is guessed from
  the pads, with a typical height — check which it is before judging
  clearance under an enclosure or between tall parts. Only STEP is read (not
  VRML, and not compressed `.stpZ`); a model cannot be chosen or moved in the
  window, only in the footprint. Its colours are fixed
  (green mask, white legend). Inner layers are not shown, nothing can be
  selected in it, and the model cannot be exported (no STEP or glTF).

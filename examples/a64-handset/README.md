# A64 handset: a board the size of a phone's

The main board of a handset around an application processor, written to find
out **what a board of this size asks of Copperweft**. It is a test fixture, not
a design to manufacture: the five large parts are real and their pins are taken
from their datasheets, but the circuit around them is this project's own,
nobody has built it, and [it does not route completely yet](#what-is-left).

## What it is

| Block | What is in it |
|---|---|
| Processor | Allwinner A64, 396 balls at 0.65 mm (FBGA, 15 × 15 mm), 24 MHz and 32.768 kHz crystals, 52 parts with its decoupling |
| Memory | two 4 Gb DDR3L memories (96 balls at 0.8 mm) on the 32-bit bus, the address and control lines going to both |
| Storage | a 16 GB eMMC (153 balls at 0.5 mm) on four data lines, a microSD socket |
| Power | X-Powers AXP803 (QFN-68 at 0.4 mm): five buck converters with their inductors, eleven LDO outputs, the charger and the battery path |
| Modem | Quectel EG25-G LTE module (LGA, 132 lands), SIM socket, three antenna connectors |
| Connectors | USB Type-C, battery, display (MIPI DSI and touch, 30-way), camera (24-way), wireless module and spare lines (30-way), audio (16-way), serial console |

183 parts and 245 nets (1151 connected pins) on an
86 × 124 mm board of eight layers. 126 of the parts are capacitors.

| Layer | What is on it |
|---|---|
| L1, L3, L4, L6, L7, L8 | signals |
| L2 | ground, whole |
| L5 | the supplies, each a rectangle under what it feeds: VCC_DRAM, VDD_CPUX, VDD_SYS, the regulator's input rail, +3V3, VBAT (`zones/`) |

Rules (`rules.json`): 0.09 mm track and clearance, a via of 0.33 mm with a
0.2 mm hole, every one through the board. That is what fits between the balls
of the processor: a via in the middle of four balls and one track between two
vias.

## The parts

| Part | Where its pins come from |
|---|---|
| A64 | Allwinner, *A64 Datasheet* V1.1: pin map p. 62, package p. 63 |
| W634GU6NB | Winbond DDR3L datasheet: ball map and package |
| EMMC16G-MW28 | Kingston eMMC datasheet: ball map p. 13, package p. 11 |
| AXP803 | X-Powers datasheet: pin map p. 12, package p. 87 |
| EG25-G | Quectel, *EG25-G Hardware Design* V1.4: pin assignment p. 21, footprint p. 90 |

`pins/*.json` holds each table with its source, revision and pages, and
`make-inputs.py` turns them into footprints, symbols and library parts. Where a
datasheet gives no land pattern the land is the size of the package's own pad
(each part's `evidence` says so). Everything else — the passives, the crystals,
the inductors, the connectors — is a generic part written for this example.

**The circuit is not copied from any board.** Which regulator feeds which rail,
which port carries which interface and the pin order of every connector were
chosen here, from the datasheets. What that leaves unverified:

- the processor's ZQ resistor is taken as 240 Ω, and its boot-select pins are
  left open: neither is in the datasheet;
- the LDO inputs are all on the regulator's system rail, and `DC5SET` on ground;
- the eMMC is on four data lines, so that its other four need no way out of a
  0.5 mm array; two of its balls with no connection carry a net through, as its
  datasheet allows;
- the supplies are drawn at the width of the signals. What carries current is
  on the planes of L5, and no track here is sized for it;
- no pair is routed as a pair and no bus is matched in length:
  the program does neither yet. `board lengths DDR_` says how far apart the
  memory lines came out.

## Build it

```sh
cargo build --release -p copperweft-app
sh examples/a64-handset/build.sh /tmp/handset/handset.cwft
cargo run --release -p copperweft-app -- /tmp/handset/handset.cwft
```

`build.sh` lists every command in order: apply the circuit, set the outline,
the eight layers and the rules, place the parts, add the planes, route.
Nothing is routed by hand. To change the circuit or the placement, edit
`make-inputs.py` and run it (`python3 examples/a64-handset/make-inputs.py`),
then `build-library.sh` if a part changed.

## What comes out

Measured with a release build on a recent laptop, `board route 2` as
`build.sh` runs it with `CW_ROUNDS=2`:

| | |
|---|---|
| Connections to route | 931 |
| Routed | 925 |
| Left open | 6, on 6 nets |
| Clearance, hole and land errors | 0 |
| Tracks / vias | 1653 / 1280, every via through the board |
| Time | 30 minutes: 6 for the first round of routing, most of the rest tidying |

The first round routes 922 of the 931; the two passes after it add three more.

## What is left

**Six balls of the processor have no way out.** Each of the six open
connections ends on a ball of the A64 — `DDR_CAS`, `HVCC`, `VCC_CSI`,
`MODEM_CTS`, `MODEM_STATUS` and one ground ball — that the tracks and vias of
its neighbours closed in before its turn came. The router gives the balls
their exits by geometry and then searches net by net; it does not push a
neighbour's via aside to open a channel, which is what a person does here. A
person finishes these six by hand in the window; the board is not complete
without that.

**Nothing is matched in length.** `board lengths` reports what was laid, and
nothing acts on it:

| | Shortest | Longest |
|---|---|---|
| `DDR_DQ0`–`7` | 16.9 mm | 21.4 mm |
| `DDR_DQ8`–`15` | 22.8 mm | 39.9 mm |
| `DDR_DQ16`–`23` | 24.0 mm | 31.2 mm |
| `DDR_DQ24`–`31` | 25.4 mm | 35.6 mm |
| `DDR_A0`–`14` | 24.7 mm | 45.4 mm |

The two halves of a pair are routed as two unrelated nets: the clock pair
differs by 4.7 mm, the four strobe pairs by 0.02 to 5.5 mm, the two USB pairs
by 5.6 and 6.5 mm. A DDR3 byte lane wants its lines within about a millimetre
of each other and a pair within a fraction of one. **This memory bus would
not run at speed**; the board shows that the system holds a design of this
size, not that the design works.

**It takes eight layers.** The same processor with the same memory is laid
out by hand on six: Olimex's A64-OLinuXino, a larger board with more on it,
is six layers with about 1130 through vias, tracks down to about 0.11 mm and
vias of 0.33 mm with a 0.2 mm hole (counted from its published files; nothing
else of it is used here). This board uses the same via and 0.09 mm tracks and
needs two more signal layers to get to six open connections. (On six layers
an earlier state of the router left about sixty; six layers have not been
tried again since.)

**Supplies are drawn as thin as signals.** The rules give the supply nets
0.09 mm so that they are searched together with the signals (a group searched
later finds small pads already closed in). The current is carried by the
planes and each pad has its via beside it, but the short stub from a pad to
its via is narrower than a person would draw it.

**Half an hour a build**, where the 51-part example takes a few minutes. The
second tidying pass takes seven minutes to change five tracks.

## What is checked

`crates/copperweft-app/src/tests/a64_handset.rs`: the committed library is what
the tables build and every pin has its pad; the circuit applies with no ERC
error; before routing, no part overlaps another and nothing but the open
connections is wrong. By hand (it takes half an hour), that routing leaves no
more open than it does today and lays nothing closer than the rules allow:

```sh
CW_ROUTE_PROGRESS=1 cargo test -p copperweft-app --release a64_handset -- --ignored --nocapture
```

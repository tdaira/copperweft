# nRF54L15 with flash and a printed antenna: the complete example

A small radio board built from commands alone, from an empty project to
0 unrouted and 0 DRC errors. **It is an example and a test fixture, not a
design to manufacture**: what is checked is what the program can check (ERC,
DRC, the fabrication files read back), and nothing about the radio is computed
(see [The antenna](#the-antenna)).

## What it is

A Bluetooth LE module on a 30 × 30 mm four-layer board.

| Block | What is in it |
|---|---|
| SoC | an nRF54L15 in QFN48 (0.4 mm pitch) |
| Power | the SoC's decoupling capacitors, the 4.7 µH inductor of its regulator, a ferrite bead, two test pads (VDD, GND) |
| Clock | a 32 MHz crystal and a 32.768 kHz crystal |
| RF | a matching network of three inductors and three capacitors in a straight line from the ANT pin, and a printed inverted-F antenna |
| Flash | an MX25R512F SPI flash memory with its decoupling capacitor and pull-up |
| Debug | six pads for a clip that grips the edge of the board (SWD), with a 1 kΩ resistor and a 3.9 pF capacitor |

28 parts and 24 nets. Layer 2 is a GND plane and layer 3 a VDD plane; the top
and the bottom are filled with GND.

## The antenna

`antenna.json` draws an inverted-F antenna along the left edge: one straight
element parallel to the edge of the GND, shorted to it at one end, fed just
inside the short, open at the far end. The file holds the dimensions, and its
`source` says where the shape comes from (TI DN007, Infineon AN91445, NXP
AN2731) and that the dimensions lie within the range of the straight
inverted-F antennas in those documents.

**The dimensions have not been tuned for this board.** Copperweft draws the
shape and computes neither resonance nor matching, so the antenna and the
values of the matching network have to be checked on real hardware before
anything is built from this.

## Build it

```sh
cargo build --release -p copperweft-app
sh examples/nrf54l15-flash-ifa/build.sh /tmp/ble/ble.cwft
cargo run --release -p copperweft-app -- /tmp/ble/ble.cwft
```

`build.sh` lists every command in order: apply the circuit, set the outline
and the rules, place the parts, clear the space in front of the SoC's pins,
draw the antenna, pour the planes, connect by name the tracks whose path
carries meaning (the RF line through the matching network, and three ground
connections), then autoroute the rest. It ends with 0 unrouted and 0 DRC
errors.

## What is checked

`crates/copperweft-app/src/tests/example_library.rs` and `example_board.rs`:

- the library is what its dimension tables build, every pin has its pad, and
  every part has a datasheet link;
- built up through outline, placement, antenna and zones, the only errors left
  are the connections not made yet;
- routed (ignored by default; run with
  `cargo test -p copperweft-app --release example_board::the_example_routes_completely -- --ignored`):
  0 unrouted and 0 DRC errors, and the fabrication files read back as plain
  shapes have no opens and no shorts.

## The files

| File | What it is |
|---|---|
| `circuit.json` | the circuit: parts, values, nets and their roles, with the reason for each part in `why` |
| `rules.json` | the design rules |
| `placement.json` | where each part sits, with the reason in `why` |
| `antenna.json` | the antenna's dimensions and their source |
| `build.sh` | builds the project from the files above |
| `library/` | the part library, in KiCad's formats, with `parts.json` |
| `library-src/` | the dimension tables, pin tables and part records the library is built from; each part's `evidence` says where in which datasheet it was taken from |
| `build-library.sh` | rebuilds `library/` from `library-src/` |

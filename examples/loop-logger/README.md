# Loop logger: the fixture for boards of more than four layers

A circuit written for this project, to check that Copperweft routes a board
correctly when it has more layers than four. **It is a test fixture, not a
design to manufacture**: the circuit is a plausible one, but nobody has built
it, and its parts are generic (see [The parts](#the-parts)).

## What it is

A module for a control cabinet that measures four 4-20 mA current loops and
answers on an RS-485 field bus. There is no radio on it.

| Block | What is in it |
|---|---|
| Supply | 24 V in through a fuse and a reverse-polarity diode, a step-down regulator to 5 V, a linear regulator to 3.3 V, and a quiet 3.3 V rail for the converter behind a ferrite bead |
| Controller | a 48-pin LQFP microcontroller (0.5 mm pitch), an 8 MHz crystal, a debug header, an I2C memory for the calibration |
| Measurement | a four-channel 12-bit SPI converter with a 2.5 V shunt reference |
| Inputs | per loop: a 120 Ω shunt, and a 1 kΩ / 100 nF filter in front of the converter |
| Bus | a half-duplex RS-485 transceiver with termination and bias resistors |
| Outputs | two alarm outputs that switch a load to 0 V |
| Lamps | supply, running, fault |

75 parts and 48 nets on a 64 × 46 mm board. Five through-hole connectors (22
holes) sit on three edges: every one of their pads is on every layer, which is
what a board with inner layers has to get right.

## Why this circuit

The inner layers of a multilayer board are planes, and the router's part is to
drop each supply pin to its plane with a via. So the fixture needs several
rails, with pins spread over the board:

| Rail | Pins | Where they are |
|---|---|---|
| GND | 67 | everywhere |
| +3V3 | 21 | the controller's five supply pins and their capacitors, the memory, the pull-ups, the debug header |
| +5V | 10 | the regulators at the top, the transceiver at the bottom left, a lamp at the top right |
| +3V3A | 7 | the converter and its reference |
| +24V | 6 | the regulator, and the output terminal on the opposite edge |

The same circuit and placement are built three ways, so that the same nets are
carried once by a plane and once by tracks:

| Layers | Inner layers | What the router has to do |
|---|---|---|
| 6 | GND, +3V3, +5V, GND | drop every pin of the two rails to its own plane |
| 4 | GND, +3V3 | route +5V as tracks |
| 2 | none | route every rail as tracks |

## Build it

```sh
cargo build --release -p copperweft-app
sh examples/loop-logger/build.sh /tmp/logger/logger.cwft target/release/copperweft-app 6   # or 4, or 2
cargo run --release -p copperweft-app -- /tmp/logger/logger.cwft
```

`build.sh` lists every command in order: apply the circuit, set the outline,
the number of layers and the rules, place the parts, pour the planes, route.
Nothing is routed by hand.

## What is checked

`crates/copperweft-app/src/tests/loop_logger.rs`:

- the library is what its sources build, and every pin has its pad;
- the circuit applies with no ERC errors;
- on 2, 4 and 6 layers the placed board has no overlaps and no violations
  other than the connections not made yet, and every through-hole pad is on
  every layer;
- routed (ignored by default: it takes minutes; run with
  `cargo test -p copperweft-app --release loop_logger -- --ignored --nocapture`):
  on 6 and on 4 layers, 0 unrouted and 0 DRC errors, and the fabrication files
  read back as plain shapes connect exactly what the netlist says — no opens,
  no shorts. On 6 layers the two rails reach their pins through their planes.
  On 2 layers finishing is not promised; what is laid must be right.

## The parts

Every part in `library/` is a generic one written for this fixture:

- **The packages are standard ones** (0603 and 1206 chips, SOT-23, SOT-23-6,
  SOT-223, SOIC-8, SOIC-14, LQFP-48, a 3.2 × 2.5 mm crystal, SMA diodes,
  a 4 × 4 mm power inductor, screw terminals and a pin header). The lands are written up in
  `library-src/footprints/`.
- **The pin tables** are either the order that parts of that kind share in
  that package (the RS-485 transceiver, the I2C memory, the regulators, the
  MOSFET), or this fixture's own (the controller: a supply pair on every side,
  and each function on the side its circuit is on).
- No part names a maker or carries a datasheet link, so `lib verify` reports
  "There is no datasheet URL" for each. That is the only thing it reports.

To turn this into a real design, replace each generic part with the one you
will buy and check its pin table against that part's datasheet.

`sh examples/loop-logger/build-library.sh` rebuilds `library/` from
`library-src/`.

# Pattern player: the board that needs six layers

A circuit written for this project, to check that Copperweft routes signals on
the inner layers of a board that cannot be routed without them. **It is a test
fixture, not a design to manufacture**: the circuit is a plausible one, but
nobody has built it, and its parts are generic (see [The parts](#the-parts)).

## What it is

A module for a test rack that plays a stored pattern out of 32 digital
outputs. There is no radio on it.

| Block | What is in it |
|---|---|
| Controller | a 100-pin LQFP microcontroller (0.5 mm pitch) with an external memory bus, a 12 MHz crystal, a debug header, a serial link to the rack |
| Pattern memory | a 256 K × 16 static memory (TSOP-II-44) that holds the pattern being played |
| Pattern store | a parallel flash memory (TSOP-I-48) that keeps the patterns |
| Outputs | four eight-bit latches (TSSOP-20) on the data bus, 32 series resistors of 33 Ω on the outputs and one on the step clock, two 2 × 20 pod connectors with a ground pin beside every output |
| Supply | 5 V in, a linear regulator to 3.3 V |
| Lamps | playing, fault |

82 parts and 130 nets (272 connections) on a 71 × 58 mm board. The five
through-hole connectors have 91 holes between them.

## Why this circuit

**A shared parallel bus is what fills a board's layers.** The controller's 19
address lines and 16 data lines go to both memories, and the data lines go on
to two latches each. They leave the controller where its ports are — the low
address lines on the left, the low data byte at the bottom, the rest on the
right — and have to reach a memory above it, a memory below it and the latches
on both sides. Every line goes round the controller, and they cross each other
on the way: 35 lines of two to five pins each, between parts that sit a few
millimetres apart.

The same circuit and the same placement are built two ways. Only the number of
layers changes, and with it how many layers are left for signals:

| Layers | Planes | Signal layers | The result |
|---|---|---|---|
| 6 | L2 GND, L5 +3V3 | L1, L3, L4, L6 | routes completely: 0 unrouted, 0 DRC errors |
| 4 | L2 GND, L3 +3V3 | L1, L4 | does not route: nets are left unrouted |

An inner layer with a zone on it is a plane; an inner layer with nothing poured
on it is a signal layer. That is the only thing that tells the router which is
which.

Measured on a ten-core laptop, release build:

| Layers | First round | At the end | Time |
|---|---|---|---|
| 6 | all 272 connections, in 43 iterations of the negotiation | 0 unrouted, 0 DRC errors; 580 tracks, 319 vias | 2½ minutes |
| 4 | 254 of 272; four nets are still contested when the negotiation stalls | 17 unrouted on four nets (two address lines, a data line, a GND pin) after three passes; the only violations are those open connections | 6½ minutes |

## Build it

```sh
cargo build --release -p copperweft-app
sh examples/pattern-player/build.sh /tmp/player/player.cwft target/release/copperweft-app 6   # or 4
cargo run --release -p copperweft-app -- /tmp/player/player.cwft
```

`build.sh` lists every command in order: apply the circuit, set the outline,
the number of layers and the rules, place the parts, pour the planes, route.
Nothing is routed by hand. The script prints a line as each round of routing
ends (`CW_ROUTE_PROGRESS`).

## What is checked

`crates/copperweft-app/src/tests/pattern_player.rs`:

- the library is what its sources build, and every pin has its pad;
- the circuit applies with no ERC errors, and the bus has the pins it should;
- on 6 and on 4 layers the placed board has no overlaps and no violations
  other than the connections not made yet, the layers left for signals are the
  ones in the table above, and every through-hole pad is on every layer;
- routed (ignored by default: it takes minutes; run with
  `cargo test -p copperweft-app --release pattern_player -- --ignored --nocapture`):
  - **on 6 layers**, 0 unrouted and 0 DRC errors, tracks on both inner signal
    layers and none on a plane, every via through the whole board, and the
    fabrication files read back as plain shapes connect exactly what the
    netlist says — no opens, no shorts;
  - **on 4 layers**, the board is not finished, and what is laid is still
    right: no violation other than the connections not made, no shorts, and no
    net open in the fabrication files that the router reported as routed.

If the four-layer test ever fails because the board routed, the router has got
better on two signal layers than this fixture is hard. Make the fixture harder
— move the latches and the connectors closer in, or add loads to the bus — and
keep the test as it is.

## The parts

Every part in `library/` is a generic one written for this fixture:

- **The packages are standard ones** (0402 and 0805 chips, 0603 lamps,
  SOT-223, TSSOP-20, TSOP-II-44, TSOP-I-48, LQFP-100, a 3.2 × 2.5 mm crystal
  and pin headers). The lands are written up in `library-src/footprints/`.
- **The pin tables** are either the order that parts of that kind share in
  that package (the memories, the latches, the regulator), or this fixture's
  own (the controller: a supply pair at every corner and in the middle of
  every side, and each port on the side described above).
- No part names a maker or carries a datasheet link, so `lib verify` reports
  "There is no datasheet URL" for each. That is the only thing it reports.

To turn this into a real design, replace each generic part with the one you
will buy and check its pin table against that part's datasheet.

`sh examples/pattern-player/build-library.sh` rebuilds `library/` from
`library-src/`.

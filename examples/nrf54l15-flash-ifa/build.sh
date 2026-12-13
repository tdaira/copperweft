#!/bin/sh
# Builds the example board from the start with the tools (commands) alone.
#
#   sh examples/nrf54l15-flash-ifa/build.sh <output.cwft> [path to copperweft-app]
#
# The commands the AI ran are listed in the same order (with no check by a
# person in between). When the work is done step by step while checking in the
# window, the AI runs the same commands, one instruction from the person at a time.
set -e
here=$(cd "$(dirname "$0")" && pwd)
out=${1:?"pass the location of the project (.cwft) to write"}
app=${2:-"$here/../../target/release/copperweft-app"}

step() {
    echo "== $*" >&2
    "$app" do "$out" --library "$here/library" "$@" >"$out.last.json" || {
        cat "$out.last.json"
        exit 1
    }
}

rm -rf "$out"
mkdir -p "$(dirname "$out")"

# 1. Schematic: apply the circuit (ERC runs too)
step circuit apply "$here/circuit.json"

# 2. Layout
step page go layout   # show the board first when the project is opened (commands can be run on either page)
step board outline 30 30
step board rules "$here/rules.json"
step board place "$here/placement.json"
# Clear a passage for tracks and vias in front of the pins of the 0.4mm-pitch SoC
step board spread 1.3 0.5
step board antenna "$here/antenna.json"
# Four layers: L2 is GND, L3 is VDD, the top and the bottom are filled with GND
step board zone GND 2
step board zone VDD 3
step board zone GND 1,4
# The path of the RF tracks carries meaning, so they are placed by name
# (ANT → matching network → feed line in a straight line)
step board connect U1.31 L2.1 0.15
step board connect L2.2 L3.1 0.15
step board connect L3.2 L4.1 0.15
# Reference circuit: the GND of C6 goes to VSS_PA (32), and 32 goes to the
# exposed pad (49) under the package. The track to C6 is given point by point:
# drawn straight from pin to pin, it passes 0.08 mm from C6's other pad (the RF line)
step board track GND 1 0.15 2.175 -4.4 -0.2 -4.4 -0.9 -5.1 -1.125 -5.1
step board connect U1.32 U1.49 0.15
# The GND of the DECA decoupling capacitor (C12) is connected first to the GND
# of the neighbouring DECD decoupling capacitor (C1). Left to the autorouter, it
# can end up surrounded by signal tracks with nowhere to place a via
step board connect C12.2 C1.2 0.15
step board route 8
cat "$out.last.json"
rm -f "$out.last.json"

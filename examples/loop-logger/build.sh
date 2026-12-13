#!/bin/sh
# Builds the loop logger from the start with the tools (commands) alone, on two, four or six layers.
#
#   sh examples/loop-logger/build.sh <output.cwft> [path to copperweft-app] [layers: 2, 4 or 6]
#
# The circuit and the placement are the same for every number of layers. What changes
# is what the inner layers carry, and so how much the router has to lay as tracks:
#
#   6  L2 GND, L3 +3V3, L4 +5V, L5 GND   +3V3 and +5V drop to planes; +24V and +3V3A are routed as tracks
#   4  L2 GND, L3 +3V3                   +5V is routed as tracks
#   2  none                              every rail is routed as tracks
set -e
here=$(cd "$(dirname "$0")" && pwd)
out=${1:?"pass the location of the project (.cwft) to write"}
app=${2:-"$here/../../target/release/copperweft-app"}
layers=${3:-6}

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
step page go layout
step board outline 64 46
step board layers "$layers"
step board rules "$here/rules.json"
step board place "$here/placement.json"
case "$layers" in
6)
    step board zone GND 2
    step board zone +3V3 3
    step board zone +5V 4
    step board zone GND 5
    step board zone GND 1,6
    ;;
4)
    step board zone GND 2
    step board zone +3V3 3
    step board zone GND 1,4
    ;;
2)
    step board zone GND 1,2
    ;;
*)
    echo "the loop logger is built on 2, 4 or 6 layers, not $layers" >&2
    exit 1
    ;;
esac

# 3. Route, and tidy what the router left
# The router says nothing until it ends, so each round is printed as it finishes
# (CW_ROUTE_PROGRESS).
echo "   routing takes seconds to a minute; a line is printed as each round ends" >&2
CW_ROUTE_PROGRESS=${CW_ROUTE_PROGRESS:-1}
export CW_ROUTE_PROGRESS
step board route 8
cat "$out.last.json"
rm -f "$out.last.json"

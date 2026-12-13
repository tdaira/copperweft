#!/bin/sh
# Builds the pattern player from the start with the tools (commands) alone, on six or four layers.
#
#   sh examples/pattern-player/build.sh <output.cwft> [path to copperweft-app] [layers: 6 or 4]
#
# The circuit and the placement are the same for both. What changes is how many layers
# are left for signals:
#
#   6  L2 GND, L5 +3V3; L1, L3, L4 and L6 carry signals   the board routes completely
#   4  L2 GND, L3 +3V3; L1 and L4 carry signals           the board does not: it needs six
#
# Routing takes four minutes on six layers and a quarter of an hour on four.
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
step board outline 71 58
step board layers "$layers"
step board rules "$here/rules.json"
step board place "$here/placement.json"
case "$layers" in
6)
    # An inner layer with nothing poured on it is a signal layer: L3 and L4 are left empty
    step board zone GND 2
    step board zone +3V3 5
    step board zone GND 1,6
    ;;
4)
    step board zone GND 2
    step board zone +3V3 3
    step board zone GND 1,4
    ;;
*)
    echo "the pattern player is built on 6 or 4 layers, not $layers" >&2
    exit 1
    ;;
esac

# 3. Route, and tidy what the router left
# The router says nothing until it ends, so each round is printed as it finishes
# (CW_ROUTE_PROGRESS).
echo "   routing takes about four minutes on six layers, a quarter of an hour on four; a line is printed as each round ends" >&2
CW_ROUTE_PROGRESS=${CW_ROUTE_PROGRESS:-1}
export CW_ROUTE_PROGRESS
step board route 8
cat "$out.last.json"
rm -f "$out.last.json"

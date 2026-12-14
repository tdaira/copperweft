#!/bin/sh
# Builds the A64 handset board from the start with the tools (commands) alone.
#
#   sh examples/a64-handset/build.sh <output.cwft> [path to copperweft-app]
#
# Eight layers: L2 is ground, L5 is cut into the supplies (zones/), the other six
# carry signals. Routing takes a quarter of an hour or more.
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
step page go layout
step board outline 86 124
step board layers 8
step board rules "$here/rules.json"
step board place "$here/placement.json"
# The planes are added with the clearance of the rules: the default plane keeps
# 0.2 mm, which under a 0.65 mm array cuts every supply via off its plane
for zone in "$here"/zones/*.json; do
    step board zone add "$zone"
done

# 3. Route, and tidy what the router left
echo "   routing takes a quarter of an hour or more; a line is printed as each round ends" >&2
CW_ROUTE_PROGRESS=${CW_ROUTE_PROGRESS:-1}
export CW_ROUTE_PROGRESS
step board route "${CW_ROUNDS:-4}"
cat "$out.last.json"
rm -f "$out.last.json"

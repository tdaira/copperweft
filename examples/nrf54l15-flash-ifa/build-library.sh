#!/bin/sh
# Builds the part library (KiCad formats) from the dimension tables written up from the datasheets.
#
#   sh examples/nrf54l15-flash-ifa/build-library.sh [path to copperweft-app]
#
# What it produces: library/parts.json, library/symbols/*.kicad_sym, library/footprints.pretty/*.kicad_mod
# The source dimension tables are in library-src/ (which datasheet and where each was taken from is in the evidence of parts/*.json).
set -e
here=$(cd "$(dirname "$0")" && pwd)
app=${1:-"$here/../../target/release/copperweft-app"}
lib="$here/library"
src="$here/library-src"

run() {
    "$app" lib --library "$lib" "$@" >"$here/.last.json" || {
        cat "$here/.last.json"
        exit 1
    }
}

rm -rf "$lib"
for file in "$src"/footprints/*.json; do
    run author-footprint "$(basename "$file" .json)" "$file"
done
for file in "$src"/symbols/*.json; do
    run author-symbol "$file"
done
run basic-symbol capacitor C
run basic-symbol resistor R
run basic-symbol inductor L
run basic-symbol ferrite FB
run basic-symbol crystal Y
run basic-symbol single_pin TP
for file in "$src"/parts/*.json; do
    run put-part "$file"
done
"$app" lib --library "$lib" verify
rm -f "$here/.last.json"

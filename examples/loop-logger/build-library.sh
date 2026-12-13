#!/bin/sh
# Builds the part library (KiCad formats) from the dimension and pin tables in library-src/.
#
#   sh examples/loop-logger/build-library.sh [path to copperweft-app]
#
# What it produces: library/parts.json, library/symbols/*.kicad_sym, library/footprints.pretty/*.kicad_mod
# Every part here is a generic one written for this fixture (see README.md): standard
# packages, and pin tables that are either the common one for that kind of part or this fixture's own.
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
run basic-symbol led LED
run basic-symbol diode D
for file in "$src"/parts/*.json; do
    run put-part "$file"
done
"$app" lib --library "$lib" verify
rm -f "$here/.last.json"

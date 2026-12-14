#!/bin/sh
# Builds the part library (KiCad formats) from the dimension and pin tables in library-src/.
#
#   sh examples/a64-handset/build-library.sh [path to copperweft-app]
#
# What it produces: library/parts.json, library/symbols/*.kicad_sym, library/footprints.pretty/*.kicad_mod
# library-src/ is itself written by make-inputs.py from the pin tables in pins/ (see README.md).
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
for file in "$src"/parts/*.json; do
    run put-part "$file"
done
"$app" lib --library "$lib" verify
rm -f "$here/.last.json"

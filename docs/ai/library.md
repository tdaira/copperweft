# Drawing a part yourself: `lib author-footprint`, `lib author-symbol`, `lib put-part`

Draw a part only when the official libraries do not have it or theirs does not agree with
the datasheet. A part that was imported still needs `lib put-part` (the last file below).

Footprint dimensions (`kind` selects the shape. Up is +y; pin 1 is at the top of the left column):

```json
{ "kind": "qfn", "pins": 48, "pitch": "0.4mm", "body": ["6mm", "6mm"],
  "pad_width": "0.2mm", "pad_length": "0.65mm", "row_spacing": "6.05mm",
  "exposed_pad": ["4.7mm", "4.7mm"] }
{ "kind": "dual_row", "pins": 8, "pitch": "1.27mm", "row_spacing": "5.4mm",
  "pad_width": "0.6mm", "pad_length": "1.55mm" }
{ "kind": "chip", "size": "0402" }
{ "kind": "pin_header", "pins": 6, "rows": 1, "pitch": "2.54mm", "drill": "1mm", "pad": "1.7mm" }
{ "kind": "pads", "pads": [
  { "name": "1", "x": "0mm", "y": "0mm", "width": "1.9mm", "height": "0.95mm", "shape": "oval" },
  { "name": "1", "x": "0mm", "y": "0mm", "width": "1.9mm", "height": "0.95mm", "shape": "oval", "side": "bottom" },
  { "name": "1", "x": "0mm", "y": "0mm", "width": "0.45mm", "height": "0.45mm", "shape": "circle", "drill": "0.2mm" } ] }
{ "kind": "pads", "body": ["3mm", "2mm"], "pads": [
    { "name": "1", "x": "-1.35mm", "y": "0.75mm", "width": "0.7mm", "height": "0.3mm" },
    { "name": "2", "x": "0mm", "y": "0mm", "width": "1.6mm", "height": "1.6mm", "shape": "circle" } ] }
```

A pad in `pads` is a surface-mount pad on the top side by default. `"side": "bottom"` puts it on
the bottom; adding `"drill"` makes it a pad with a hole (it appears on both sides). **Pads for a
clip that grips the edge of the board** are made by placing the same number at the same position
on the top and on the bottom and joining them with a small pad with a hole (a via) (repeat the
three-line pattern above once per contact).

Symbols (the tool decides the drawing. You write only the pin table. `role` is `input` `output`
`bidirectional` `passive` `power_in` `power_out` `no_connect` and so on; `side` is
`left` `right` `top` `bottom`):

```json
{ "name": "MX25R512F", "reference_prefix": "U", "datasheet": "https://…",
  "footprint": "USON8_2x3_P0.5_MX25R",
  "pins": [ { "number": "1", "name": "CS#", "role": "input", "side": "left" } ] }
```

Parts:

```json
{ "mpn": "MX25R512FZUIL0", "manufacturer": "Macronix", "description": "512Kb SPI NOR flash",
  "category": "flash", "symbol": "MX25R512F", "footprint": "USON8_2x3_P0.5_MX25R",
  "datasheet": "https://…",
  "origin": { "kind": "authored", "by": "the AI's name" },
  "evidence": [ { "page": 81, "note": "Outline of the 8-USON 2x3mm. There is no recommended land pattern; the pads extend 0.2mm outward beyond the terminals" } ] }
```

`origin` is `{"kind":"imported","source":"URL"}` or `{"kind":"authored","by":"…"}`.

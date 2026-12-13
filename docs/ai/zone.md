# A zone of its own shape: `board zone add <zone.json>`

For the planes that cover the whole board, `board zone <net> <layer,layer…>` needs no file.

`zone.json` (`board zone add`):

```json
{ "net": "VDD_RF", "layers": [2], "x": "6mm", "y": "-4mm", "width": "8mm", "height": "6mm",
  "why": "RF supply island under U1" }
```

- The shape is written as for a keepout: a rectangle (`x`, `y`, `width`, `height`, optionally
  `corner_radius`) or `points`
- `priority` (1 if not written; a plane is 0): **where zones of different nets overlap, the
  higher priority is filled and the other keeps its clearance from it.** So a zone added inside
  a plane becomes an island in it. Two overlapping zones of different nets with the same
  priority are a short — give one of them a higher number
- A split plane is two zones side by side on one layer with a gap between their shapes
- `clearance` (0.2mm) and `min_width` (0.15mm) may be written

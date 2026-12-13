# The board outline: `board outline <outline.json>`

Coordinates are the board's: the origin at its centre, +y up.

`outline.json` (`board outline`) — one of:

```json
{ "width": "40mm", "height": "30mm", "corner_radius": "3mm" }
```
```json
{ "points": [["-20mm","-15mm"],["20mm","-15mm"],["20mm","5mm"],["8mm","5mm"],
             ["8mm","15mm"],["-20mm","15mm"]] }
```

- A rectangle is `width`, `height` and, if wanted, `corner_radius` and `x`, `y` (its centre;
  without them it stays centred where the outline was). A polygon is `points`, the corners in
  order. One that crosses itself is refused
- Planes are cut to the outline. Components left outside are named in `components_outside`

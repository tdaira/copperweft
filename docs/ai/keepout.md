# Keepouts: `board keepout <keepouts.json>`

`keepouts.json` (`board keepout`):

```json
{ "keepouts": [
    { "name": "UNDER_BATTERY", "x": "0mm", "y": "-2mm", "width": "21mm", "height": "17mm",
      "layers": [4], "forbid": ["track", "via"],
      "why": "The holder's contact rubs on the board here" },
    { "name": "MOUNT_NW", "points": [["-19mm","19mm"],["-15mm","19mm"],["-19mm","15mm"]],
      "forbid": ["copper"], "why": "Screw head and washer" } ] }
```

- A rectangle is `x`, `y` (its centre), `width`, `height`; a polygon is `points` (three corners
  or more). Coordinates are the board's, as in `placement.json`
- `layers` are copper layers (1 is the front, the last is the back). Without `layers` it applies
  to every layer. A via goes through every layer, so a keepout that forbids vias keeps them out
  whatever its layers
- `forbid` is what is kept out: `track`, `via`, `zone` (the fill of a plane is cut out here),
  `component`, or `copper` for all of them
- **Use one when a place must stay clear for a reason the netlist does not show**: under a
  battery holder or a connector's body on the face it sits on, around a mounting hole, under a
  crystal or an inductor (no tracks on the layer below), the edge a housing clamps, a strip to
  keep clear of the antenna beyond what `board antenna` already keeps. Write the reason in `why`
- Put keepouts on **before** `board autoplace` and `board route`: they are honoured from then
  on, but nothing already there is moved (`components_inside` and `board check` say what is)
- **`pads_cut_off` must be empty.** A pad inside a keepout that forbids tracks on its layer
  cannot be routed to, and its net stays unrouted. Move or shrink the keepout, or forbid only
  `via` or `zone` there
- The antenna's keepouts (`ANTENNA`, `ANTENNA_TOP`) are made by `board antenna`. Do not make or
  remove them here

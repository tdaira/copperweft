# An inverted-F antenna: `board antenna <antenna.json>`

Antenna (take the dimensions from an application note. Write where they came from in `source`):

```json
{ "edge": "left", "strip": "7mm", "short_at": "-6.4mm", "toward_positive": true,
  "height": "5mm", "length": "19mm",
  "feed_gap": "2.4mm", "width": "1.2mm",
  "feed_to": "L4.2", "feed_width": "0.3mm", "ground_vias": 2,
  "source": "which table or figure of which document" }
```

- A strip `strip` wide along the `edge` side becomes a band where no copper is placed (everything
  on the inner layers and the bottom; on the top, no zone fill, and no tracks or vias other than
  those of GND and RF nets). A component placed in the strip is reported in `in_antenna_strip`
- Running it again replaces the antenna drawn before. Each run cuts the planes back to the strip
  (zones made by `board zone add` or drawn by a person keep their shape) and **discards every
  autorouted track that is not locked**: draw the antenna before routing
- The shorting stub is at `short_at` (a coordinate along the edge). From there the element runs
  for `length` as **one straight line parallel to the edge of the GND**, and its end is open.
  It is not bent on the way — every widely copied inverted-F antenna has this shape, and there
  is no dimension table for a bent one. If it does not fit, change `short_at` or `edge`
- `height` is from the edge of the GND to the centre line of the element; `feed_gap` is between
  the centre lines of the shorting stub and the feed arm
- `feed_to` is the antenna-side pin of the matching network. The feed-side net and GND become a net tie
- Dimensions of straight inverted-F antennas (element length / height above the edge of the GND / element width):
  - Infineon AN91445 figure 16: 19.0mm / 4.06mm / 1.65mm (1.6mm FR-4)
  - TI DN007 (SWRU120) table 1-1: 25.58mm / 5.70mm / 1.21mm (1.0mm FR-4)
  - NXP AN2731 figure 7: 22.3mm / 7.9mm / 2.5mm
  - To make it smaller there is the folded (meander) antenna of TI AN043 (15.2×5.7mm), but this tool cannot draw it
- The resonance changes with the thickness and the permittivity of the board. **Copy the
  dimensions as a set from one document; do not mix them.** Keep the land patterns of the
  matching components (π network)

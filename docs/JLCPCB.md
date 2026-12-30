# JLCPCB fabrication presets

Use Rules → Manufacturing → JLCPCB limits or `board jlcpcb conservative|economy|standard|dense|hdi`. These engineering choices assume FR-4, routed edges, even layer counts and copper up to 35 µm. The preset sets manufacturing floors, leaves routing classes and copper alone and clears all automatic and approved partial spans. Check the actual stack and use Via spans to enable routing and separately record supplier approval. Save a copy before replacing custom limits.

| Key | Layers | Line / space (mm) | Mechanical via drill (mm) | Ring (mm) | Drill spacing (mm) |
|---|---|---|---|---|---|
| conservative | 2–32 | 0.127 | 0.20 | 0.125 | 0.50 |
| economy | 4–32 | 0.10 | 0.20 | 0.075 | 0.20 |
| standard | 2–32 | 0.10 | 0.20 | 0.075 | 0.20 |
| dense | 4–32 | 0.09 | 0.15 | 0.075 | 0.20 |
| hdi | 4–24 | 0.0762 | 0.15 | 0.075 | 0.24 |

Economy also requires via lands ≥0.45 mm, even when a smaller land meets the ring limit. This targets the multilayer small-via surcharge for 0.20 and 0.25 mm drills. The check covers board vias and excludes component pads with plated holes. Confirm the [quote](https://cart.jlcpcb.com/quote) separately for stackup, finish and other options.

Enable **Set routing defaults on apply** or use `board rules <file>` with `{"via_drill":"0.20mm","via_diameter":"0.45mm"}` after `board jlcpcb economy`. Check role overrides separately. Editing numeric limits keeps the land floor. Switching presets, selecting Custom process or setting `fab.name` removes it.

Based on [JLCPCB capabilities](https://jlcpcb.com/capabilities/pcb-capabilities) and the [HDI FAQ](https://jlcpcb.com/help/article/hdi-pcb-capabilities-faq). The conservative margins, preferred rings and uniform spacing for HDI are project choices. Dense and HDI assume filled and capped mechanical vias. Request that option when ordering. HDI suggests a 0.10 mm laser drill, 1:1 laser and 16:1 mechanical aspect limits. Check local pad and mask constraints, impedance, drill spans, material and actual process with CAM before release. A preset does not certify a board.

## Additional checks

The selected process enables extra checks on the existing DRC and production panels. Assume green mask with a 0.10 mm bridge and a 0.09 mm gap from openings to foreign traces. Check SMD pads on separate nets at 0.15 mm and pad-to-track at 0.10 mm (0.09 for round multilayer SMD). Verify non-BGA round pads manually. Drill checks distinguish via and component holes. Laser drilling uses the conservative capability table range and requires dielectric thinner than the drill. Complex skip stacks need separate CAM review. Explicit approval is still required for each partial span.

We conservatively apply the published 0.45 mm pad-hole spacing to all component holes regardless of plating or net. Identical mask apertures of shared lands on the same component and net count once. Select the exact laser diameter in Via spans. Approving an outer skip span means the fabricator confirmed its complete split build and effective mechanical drill. The tool cannot derive individual laser stages from that span.
A composite physical pin may consist of many overlapping copper primitives. The mask bridge check measures distinct pins, excluding exact duplicate apertures on one shared land.

## Assembly files

Under Rules → JLCPCB assembly enter verified LCSC codes for the current manufacturer, MPN, value and footprint combinations. A density preset adds JLCPCB-BOM.csv and JLCPCB-CPL.csv to fabrication output. The CLI accepts an `lcsc` array of `manufacturer`, `mpn`, `value`, `package`, and `code` strings in board rules. Empty codes in the output need matching. Check the footprint origin, polarity, rotations and part availability in the supplier preview. DNP parts are excluded. Use the same output origin for Gerbers and the [placement file](https://jlcpcb.com/help/article/pick-place-file-for-pcb-assembly).

### Silkscreen

The JLCPCB preset uses at least 1 mm character height and 0.15 mm strokes.
The 3D view and Gerber exporter try four nearby positions for each reference.
Conservative bounding boxes reserve 0.20 mm at edges and cutouts and 0.15 mm
around mask openings and labels. These margins are layout choices. Review
any skipped references or outline segments in JLCPCB-legend.txt against the
assembly drawing, especially polarity marks, before ordering.

## Manufacturing dialog

Stage limits, layer count, individual copper and dielectric thicknesses, finish
and router spans together. Total thickness is the sum of the layers. Changing
the layer count clears draft router spans. Apply checks for layers in use before
committing changes. Cancel discards the draft. Changing the process clears
supplier approvals. Record approvals separately under Rules → Via spans.
Custom process keeps the editable dimensions and disables JLCPCB-specific
checks and output. Verify the values against the intended manufacturer.

## Automation

All three options start off. Setting routing defaults copies the four displayed
dimensions once on Apply. Fine-pitch clearance caps follow the new default. Larger manual role overrides remain, including the ring
needed around larger drills. Check current and impedance before using minima.
Existing copper and manually specified exception rules remain unchanged.

Automatic placement and AI options persist with the project. The placer
reserves the larger of edge clearance and half the minimum gap around pad
bounds, including opposite-face lands, in addition to existing courtyards.
This is a conservative placement heuristic. Check DRC after placement.
AI requests include the active process, stack and routing defaults and ask
for clarification before changing the process. The prompt is guidance,
not a permission boundary.

## My presets

Save the staged stack, process limits and automatic via spans to a new name
in `~/.copperweft/manufacturing/`. A saved preset remains on this computer
even if you cancel the dialog. Open My presets in another project and load
one into the dialog to review it before Apply. Duplicate names are refused.
Approval records and approved aspect ratios are never imported. JLCPCB
presets restore the base process ratios. Automation choices remain local to
the destination project.

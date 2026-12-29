# Printed antennas and FDTD

## Inverted F example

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
  If it does not fit, change `short_at` or `edge`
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

## Editing and tuning

Use `copperweft-app do P` before the commands below. Read `board antenna show` first. Its `antenna` object contains the reconstructed dimensions if available. Restore the original source citation when editing. For a routed board, use `board antenna apply antenna.json` to keep other tracks and check new DRC errors. The older `board antenna antenna.json` clears unlocked machine routes. Check connectivity, retained global ties and DRC after applying.

Set `pattern` to `inverted_f` (default), `inverted_l` or `folded_monopole`. Monopoles use `short_at` for the feed, omit the short, and ignore `ground_vias` and `feed_gap`. To keep the feed position when converting an F to a monopole, shift the root by the feed gap along the run and subtract the gap from the length. The folded path includes a transverse leg of half the height and returns one third of the remaining length.

Run `board antenna tune tune.json [antenna.json]` on the existing antenna or an explicit draft. Example tune.json (all fields optional) is `{"target_ghz":2.44,"step_mm":1,"pitch_mm":1,"air_mm":15,"extended":true,"duration":4}`. This solves the current path and ±1 and ±2 steps on copies at 50 Ω, over ±20% of target. Use 0.125–10 GHz and 0.01–100 mm steps. Inspect each row for errors, provisional results and actual padding. The nearest reliable reactance crossing ranks first, with target RL breaking ties. A suggestion can be provisional. No crossing gives null. Check with a finer grid and longer run. Save only the `suggested` object to antenna.json for an authorized apply. No sweep writes the project.

## FDTD on the saved board

Start with `board fdtd grid solve.json` to check the budget, then `board fdtd solve.json`. Example solve.json is `{"band_ghz":[2.2,2.7],"pitch_mm":1,"air_mm":15,"ohms":50,"double_decay":true,"extended":true,"duration":2}`. Optional `feed_mm` is [x,y] on top copper over a bottom return. Omit for the generated feed pin. Default band is 1–4 GHz. Use 0.1–12 GHz in ascending order with a span of at least 0.01 GHz and 1–1000 Ω. Inspect peak, zero crossings and the 201 [GHz, RL dB, X Ω] samples. Check residual and provisional flags before drawing conclusions.

Add `"probe_mm":[x,y]` for time samples on three planes above the board. The reply reports the nearest sampled XY coordinate, heights, times in ns and E/H vectors in V/m and A/m. Add `"frame":10,"plane":1` for a spatial map at one zero-based frame on plane 0, 1 or 2. The XY and sample arrays use the same order. Grid preview gives the frame count. Interactive playback and camera controls are available in the 3D view.

Both solvers accept `pitch_mm` (0.25–4, default 1), `extended` (default false), `duration` (1, or 2/4 with extended), and `air_mm` (1–100). Omit air_mm for automatic frequency-dependent padding, which can shrink to fit the budget. Explicit padding is a minimum on all six faces, rounded outward to at least four cells. If it cannot fit, increase pitch or request a smaller gap. The returned `air_min_mm` gives actual minimum distances along X, Y, Z to the seven-cell PML. This is a free-space, two-copper-face approximation. It excludes enclosure, battery and bodies.

## Additional monopoles

Use `pattern: "branched_monopole"` for a parallel open arm attached halfway up the feed. Set `branch_length` (e.g. `"7mm"`) independently of the main `length`. Use `pattern: "meander"` for two alternating folds and three parallel runs. Here `length` includes both turns. Both patterns use the monopole root convention. Check each band with FDTD, since the two arms interact.

## Multiband sweep

In `board antenna tune`, set `"bands_ghz":[[2.4,2.484],[5.15,5.85]]` to replace the single target with two to four ordered, non-overlapping bands at least 10 MHz wide. Each candidate runs 201 samples per band independently. The highest worst-case sampled RL wins, with unflagged estimates preferred. Inspect each band and the provisional flags before applying. There is no threshold guarantee. Set `"tune_branch":true` to vary the secondary arm of a branched monopole instead of the main arm. Row length denotes the swept dimension.

## Graded grid

Set `"graded":true` for either solver to stretch the air grid outside the PCB. The PCB, two adjacent cells and time step retain full resolution. Beyond that, spacing increases by up to 15% per cell, capped at 2.5 times the starting pitch and limited by the highest frequency. Absorbing layers keep constant spacing. Check the effective gap and compare against a uniform run before relying on small differences.

## Radiation

Add `"radiation_ghz":2.4,"loss_tangent":0.02` to a `board fdtd` request for a single frequency within the sweep. Repeat for other frequencies. Enter a material value between 0 and 0.2. The solver approximates substrate loss with a conductivity matched at the selected frequency, which affects the whole pulse and RL curve. Copper remains ideal. Zero (default) means 100% radiation efficiency by construction.

Inspect `radiation` (null when disabled or power is insufficient). `radiation_efficiency` is far-field power divided by far-field power plus substrate loss. `total_efficiency` also accounts for reflected port power. Both are fractions. `directivity_dbi` uses peak intensity and integrated power. `relative_db[theta][phi]` is a 19 × 36 table normalized to the peak (floor −120 dB). In 10° steps theta goes from +Z to −Z, phi from +X toward +Y (0–350°). The GUI defaults to linear power. Use linear field or a 10, 20 or 30 dB range to compare weaker lobes. Add `"pattern_scale":"power"` (or `field`, `db10`, `db20`, `db30`) to return `radiation.radius` in [0,1] on the same grid. The dB table is unchanged.

The solver integrates equivalent currents on a closed air surface. Check `radiation.provisional`, `power_balance_error` (radiation plus substrate loss compared with accepted power) and `flux_error` (surface flux compared with integrated radiation). Either error above 0.1 flags the radiation estimate. The solver also checks `radiation.power_drift` (ΔP(t) in 3D). It compares the accumulated accepted power, outward surface flux and dielectric loss just before the final one-third cosine taper with the final values. The largest absolute change divided by final accepted power above 0.02 also sets `radiation.provisional`. This heuristic can detect slow field decay even with a quiet port. A small value does not guarantee convergence. The top-level `provisional` flag still describes the port and grid checks. Check convergence with a finer grid, larger air gap and longer duration. These checks do not validate the physical model.

With `pattern_scale`, `radiation.overlay` provides the pattern origin on top copper (`centre_mm`). For the generated antenna this is the junction of the feed line and feed arm. A different user-selected port or a board without a generated feed uses the port itself. The excitation coordinate `feed_mm` does not change. The overlay also provides a display radius (`radius_mm`, 60% of the longer board side). Add each radial unit vector times the display radius times the corresponding `radius` fraction to the centre to reproduce the GUI overlay. It visualizes relative far-field strength in board coordinates. The radius has no propagation-distance meaning.

The solver returns `theta_db` and `phi_db` alongside `relative_db`, all referenced to the same combined peak. Add `"polarization":"theta"`, `"phi"` or `"total"` (default) with `pattern_scale` to select the radius table. Eθ points along increasing polar angle, Eφ along increasing azimuth. At either pole φ selects the limiting meridian. Sum component powers in linear units, allowing for the −120 dB floor. Switching components only changes the pattern, not the overall efficiency.

The combined peak values in dBi are `directivity_dbi`, `gain_dbi` (directivity plus 10 log10 of radiation efficiency) and `realized_gain_dbi` (directivity plus 10 log10 of total efficiency). Reflection is referenced to the port resistance. Add a directional value from `relative_db`, `theta_db` or `phi_db` to the desired combined peak for that direction and polarization, subject to the −120 dB floor.

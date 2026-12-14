"""Generate the A64 phone routing benchmark. All dimensions in mm."""

from pathlib import Path
import os
import csv
from tuning import tune
import json
import math
import re
import subprocess
import sys
from collections import defaultdict, Counter

here = Path(__file__).resolve().parent
app = Path(
    os.environ.get(
        "COPPERWEFT_A64_TOOL", here.parents[1] / "target/release/copperweft-app"
    )
)
compact = sys.argv[2:] == ["--compact"]
if not compact and len(sys.argv) != 2:
    sys.exit("Usage: python3 build.py NEW_DIRECTORY [--compact]")
out = Path(sys.argv[1]).resolve()
out.mkdir(parents=True)
project = out / "A64.cwft"
lib = out / "library"
for folder in ("symbols", "footprints.pretty"):
    (lib / folder).mkdir(parents=True)
catalog = {}
placement, parts, pads = [], [], []
nets = defaultdict(list)
grid = 0.325
if compact:
    from compact import positions
board_w, board_h = (42, 50) if compact else (62.4, 83.2)
limits = (
    (int((board_w / 2 - 0.5) / grid), int((board_h / 2 - 0.5) / grid))
    if compact
    else (94, 126)
)
courtyards = {}
rows = list("ABCDEFGHJKLMNPRTUVWY") + ["AA", "AB", "AC"]


def dump(name, data):
    (out / name).write_text(json.dumps(data, indent=2) + "\n")


def mm(x):
    return f"{x:.6f}".rstrip("0").rstrip(".") + "mm" if x else "0mm"


def part(ref, model, block, gx, gy, lands, body, note, vendor="Interface model"):
    if compact:
        gx, gy = positions[ref]
    x, y = gx * grid, gy * grid
    if compact:
        w, h = body
        if abs(x) + w / 2 > board_w / 2 - 0.3 or abs(y) + h / 2 > board_h / 2 - 0.3:
            raise ValueError(f"{ref} outside usable area")
        for other, (cx, cy, cw, ch) in courtyards.items():
            if abs(x - cx) < (w + cw) / 2 + 0.15 and abs(y - cy) < (h + ch) / 2 + 0.15:
                raise ValueError(f"courtyard overlap: {ref} and {other}")
        courtyards[ref] = (x, y, w, h)
    parts.append(dict(ref=ref, part=model, block=block, why=note))
    placement.append(dict(ref=ref, x=mm(x), y=mm(y), locked=True, why=note))
    w, h = body
    fp = [
        f'(footprint "{model}" (version 20211014) (generator copperweft) (layer "F.Cu")',
        f'(fp_rect (start {-w / 2} {-h / 2}) (end {w / 2} {h / 2}) (layer "F.CrtYd") (width 0.05) (fill none))',
    ]
    if ref in ("U1", "U2"):
        fp.append(
            f'(fp_line (start {-w / 2} {-h / 2}) (end {-w / 2 + 1} {-h / 2}) (layer "F.SilkS") (width 0.15))'
        )
    half = (len(lands) + 1) // 2
    height = 1.27 * (half + 1)
    sym = [
        f'''(kicad_symbol_lib (version 20211014) (generator copperweft)
(symbol "{model}" (in_bom yes) (on_board yes)
(property "Reference" "{ref.rstrip("0123456789")}" (id 0) (at 0 {height + 1.27} 0))
(property "Value" "{model}" (id 1) (at 0 {-height - 1.27} 0))
(symbol "{model}_0_1" (rectangle (start -15.24 {-height}) (end 15.24 {height}) (stroke (width 0) (type default)) (fill (type none))))
(symbol "{model}_1_1"'''
    ]
    for i, (pin, label, net, a, b, sx, sy, vx, vy) in enumerate(lands):
        key = f"{ref}.{pin}"
        if net:
            nets[net].append(key)
        pads.append((key, net, x + a, y + b, gx + vx, gy + vy, sx, sy))
        shape = "circle" if sx == sy else "rect"
        fp.append(
            f'(pad "{pin}" smd {shape} (at {a:.5f} {-b:.5f}) (size {sx} {sy}) (layers "F.Cu" "F.Mask" "F.Paste"))'
        )
        left = i < half
        sym.append(f'''(pin passive line (at {-17.78 if left else 17.78} {height - 2.54 * (1 + i % half):.3f} {0 if left else 180}) (length 2.54)
(name "{label}" (effects (font (size 1 1)))) (number "{pin}" (effects (font (size 1 1)))))''')
    if model not in catalog:
        catalog[model] = dict(
            mpn=model,
            manufacturer=vendor,
            description=note,
            category=block,
            symbol=model,
            footprint=model,
            origin=dict(kind="authored", by="Codex"),
            evidence=[dict(note=note)],
        )
        (lib / "footprints.pretty" / f"{model}.kicad_mod").write_text(
            "\n".join(fp) + ")\n"
        )
        (lib / "symbols" / f"{model}.kicad_sym").write_text("\n".join(sym) + ")))\n")


def bga(table, midx, midy, pitch):
    for ball, (label, net) in table.items():
        r, c = re.fullmatch(r"([A-Z]+)([0-9]+)", ball).groups()
        a, b = (int(c) - midx) * pitch, (midy - rows.index(r)) * 0.65
        yield (
            ball,
            label,
            net,
            a,
            b,
            0.28,
            0.28,
            round((a + pitch / 2) / grid),
            round(b / grid) + 1,
        )


with (here / "balls.csv").open() as stream:
    soc = {
        r["ball"]: (r["pin"], r["pin"].replace("/", "_"))
        for r in csv.DictReader(stream)
    }
assert len(soc) == 396
part(
    "U1",
    "A64_FBGA396",
    "Application",
    0,
    12,
    list(bga(soc, 12, 11, 0.65)),
    (15, 15),
    "A64 datasheet v1.1, table 4-1 and figure 7-1, top view",
    "Allwinner",
)

# Foresee 178-ball layout. Byte order follows PinePhone 1.2b sheet 4.
ram = {}


def assign(balls, net):
    for ball in balls.split():
        assert ball not in ram, ball
        ram[ball] = (net or "NC", net)


assign("A3 A4 A5 A6 U3 U4 U5 U6 A10 U10", "CPVDD")
assign(
    "D4 D5 D6 G5 H5 H6 J5 J6 K5 K6 L5 P4 P5 P6 A8 A9 H12 K12 U8 U9 "
    "A11 C12 E8 E12 G12 H8 H9 H11 J9 J10 K8 K11 L12 N8 N12 R12 U11 F2 G2 H3 L2 M2",
    "VCC-DRAM",
)
assign(
    "B2 B5 C5 E4 E5 F5 H2 J12 K2 L6 M5 N4 N5 R4 R5 T2 T3 T4 T5 "
    "B6 B12 C6 D12 E6 F6 F12 G6 G9 H10 K10 L9 M6 M12 N6 P12 R6 T6 T12 "
    "C3 D3 F4 G3 G4 J4 M4 P3",
    "GND",
)
assign("A1 A2 A12 A13 B1 B13 B4 C4 K9 R3 T1 T13 U1 U2 U12 U13", None)
assign("J11 H4", "SVREF")
assign("B3", "RAM_ZQ")
dq = [
    0,
    1,
    2,
    3,
    4,
    5,
    6,
    7,
    17,
    18,
    22,
    23,
    21,
    16,
    19,
    20,
    10,
    11,
    12,
    14,
    8,
    9,
    13,
    15,
    26,
    24,
    30,
    31,
    25,
    27,
    28,
    29,
]
for i, ball in enumerate(
    "P9 N9 N10 N11 M8 M9 M10 M11 F11 F10 F9 F8 E11 E10 E9 D9 T8 T9 T10 T11 R8 R9 R10 R11 C11 C10 C9 C8 B11 B10 B9 B8".split()
):
    ram[ball] = (f"DQ{i}", f"SDQ{dq[i]}")
for i, ball in enumerate("R2 P2 N2 N3 M3 F3 E3 E2 D2 C2".split()):
    ram[ball] = (f"CA{i}", f"SA{i}")
for ball, net in zip(
    "K3 K4 J3 J2 L3 L4 J8 L10 L11 G10 G11 P10 P11 D10 D11 L8 G8 P8 D8".split(),
    "SCKE0 SCKE1 SCKP SCKN SCS0 SCS1 SODT0 SDQS0P SDQS0N SDQS2P SDQS2N SDQS1P SDQS1N SDQS3P SDQS3N SDQM0 SDQM2 SDQM1 SDQM3".split(),
):
    assign(ball, net)
assert len(ram) == 178, len(ram)
part(
    "U2",
    "LPDDR3_FBGA178",
    "Memory",
    -48,
    12,
    list(bga(ram, 7, 8, 0.8)),
    (12, 11.5),
    "FORESEE LPDDR3 178 ball, pages 6 and 8, B4 NC",
    "FORESEE",
)


def module(ref, name, x, y, signals, cols=5, step=4):
    # Custom module boundary lands, never vendor IC footprints.
    pins = signals.split()
    lines = math.ceil(len(pins) / cols)
    lands = []
    for i, net in enumerate(pins):
        u = (i % cols) * step - ((cols - 1) * step // 2)
        v = ((lines - 1) * step // 2) - (i // cols) * step
        lands.append((i + 1, net, net, u * grid, v * grid, 0.32, 0.32, u + 1, v + 1))
    part(
        ref,
        name + "_IF",
        name,
        x,
        y,
        lands,
        (cols * step * grid, lines * step * grid),
        name + " custom subsystem boundary, 0.32 mm circular contacts",
    )


def flex(ref, name, x, y, signals):
    pins = signals.split()
    lands = []
    for i, net in enumerate(pins):
        a = (i - (len(pins) - 1) / 2) * 0.5
        lands.append((i + 1, net, net, a, 0, 0.25, 1.0, 2 * i - len(pins) + 1, 12))
    # Separate shield tabs with short top-side escapes.
    for sign in (-1, 1):
        side = sign * (len(pins) * 0.25 + 1)
        for dy in (-0.7, 0.7) if ref == "J1" else (0,):
            lands.append(
                (
                    len(lands) + 1,
                    "SH",
                    "GND",
                    side,
                    dy,
                    0.6,
                    0.8,
                    round(side / grid) + sign * 3,
                    round(dy / grid),
                )
            )
    part(
        ref,
        name,
        "Display",
        x,
        y,
        lands,
        (len(pins) * 0.5 + 2, 3),
        "PinePhone 1.2b sheet 11 contact order. Generic 0.5 mm flex model",
    )


flex(
    "J1",
    "LCD24",
    53,
    -49,
    "LEDK LEDA GND LCD_ID VIO18 LCD_3V LCD_ID2 PD7 PD23 GND MDSI-CKN MDSI-CKP GND MDSI-D1P MDSI-D1N GND MDSI-D0P MDSI-D0N GND MDSI-D2P MDSI-D2N GND MDSI-D3P MDSI-D3N",
)
flex("J2", "TOUCH6", -10, -49, "GND PH1 PH0 TP_3V PH4 PH11")
module(
    "M1",
    "eMMC",
    50,
    18,
    "PC1 PC5 PC6 PC8 PC9 PC10 PC11 PC12 PC13 PC14 PC15 PC16 VCC-PC IO3V GND GND",
    4,
)
module(
    "M2",
    "PMIC_CHARGER",
    -50,
    65,
    "VBAT VBUS VSYS GND GND PL0 PL1 NMI RESET PWRKEY VDD-CPUX VDD-CPUXFB VDD-CPUS VDD-SYS VCC-DRAM CPVDD VCC-IO VCC-PC VCC-PD VCC-PE VCC-PG VCC-PL VCC-PLL VCC-RTC VCC-USB VCC-MDSI AVCC HVCC VDD-EFUSE RTC-VIO IO3V VIO18 LCD_3V TP_3V CAM_2V8 CAM_1V8 BAT_NTC VCC-HSIC VEE GND",
    8,
)
module("M3", "LED_BOOST", 70, -22, "VSYS PH10 PL10 LEDK LEDA GND", 3)
module(
    "M4",
    "WLAN_BT",
    59,
    -8,
    "PG0 PG1 PG2 PG3 PG4 PG5 PG6 PG7 PG8 PG9 PG10 PG11 PG12 PG13 PL2 PL3 PH6 X32KFOUT IO3V VCC-PG GND WIFI_RF",
)
module(
    "M5",
    "LTE_GNSS",
    -52,
    -71,
    "USB1-DP USB1-DM PB2 PB3 PB4 PB5 PB6 PB7 PH7 PH8 PC4 SIM_IO SIM_RST SIM_CLK SIM_VDD VBAT VBAT GND GND LTE_MAIN LTE_DIV GPS_RF",
    6,
    8,
)
module(
    "J3",
    "SIM_SD",
    -74,
    -27,
    "SIM_IO SIM_RST SIM_CLK SIM_VDD GND PF0 PF1 PF2 PF3 PF4 PF5 PF6 IO3V GND",
    4,
)
module(
    "J4",
    "USBC_PD",
    50,
    108,
    "USB0-DP USB0-DM VBUS GND PD6 PD8 PD9 PD10 PD11 PL8 PL11 HSDA HSCL HHPD HCEC HTX0N HTX0P HTX1N HTX1P HTX2N HTX2P HTXCN HTXCP VIO18 IO3V GND",
    9,
)
camera = (
    "PE0 PE1 PE2 PE3 PE4 PE5 PE6 PE7 PE8 PE9 PE10 PE11 PE12 PE13 CAM_2V8 CAM_1V8 GND "
)
module("J5", "Rear_Camera", 55, -83, camera + "PC0 PD3", 7)
module("J6", "Front_Camera", 55, -104, camera + "PE14 PE15", 7)
module("M6", "IMU_MAG_ALS", -34, -34, "PH2 PH3 PB0 PH5 IO3V GND", 3)
module(
    "M7",
    "Audio_PA",
    -5,
    64,
    "MICIN1P MICIN1N MICIN2P MICIN2N MIC-DET HBIAS MBIAS HPOUTL HPOUTR HP-DET HP-FB EAROUTP EAROUTN LINEOUTP_L LINEOUTN_R PC7 AVCC AGND GND SPK_P SPK_N MIC1 MIC2 VSYS",
    6,
)
module("J7", "Speaker_MIC", -9, 102, "SPK_P SPK_N MIC1 MIC2 GND")
module("J8", "Battery", -78, 38, "VBAT BAT_NTC GND", 3)
module("J9", "Keys_Haptic", 81, 36, "PWRKEY KEYADC PD2 VSYS GND", 2)
module("J10", "Service", -80, 93, "PB8 PB9 RESET FEL GND")
module("M8", "Flash_RGB", 18, -83, "PC3 PD24 PD18 PD19 PD20 VSYS GND", 4)
module("J11", "Cell_Ant", -78, -91, "GND LTE_MAIN GND LTE_DIV GND GPS_RF GND", 7)
module("J12", "Wifi_Ant", 81, -8, "GND WIFI_RF GND", 3)
module("M9", "Clock", 35, 51, "X24MIN X24MOUT X32KIN X32KOUT GND", 3)


def chip(ref, value, x, y, a, b):
    lands = [
        (1, "1", a, -grid, 0, 0.32, 0.34, -3, 0),
        (2, "2", b, grid, 0, 0.32, 0.34, 3, 0),
    ]
    part(
        ref,
        value + "_0201",
        "Passives",
        x,
        y,
        lands,
        (1.1, 0.58),
        value + " 0201",
        "Generic",
    )


for i, (x, y, a, b, v) in enumerate(
    [
        (-36, -10, "VCC-DRAM", "SVREF", "2k"),
        (-47, -10, "SVREF", "GND", "2k"),
        (-72, 23, "RAM_ZQ", "GND", "240R"),
        (-24, -18, "SZQ", "GND", "240R"),
        (-17, -29, "TP_3V", "PH1", "2k"),
        (-6, -29, "TP_3V", "PH0", "2k"),
        (43, -28, "LCD_ID", "GND", "8k2"),
        (53, -28, "VIO18", "LCD_ID", "10k5"),
        (48, 30, "PC6", "VCC-PC", "10k"),
        (59, 30, "PC16", "VCC-PC", "10k"),
        (-6, 43, "TEST", "GND", "0R"),
        (-17, 43, "JTAG-SEL0", "GND", "10k"),
        (-28, 43, "JTAG-SEL1", "GND", "10k"),
        (-39, 43, "AGND", "GND", "0R"),
    ],
    1,
):
    chip("R" + str(i), v, x, y, a, b)
caps = [("VCC-DRAM", "GND")] * 10 + [("CPVDD", "GND")] * 3 + [("SVREF", "GND")]
caps += [
    (n, "GND")
    for n in (
        "VDD-CPUX " * 6
        + "VDD-SYS " * 5
        + "VCC-PLL AVCC VCC-MDSI VCC-USB VCC-PC VCC-IO VCC-RTC VCC-PG VCC-PD VCC-PE VCC-PL VDD-CPUS VIO18 TP_3V LCD_3V VRA1 VRA2 VRP VDD-EFUSEBP"
    ).split()
]
caps.append(("CPN", "CPP"))
sites = [(x, y) for y in (-7, 31, 36) for x in (-63, -53, -43, -33)]
sites += [(-72, 0), (-72, 6)]
sites += [(x, y) for y in (-14, -20, 39) for x in (-12, -2, 8, 18, 28)]
sites += [(31, y) for y in (1, 6, 11, 16, 21, 26, 31)]
sites += [
    (15, 45),
    (25, 45),
    (10, -29),
    (21, -29),
    (32, -29),
    (6, 50),
    (-5, 50),
    (-16, 50),
    (-27, 50),
]
for i, (a, b) in enumerate(caps):
    chip("C" + str(i + 1), "100nF", *sites[i], a, b)

active = {n: v for n, v in nets.items() if len(v) > 1}
dump("library/parts.json", dict(version=1, parts=list(catalog.values())))
dump(
    "circuit.json",
    dict(
        parts=parts,
        nets=[
            dict(name=n, pins=v, role="ground" if n == "GND" else "bus")
            for n, v in active.items()
        ],
    ),
)
dump("placement.json", dict(parts=placement))
dump(
    "rules.json",
    dict(
        clearance="0.10mm",
        track_width="0.10mm",
        via_diameter="0.32mm",
        via_drill="0.15mm",
        fine_pitch=True,
        fab=dict(
            name="HDI study 100/100 um",
            min_track_width="0.1mm",
            min_clearance="0.1mm",
            min_drill="0.15mm",
            min_annular_ring="0.085mm",
            min_hole_to_hole="0.30mm",
        ),
    ),
)
names = [None] + list(active)
sites = defaultdict(list)
escapes, lines, edges = [], [], []
with (out / "pins.csv").open("w") as f:
    print("pin,net,x_mm,y_mm,via_x_mm,via_y_mm", file=f)
    for pin, n, x, y, u, v, sx, sy in pads:
        if n not in active:
            print(f"{pin},NC,{x:.4f},{y:.4f},,", file=f)
            continue
        print(f"{pin},{n},{x:.4f},{y:.4f},{u * grid:.4f},{v * grid:.4f}", file=f)
        esc = dict(pin=pin, via=[mm(u * grid), mm(v * grid)])
        if pin.split(".")[0] in ("J1", "J2") and sx == 0.25:
            esc["bends"] = [[mm(x), mm(y + 0.75)]]
        escapes.append(esc)
        sites[n].append((u, v))
        lines.append(f"{names.index(n)} {u} {v}")

# Prim tree on each multi-terminal net, using only existing via sites.
for net, points in sites.items():
    if net == "GND":
        continue
    seen = points[:1]
    rest = set(points[1:])
    while rest:
        dist, a, b = min((math.dist(a, b), a, b) for a in seen for b in rest)
        edges.append((dist, names.index(net), *a, *b))
        rest.remove(b)
        seen.append(b)

subprocess.run(
    ["rustc", "--edition", "2024", "-O", here / "channels.rs", "-o", out / "channels"],
    check=True,
)
paired = {}
for i, base in enumerate(
    (
        "MDSI-CK",
        "MDSI-D0",
        "MDSI-D1",
        "MDSI-D2",
        "MDSI-D3",
        "USB0-D",
        "USB1-D",
        "SCK",
        "SDQS0",
        "SDQS1",
        "SDQS2",
        "SDQS3",
    )
):
    for sign in ("P", "M" if base.startswith("USB") else "N"):
        paired[base + sign] = 3 + i % 8
edges.sort(key=lambda e: (0 if names[e[1]] in paired else 1, e))
for attempt in range(3):
    data = lines + [
        " ".join(map(str, (*e[1:], paired.get(names[e[1]], 0)))) for e in edges
    ]
    result = subprocess.run(
        [out / "channels", *map(str, limits)],
        text=True,
        input="\n".join(data),
        capture_output=True,
    )
    if result.returncode:
        sys.exit(result.stderr)
    tracks = []
    missed = []
    for e, row in zip(edges, result.stdout.splitlines(), strict=True):
        if row.startswith("FAIL"):
            missed.append(e)
            continue
        i, layer, *pts = map(int, row.split())
        tracks.append(
            dict(
                net=names[i],
                layer=layer,
                points=[
                    [mm(x * grid), mm(y * grid)] for x, y in zip(pts[::2], pts[1::2])
                ],
            )
        )
    print(
        "channel pass",
        attempt + 1,
        len(tracks),
        "routed, failed:",
        [names[e[1]] for e in missed],
    )
    if not missed:
        break
    edges = missed + [e for e in edges if e not in missed]
else:
    sys.exit("Channel routing did not converge")
(out / "channels").unlink()
dump("pairs.json", tune(paired, tracks, escapes, pads, grid, mm, limits, dense=compact))
dump("fanout.json", dict(escapes=escapes, tracks=tracks))
print(
    len(parts),
    len(pads),
    len(escapes),
    len(active),
    Counter(t["layer"] for t in tracks),
)


def run(*args, report=None):
    print(*args, flush=True)
    result = subprocess.run(
        [app, "do", project, "--library", lib, *args], text=True, stdout=subprocess.PIPE
    )
    if report:
        (out / (report + ".json")).write_text(result.stdout)
    if result.returncode:
        sys.exit(result.stdout[:1500] or result.returncode)
    return json.loads(result.stdout)


erc = run("circuit", "apply", out / "circuit.json", report="apply")["erc"]
expected = {p for p, n, *_ in pads if n not in active}
if (
    erc["errors"]
    or erc["warnings"]
    or erc["skipped_nets"]
    or erc["parts_without_symbol"]
    or set(erc["unconnected_pins"]) != expected
    or erc["checked_nets"] != len(active)
):
    sys.exit("ERC mismatch")
run("page", "go", "layout")
dump("outline.json", dict(width=mm(board_w), height=mm(board_h)))
run("board", "outline", str(board_w), str(board_h))
run("board", "layers", "12")
dump(
    "stack.json",
    dict(
        copper=["0.035mm"] + ["0.018mm"] * 10 + ["0.035mm"],
        dielectrics=["0.07mm"] * 5 + ["0.10mm"] + ["0.07mm"] * 5,
        finish="enig",
    ),
)
run("board", "stackup", out / "stack.json")
run("board", "rules", out / "rules.json")
run("board", "place", out / "placement.json")
run("board", "fanout", out / "fanout.json", report="routed")
for layer in (2, 11):
    name = f"plane{layer}.json"
    dump(
        name,
        dict(
            net="GND",
            layers=[layer],
            x="0mm",
            y="0mm",
            width=mm(board_w - 0.8),
            height=mm(board_h - 0.8),
            clearance="0.10mm",
            min_width="0.10mm",
            priority=0,
            why="BGA reference plane",
        ),
    )
    run("board", "zone", "add", out / name)
report = run("board", "check", "--all", report="check")
print(
    report["drc_errors_by_rule"],
    report["unrouted"],
    report["drc_warnings"],
    report["placement"],
)
if report["drc_errors"] or report["unrouted"] or any(report["placement"].values()):
    sys.exit("Check failed")
run("fab", out / "fab", report="export")
run("status", report="status")
run("board", "png", out / "layout.png")
center = positions["U1"] if compact else (0, 12)
run(
    "board",
    "png",
    out / "escape.png",
    "--around",
    *[mm(v * grid) for v in center],
    "20",
)
run("board", "png", out / "channels.png", "--layer", "3", "--around", "-6", "4", "38")
run("board", "png3d", out / "board.png", "--turn", "0", "76", "--closer", "1.02")

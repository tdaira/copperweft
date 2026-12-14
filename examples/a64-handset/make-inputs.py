#!/usr/bin/env python3
"""Writes the inputs of the A64 handset board from the pin tables in pins/.

    python3 examples/a64-handset/make-inputs.py

What it writes, next to itself: library-src/ (footprints, symbols, parts),
circuit.json, placement.json, rules.json and zones/*.json. They are committed;
run this again only after changing the circuit here.

The pin tables in pins/ are taken from the manufacturers' documents (each file
names its source and pages). Everything else in this file is this example's own:
which regulator feeds which rail, which port carries which interface, the
connectors and their pin orders, the values of the passives.
"""
import json
import os

HERE = os.path.dirname(os.path.abspath(__file__))
SRC = os.path.join(HERE, "library-src")
BY = "Copperweft example"


def mm(value):
    text = f"{value:.4f}".rstrip("0").rstrip(".")
    return f"{'0' if text in ('', '-0') else text}mm"


def load(name):
    with open(os.path.join(HERE, "pins", name)) as file:
        return json.load(file)


def dump(path, obj):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as file:
        json.dump(obj, file, indent=1)
        file.write("\n")


def footprint(name, obj):
    dump(os.path.join(SRC, "footprints", name + ".json"), obj)


def symbol(name, prefix, fp, pins, datasheet=None):
    obj = {"name": name, "reference_prefix": prefix, "value": name, "footprint": fp,
           "pins": [{"number": number, "name": label, "role": "passive", "side": "left"}
                    for number, label in pins]}
    if datasheet:
        obj["datasheet"] = datasheet
    dump(os.path.join(SRC, "symbols", name + ".json"), obj)


def part(mpn, maker, text, category, sym, fp, evidence, datasheet=None):
    obj = {"mpn": mpn, "manufacturer": maker, "description": text, "category": category,
           "symbol": sym, "footprint": fp, "origin": {"kind": "authored", "by": BY},
           "evidence": evidence}
    if datasheet:
        obj["datasheet"] = datasheet
    dump(os.path.join(SRC, "parts", mpn + ".json"), obj)


def pages(table, key):
    found = table["source"]["pages"].get(key) or []
    return found[0] if found else None


# --- the parts whose pins come from a datasheet -------------------------------

A64 = load("a64.json")
DDR = load("ddr3l.json")
EMMC = load("emmc.json")
AXP = load("axp803.json")
EG25 = load("eg25g.json")


def split_ball(ball):
    letters = ball.rstrip("0123456789")
    return letters, int(ball[len(letters):])


def array(table, land):
    """The lands of a ball grid array seen from the top: row A at the top (+y),
    column 1 at the left."""
    rows, columns = table["package"]["rows"], table["package"]["columns"]
    count = columns if isinstance(columns, int) else len(columns)
    pitch = table["package"]["pitch_mm"]
    pads = []
    for pin in table["pins"]:
        row, column = split_ball(pin["ball"])
        x = (column - (count + 1) / 2) * pitch
        y = ((len(rows) - 1) / 2 - rows.index(row)) * pitch
        pads.append({"name": pin["ball"], "x": mm(x), "y": mm(y), "width": mm(land),
                     "height": mm(land), "shape": "circle"})
    body = table["package"]["body_mm"]
    return {"kind": "pads", "body": [mm(body[0]), mm(body[1])], "pads": pads}


# A64: lands the size of the package's own pad opening (0.27 mm, p. 63)
footprint("FBGA396_15x15_P0.65", array(A64, 0.27))
symbol("A64", "U", "FBGA396_15x15_P0.65", [(p["ball"], p["name"]) for p in A64["pins"]],
       A64["source"]["url"])
part("A64", "Allwinner", "Quad-core Cortex-A53 application processor, FBGA-396", "mcu", "A64",
     "FBGA396_15x15_P0.65",
     [{"page": 62, "note": "Pin map (top view): 23 x 23 positions at 0.65 mm, 396 of them populated"},
      {"page": 63, "note": "Package: 15 x 15 mm, ball 0.30 mm, pad opening 0.27 mm; no land pattern is "
                            "given, the lands are the size of the pad opening"}],
     A64["source"]["url"])

# DDR3L: 96 balls at 0.8 mm; the datasheet asks for a land of 0.4 mm at most
footprint("FBGA96_9x13_P0.8", array(DDR, 0.4))
symbol("DDR3L_X16", "U", "FBGA96_9x13_P0.8", [(p["ball"], p["name"]) for p in DDR["pins"]],
       DDR["source"]["url"])
part("W634GU6NB", "Winbond", "4Gb DDR3L SDRAM, x16, 96-ball FBGA", "memory", "DDR3L_X16",
     "FBGA96_9x13_P0.8",
     [{"page": pages(DDR, "ballout"), "note": "Ball map; columns 4 to 6 hold no ball"},
      {"page": 161, "note": "Package: 9 x 13 mm, 0.8 mm pitch; 'PCB ball land suggested <= 0.4mm'"}],
     DDR["source"]["url"])

# eMMC: 153 balls at 0.5 mm. The datasheet gives no land; 0.25 mm for a 0.30 mm ball
footprint("FBGA153_11.5x13_P0.5", array(EMMC, 0.25))
symbol("EMMC_153", "U", "FBGA153_11.5x13_P0.5", [(p["ball"], p["name"]) for p in EMMC["pins"]],
       EMMC["source"]["url"])
part("EMMC16G-MW28", "Kingston", "16GB eMMC 5.1, 153-ball FBGA", "memory", "EMMC_153",
     "FBGA153_11.5x13_P0.5",
     [{"page": 13, "note": "Ball map (top view), JEDEC 153-ball; 43 of the 196 positions hold no ball"},
      {"page": 9, "note": "NC balls: 'Signals can be routed through these balls'"},
      {"page": 11, "note": "Package: 11.5 x 13 mm, 0.5 mm pitch, ball 0.30 mm; no land pattern is given, "
                            "the lands are 0.25 mm"}],
     EMMC["source"]["url"])

# AXP803: QFN-68, 0.4 mm. The terminal is 0.2 x 0.4 mm; the land reaches 0.2 mm past
# the body and 0.1 mm inside the terminal
footprint("QFN68_8x8_P0.4", {"kind": "qfn", "pins": 68, "pitch": "0.4mm", "body": ["8mm", "8mm"],
                              "pad_width": "0.2mm", "pad_length": "0.7mm", "row_spacing": "7.7mm",
                              "exposed_pad": ["5.49mm", "5.49mm"]})
symbol("AXP803", "U", "QFN68_8x8_P0.4", [(p["number"], p["name"]) for p in AXP["pins"]],
       AXP["source"]["url"])
part("AXP803", "X-Powers", "Power management IC: six buck converters, LDOs, charger, QFN-68", "pmic",
     "AXP803", "QFN68_8x8_P0.4",
     [{"page": 12, "note": "Pin map"},
      {"page": 87, "note": "Package: 8 x 8 mm, 0.4 mm pitch, terminal 0.2 x 0.4 mm, exposed pad "
                            "5.49 mm square (pin 69, ground); no land pattern is given"}],
     AXP["source"]["url"])

# EG25-G: the lands of Figure 46, moved to the centre of the module, y up
footprint("LGA144_EG25", {"kind": "pads", "body": ["32mm", "29mm"], "pads": [
    {"name": pad["pad"], "x": mm(pad["x_mm"] - 16.0), "y": mm(14.5 - pad["y_mm"]),
     "width": mm(pad["w_mm"]), "height": mm(pad["h_mm"])}
    for pad in EG25["package"]["pads_xy"]]})
ON_MODULE = {pad["pad"] for pad in EG25["package"]["pads_xy"]}
symbol("EG25-G", "U", "LGA144_EG25",
       [(p["number"], p["name"]) for p in EG25["pins"] if p["number"] in ON_MODULE],
       EG25["source"]["url"])
part("EG25-G", "Quectel", "LTE Cat 4 module with GNSS, LGA-144", "module", "EG25-G", "LGA144_EG25",
     [{"page": 90, "note": "Recommended footprint (Figure 46). Pads 73 to 84 are reserved and are not "
                            "drawn: the area under them is kept free"},
      {"page": 21, "note": "Pin assignment (Figure 2), from which the pad numbers are taken"}],
     EG25["source"]["url"])

# --- generic parts, written for this example ----------------------------------

GENERIC = [{"note": "A generic land pattern written for this example, not a manufacturer's part"}]


def fpc(pins):
    """A 0.5 mm flat-cable connector: one row of lands and two holding lands."""
    half = (pins - 1) * 0.25
    pads = [{"name": str(i + 1), "x": mm(-half + i * 0.5), "y": "0mm", "width": "0.3mm",
             "height": "1.2mm"} for i in range(pins)]
    for side in (-1, 1):
        pads.append({"name": "MP", "x": mm(side * (half + 1.6)), "y": "-2.4mm", "width": "1.6mm",
                     "height": "2mm"})
    name = f"FPC{pins}_P0.5"
    footprint(name, {"kind": "pads", "body": [mm(2 * half + 5), "5mm"], "pads": pads})
    symbol(name, "J", name, [(str(i + 1), f"P{i + 1}") for i in range(pins)] + [("MP", "MP")])
    part(name, "(generic)", f"{pins}-way 0.5 mm flat-cable connector", "connector", name, name, GENERIC)


for ways in (16, 24, 30):
    fpc(ways)


def generic(name, prefix, text, category, pads, pins, body):
    footprint(name, {"kind": "pads", "body": [mm(body[0]), mm(body[1])], "pads": [
        {"name": n, "x": mm(x), "y": mm(y), "width": mm(w), "height": mm(h)} for n, x, y, w, h in pads]})
    symbol(name, prefix, name, pins)
    part(name, "(generic)", text, category, name, name, GENERIC)


generic("USB_C_16P", "J", "USB Type-C receptacle, USB 2.0, 16 contacts", "connector",
        [("GND", -3.2, 0, 0.6, 1.2), ("VBUS", -2.4, 0, 0.6, 1.2), ("SBU2", -1.75, 0, 0.3, 1.2),
         ("CC1", -1.25, 0, 0.3, 1.2), ("DM", -0.75, 0, 0.3, 1.2), ("DP", -0.25, 0, 0.3, 1.2),
         ("DM", 0.25, 0, 0.3, 1.2), ("DP", 0.75, 0, 0.3, 1.2), ("SBU1", 1.25, 0, 0.3, 1.2),
         ("CC2", 1.75, 0, 0.3, 1.2), ("VBUS", 2.4, 0, 0.6, 1.2), ("GND", 3.2, 0, 0.6, 1.2),
         ("SH", -4.6, -1.2, 1.2, 2.0), ("SH", 4.6, -1.2, 1.2, 2.0), ("SH", -4.6, -5.0, 1.2, 1.8),
         ("SH", 4.6, -5.0, 1.2, 1.8)],
        [("GND", "GND"), ("VBUS", "VBUS"), ("CC1", "CC1"), ("CC2", "CC2"), ("DP", "D+"), ("DM", "D-"),
         ("SBU1", "SBU1"), ("SBU2", "SBU2"), ("SH", "SHELL")], (9.4, 7.5))
generic("MICROSD", "J", "microSD card socket", "connector",
        [(str(i + 1), -3.85 + i * 1.1, 0, 0.7, 1.5) for i in range(8)]
        + [("CD", 5.6, 0, 0.7, 1.5), ("SH", -7.0, -3.0, 1.4, 2.0), ("SH", 7.0, -3.0, 1.4, 2.0),
           ("SH", -7.0, -10.0, 1.4, 2.0), ("SH", 7.0, -10.0, 1.4, 2.0)],
        [("1", "DAT2"), ("2", "CD/DAT3"), ("3", "CMD"), ("4", "VDD"), ("5", "CLK"), ("6", "VSS"),
         ("7", "DAT0"), ("8", "DAT1"), ("CD", "DETECT"), ("SH", "SHELL")], (15, 14))
generic("NANOSIM", "J", "Nano-SIM card socket", "connector",
        [("C1", -2.54, 3.0, 1.0, 1.5), ("C2", 0, 3.0, 1.0, 1.5), ("C3", 2.54, 3.0, 1.0, 1.5),
         ("C5", -2.54, -3.0, 1.0, 1.5), ("C6", 0, -3.0, 1.0, 1.5), ("C7", 2.54, -3.0, 1.0, 1.5),
         ("CD", 5.6, 0, 1.0, 1.5), ("SH", -6.2, 0, 1.2, 2.4), ("SH", 7.6, 4.0, 1.2, 1.6)],
        [("C1", "VCC"), ("C2", "RST"), ("C3", "CLK"), ("C5", "GND"), ("C6", "VPP"), ("C7", "IO"),
         ("CD", "DETECT"), ("SH", "SHELL")], (14, 10))
generic("COAX_UFL", "J", "Miniature coaxial receptacle", "connector",
        [("1", 0, 1.5, 1.0, 1.0), ("2", -1.475, 0, 1.05, 2.2), ("2", 1.475, 0, 1.05, 2.2)],
        [("1", "SIG"), ("2", "GND")], (3, 3))
generic("BATTERY_3P", "J", "Battery connector, three contacts", "connector",
        [("1", -2.0, 0, 1.0, 2.5), ("2", 0, 0, 1.0, 2.5), ("3", 2.0, 0, 1.0, 2.5),
         ("MP", -4.2, -2.5, 1.4, 2.0), ("MP", 4.2, -2.5, 1.4, 2.0)],
        [("1", "BAT+"), ("2", "TS"), ("3", "BAT-"), ("MP", "MP")], (10, 6))
generic("TACT_2P", "SW", "Tactile switch, side push", "switch",
        [("1", -2.5, 0, 1.0, 1.5), ("2", 2.5, 0, 1.0, 1.5)], [("1", "A"), ("2", "B")], (4, 3))
generic("XTAL_3225_4P", "Y", "Crystal, 3.2 x 2.5 mm, four lands", "crystal",
        [("1", -1.1, -0.8, 1.4, 1.15), ("2", 1.1, -0.8, 1.4, 1.15), ("3", 1.1, 0.8, 1.4, 1.15),
         ("4", -1.1, 0.8, 1.4, 1.15)],
        [("1", "X1"), ("2", "GND"), ("3", "X2"), ("4", "GND")], (3.2, 2.5))
generic("XTAL_2012_2P", "Y", "Crystal 32.768 kHz, 2.0 x 1.2 mm", "crystal",
        [("1", -0.7, 0, 0.6, 1.1), ("2", 0.7, 0, 0.6, 1.1)], [("1", "X1"), ("2", "X2")], (2.0, 1.2))
generic("IND_2520", "L", "Power inductor, 2.5 x 2.0 mm", "inductor",
        [("1", -0.9, 0, 0.8, 2.0), ("2", 0.9, 0, 0.8, 2.0)], [("1", "1"), ("2", "2")], (2.5, 2.0))
generic("SOT23_NPN", "Q", "NPN transistor, SOT-23", "transistor",
        [("1", -0.95, -1.1, 0.6, 0.7), ("2", 0.95, -1.1, 0.6, 0.7), ("3", 0, 1.1, 0.6, 0.7)],
        [("1", "B"), ("2", "E"), ("3", "C")], (2.9, 1.3))
generic("SOT23_PMOS", "Q", "P-channel MOSFET, SOT-23", "transistor",
        [("1", -0.95, -1.1, 0.6, 0.7), ("2", 0.95, -1.1, 0.6, 0.7), ("3", 0, 1.1, 0.6, 0.7)],
        [("1", "G"), ("2", "S"), ("3", "D")], (2.9, 1.3))
footprint("HDR_1X03", {"kind": "pin_header", "pins": 3, "rows": 1, "pitch": "2.54mm", "drill": "1mm",
                        "pad": "1.7mm"})
symbol("HDR_1X03", "J", "HDR_1X03", [("1", "1"), ("2", "2"), ("3", "3")])
part("HDR_1X03", "(generic)", "Pin header, 1 x 3, 2.54 mm", "connector", "HDR_1X03", "HDR_1X03", GENERIC)
for size in ("0402", "0603", "0805", "1206"):
    footprint(f"CHIP_{size}", {"kind": "chip", "size": size})
    part(f"C-{size}", "(generic)", f"Ceramic capacitor, {size}", "capacitor", "C", f"CHIP_{size}", GENERIC)
    part(f"R-{size}", "(generic)", f"Resistor, {size}", "resistor", "R", f"CHIP_{size}", GENERIC)

# --- the circuit ---------------------------------------------------------------

parts, places, nets, roles = [], [], {}, {}


def add(ref, mpn, block, why, x, y, rotation=0, value=None, side=None, locked=True):
    entry = {"ref": ref, "part": mpn, "block": block, "why": why}
    if value:
        entry["value"] = value
    parts.append(entry)
    place = {"ref": ref, "x": mm(x), "y": mm(y), "rotation": rotation, "locked": locked}
    if side:
        place["side"] = side
    places.append(place)


def net(name, role, *pins):
    roles.setdefault(name, role)
    nets.setdefault(name, []).extend(pins)


counters = {}


def two_pin(prefix, mpn, value, block, why, x, y, first, second, rotation=0):
    counters[prefix] = counters.get(prefix, 0) + 1
    ref = f"{prefix}{counters[prefix]}"
    add(ref, mpn, block, why, x, y, rotation, value)
    for pin, name in (("1", first), ("2", second)):
        if name:
            net(name, roles.get(name, "digital"), f"{ref}.{pin}")
    return ref


def cap(value, size, rail, block, why, x, y, low="GND"):
    return two_pin("C", f"C-{size}", value, block, why, x, y, rail, low)


def res(value, first, second, block, why, x, y, size="0402"):
    return two_pin("R", f"R-{size}", value, block, why, x, y, first, second)


def grid(x0, y0, columns, dx=1.8, dy=1.4):
    """Positions of a block of small parts, row by row. The rows are far enough
    apart for a via between them."""
    index = 0
    while True:
        yield x0 + (index % columns) * dx, y0 - (index // columns) * dy
        index += 1


def balls(table, *names):
    return [p["ball"] for p in table["pins"] if p["name"] in names]


def numbers(table, *names):
    return [p["number"] for p in table["pins"] if p["name"] in names]


def a64(name):
    found = balls(A64, name)
    assert len(found) == 1, (name, found)
    return f"U1.{found[0]}"


def axp(name, which=None):
    found = numbers(AXP, name)
    assert found, name
    return [f"U5.{n}" for n in found] if which is None else f"U5.{found[which]}"


def eg(name):
    found = [n for n in numbers(EG25, name) if n in ON_MODULE]
    assert len(found) == 1, (name, found)
    return f"U6.{found[0]}"


SOC = (0.0, 20.0)
add("U1", "A64", "Processor", "The application processor", *SOC)
add("U2", "W634GU6NB", "Memory", "DRAM, byte lanes 0 and 1", -20, 24, 90)
add("U3", "W634GU6NB", "Memory", "DRAM, byte lanes 2 and 3", -20, 36, 90)
add("U4", "EMMC16G-MW28", "Storage", "eMMC on SDC2, four data lines", 20, 22)
add("U5", "AXP803", "Power", "Every rail of the board, and the charger", -6, -4, 90)
add("U6", "EG25-G", "Modem", "LTE modem and GNSS", 0, -40)

for name, role in (("GND", "ground"), ("PS", "power"), ("VBUS", "power"), ("VBAT", "power"),
                   ("VBAT_EXT", "power"), ("+3V3", "power"), ("+1V8", "power"),
                   ("VDD_CPUX", "power"), ("VDD_SYS", "power"), ("VCC_DRAM", "power"),
                   ("VCC_PL", "power"), ("AVCC_3V0", "power"), ("VCC_CSI", "power"), ("HVCC", "power"),
                   ("VCC_MDSI", "power"), ("VCC_PG", "power"), ("VCC_HSIC", "power"),
                   ("VDD_CPUS", "power"), ("VCC_RTC", "power"), ("USIM_VDD", "power")):
    roles[name] = role

# The processor's supplies. Which regulator feeds which rail is this example's choice;
# the voltages each rail accepts are in the A64 datasheet, Table 5-2
RAILS = {"VDD-CPUX": "VDD_CPUX", "VDD-SYS": "VDD_SYS", "VCC-DRAM": "VCC_DRAM", "VDD-CPUS": "VDD_CPUS",
         "VCC-IO": "+3V3", "VCC-USB": "+3V3", "VCC-PC": "+1V8", "VCC-PD": "+1V8", "CPVDD": "+1V8",
         "VCC-PE": "VCC_CSI", "VCC-PG": "VCC_PG", "VCC-PL": "VCC_PL", "VCC-PLL": "AVCC_3V0",
         "AVCC": "AVCC_3V0", "VDD-EFUSE": "AVCC_3V0", "VCC-RTC": "VCC_RTC", "VCC-HSIC": "VCC_HSIC",
         "VCC-MDSI": "VCC_MDSI", "HVCC": "HVCC", "GND": "GND", "AGND": "GND"}
for ball_name, rail in RAILS.items():
    net(rail, roles[rail], *[f"U1.{b}" for b in balls(A64, ball_name)])

# The regulators
net("PS", "power", *axp("IPSOUT"), *axp("VIN1"), *axp("VIN2"), *axp("VIN3"), *axp("VIN4"),
    *axp("VIN5"), *axp("VIN6"), *axp("ALDOIN"), *axp("DLDOIN"), *axp("ELDOIN"), *axp("FLDOIN"),
    *axp("VIN_CHG"))
net("VBUS", "power", *axp("VBUS"), *axp("ACIN"))
net("VBAT", "power", *axp("BATSENSE"))
net("VBAT_EXT", "power", *axp("LOADSENSE"))
net("GND", "ground", *axp("GND"), *axp("EP"), *axp("DC5SET"))
for out, rail in (("DCDC1", "+3V3"), ("DCDC2", "VDD_CPUX"), ("DCDC3", "VDD_CPUX"),
                  ("DCDC5", "VCC_DRAM"), ("DCDC6", "VDD_SYS"), ("ALDO1", "VCC_CSI"),
                  ("ALDO2", "VCC_PL"), ("ALDO3", "AVCC_3V0"), ("DLDO1", "HVCC"), ("DLDO2", "VCC_MDSI"),
                  ("DLDO4", "VCC_PG"), ("ELDO1", "+1V8"), ("FLDO1", "VCC_HSIC"), ("FLDO2", "VDD_CPUS"),
                  ("VCC_RTC", "VCC_RTC")):
    net(rail, "power", *axp(out))

# Buck converters: 1 uH each, and two 10 uF at the output (AXP803 datasheet, p. 19)
for index, (lx, rail, x, y, turn, why) in enumerate((
        ("LX1", "+3V3", 3.6, -7.0, 0, "DCDC1, 3.3 V"),
        ("LX2", "VDD_CPUX", -7.4, 3.8, 90, "DCDC2, one of the two phases of the processor core supply"),
        ("LX3", "VDD_CPUX", -4.6, 3.8, 90, "DCDC3, the other phase"),
        ("LX5", "VCC_DRAM", -9.0, -13.6, 180, "DCDC5, the memory supply"),
        ("LX6", "VDD_SYS", -3.4, -13.6, 0, "DCDC6, the processor's system supply"))):
    ref = f"L{index + 1}"
    add(ref, "IND_2520", "Power", why, x, y, turn, "1uH")
    net(lx, "power_switch_node", *axp(lx), f"{ref}.1")
    net(rail, "power", f"{ref}.2")
for x, y in ((7.4, -6.4), (7.4, -7.8)):
    cap("10uF", "0603", "+3V3", "Power", "Output capacitor of DCDC1", x, y)
for x, y in ((-12.4, -13.4), (-14.8, -13.4)):
    cap("10uF", "0603", "VCC_DRAM", "Power", "Output capacitor of DCDC5", x, y)

# The charger and the battery path (AXP803 datasheet, Figure 3-1)
add("L6", "IND_2520", "Power", "Charger inductor", -14.8, -6.4, 180, "1uH")
net("LX_CHG", "power_switch_node", *axp("LX_CHG"), "L6.1")
net("VBAT_EXT", "power", "L6.2")
two_pin("R", "R-0805", "10mR", "Power", "Battery current sense, between the charger and the battery",
        -21.0, -16.6, "VBAT_EXT", "VBAT")
add("Q3", "SOT23_PMOS", "Power", "Lets the battery feed the system rail", -16.5, -17.0)
net("N_BATDRV", "digital", *axp("N_BATDRV"), "Q3.1")
net("PS", "power", "Q3.2")
net("VBAT_EXT", "power", "Q3.3")
cap("10uF", "0603", "VBAT_EXT", "Power", "At the charger's output", -28.0, -16.6)
cap("10uF", "0603", "VBAT_EXT", "Power", "At the charger's output", -28.0, -18.2)
cap("1uF", "0402", "VBAT_EXT", "Power", "Across the sense resistor", -24.4, -18.4, "VBAT")
cap("10uF", "0603", "VBAT", "Power", "At the battery", -31.0, -22.0)
# Kept 2.5 mm off the regulator's pins: the pins of a 0.4 mm row need that to leave
for why, x, y in (("VIN1", 1.4, -9.6), ("VIN4", 1.4, -11.0), ("VIN2", -10.6, 3.0), ("VIN3", -12.9, 3.0),
                  ("VIN5", -14.4, 0.2), ("VIN6", -17.2, 0.2)):
    cap("10uF", "0603", "PS", "Power", f"Input capacitor of {why}", x, y)
for why, x, y in (("the system rail", -14.4, -1.6), ("the LDO inputs", -17.2, -1.6),
                  ("the LDO inputs", -14.4, -3.2), ("the charger's input", -17.2, -3.2)):
    cap("10uF", "0603", "PS", "Power", f"On {why}", x, y)
cap("4.7uF", "0603", "VBUS", "Power", "On the USB supply", -30.0, -26.0)
cap("4.7uF", "0603", "VBUS", "Power", "On the adapter input, tied to the USB supply", -30.0, -27.6)
spots = grid(1.8, -0.4, 1)
for rail in ("AVCC_3V0", "VCC_PL", "VCC_CSI"):
    cap("4.7uF", "0402", rail, "Power", "Output capacitor of the LDO", *next(spots))
spots = grid(-9.4, -10.8, 6)
for rail in ("+1V8", "VCC_HSIC", "VDD_CPUS", "VCC_PG", "VCC_MDSI", "HVCC"):
    cap("4.7uF", "0402", rail, "Power", "Output capacitor of the LDO", *next(spots))
cap("4.7uF", "0402", "VCC_RTC", "Power", "Output capacitor of the RTC LDO", -15.2, 3.0)
net("VREF", "analog_reference", *axp("VREF"))
cap("1uF", "0402", "VREF", "Power", "Reference bypass", 1.8, 1.0)
net("VINT", "power", *axp("VINT"))
cap("1uF", "0402", "VINT", "Power", "Internal supply bypass", -15.2, 4.4)

# Control of the regulator
net("RSB_SCK", "digital", a64("PL0"), *axp("SCK"))
net("RSB_SDA", "digital", a64("PL1"), *axp("SDA"))
res("2.2k", "RSB_SCK", "VCC_PL", "Power", "Pull-up of the regulator's bus", 4.0, 2.6)
res("2.2k", "RSB_SDA", "VCC_PL", "Power", "Pull-up of the regulator's bus", 5.8, 2.6)
net("PMIC_IRQ", "digital", a64("NMI"), *axp("IRQ"))
res("10k", "PMIC_IRQ", "VCC_RTC", "Power", "Pull-up of the open-drain interrupt", 7.6, 2.6)
net("RESET", "digital", a64("RESET"), *axp("PWROK"))
add("SW1", "TACT_2P", "Power", "Power key", 39.5, 40, 90)
net("PWRON", "digital", *axp("PWRON"), "SW1.1")
net("GND", "ground", "SW1.2")

# The processor's own parts
add("Y1", "XTAL_3225_4P", "Processor", "24 MHz", 11.6, 21.5, 90, "24MHz")
net("X24M_IN", "clock", a64("X24MIN"), "Y1.1")
net("X24M_OUT", "clock", a64("X24MOUT"), "Y1.3")
net("GND", "ground", "Y1.2", "Y1.4")
cap("18pF", "0402", "X24M_IN", "Processor", "Load capacitor", 11.4, 17.4)
cap("18pF", "0402", "X24M_OUT", "Processor", "Load capacitor", 11.4, 25.6)
add("Y2", "XTAL_2012_2P", "Processor", "32.768 kHz", 9.6, 31.0, 0, "32.768kHz")
net("X32K_IN", "clock", a64("X32KIN"), "Y2.1")
net("X32K_OUT", "clock", a64("X32KOUT"), "Y2.2")
cap("10pF", "0402", "X32K_IN", "Processor", "Load capacitor", 8.6, 33.0)
cap("10pF", "0402", "X32K_OUT", "Processor", "Load capacitor", 10.6, 33.0)
net("FEL", "digital", a64("FEL"))
res("10k", "FEL", "+3V3", "Processor", "Boot-select pull-up", 12.6, 33.0)
spots = grid(3.6, 10.0, 6)
for rail, value, why in (
        ("+3V3", "100nF", "VCC-IO"), ("+3V3", "100nF", "VCC-IO"), ("+3V3", "100nF", "VCC-USB"),
        ("+1V8", "100nF", "VCC-PC"), ("+1V8", "100nF", "VCC-PD"), ("+1V8", "1uF", "CPVDD"),
        ("VCC_CSI", "100nF", "VCC-PE"), ("VCC_PG", "100nF", "VCC-PG"), ("VCC_PL", "100nF", "VCC-PL"),
        ("AVCC_3V0", "100nF", "VCC-PLL"), ("AVCC_3V0", "1uF", "AVCC"), ("AVCC_3V0", "100nF", "VDD-EFUSE"),
        ("VCC_RTC", "100nF", "VCC-RTC"), ("VCC_HSIC", "100nF", "VCC-HSIC"),
        ("VCC_MDSI", "100nF", "VCC-MDSI"), ("HVCC", "100nF", "HVCC"), ("VDD_CPUS", "100nF", "VDD-CPUS")):
    cap(value, "0402", rail, "Processor", f"Decoupling of {why}", *next(spots))
net("RTC_VIO", "power", a64("RTC-VIO"))
cap("1uF", "0402", "RTC_VIO", "Processor", "Bypass of the internal RTC regulator", *next(spots))
net("CPVEE", "power", a64("CPVEE"), a64("VEE"))
cap("1uF", "0402", "CPVEE", "Processor", "Negative rail of the headphone amplifier", *next(spots))
net("CP_P", "analog_sense", a64("CPP"))
net("CP_N", "analog_sense", a64("CPN"))
cap("1uF", "0402", "CP_P", "Processor", "Charge pump flying capacitor", *next(spots), "CP_N")
for ball_name in ("VRA1", "VRA2", "VRP"):
    net(ball_name, "analog_reference", a64(ball_name))
    cap("1uF", "0402", ball_name, "Processor", "Audio reference bypass", *next(spots))
spots = grid(-26.0, 15.6, 8)
for _ in range(8):
    cap("100nF", "0402", "VDD_CPUX", "Processor", "Decoupling of the core supply", *next(spots))
spots = grid(-26.0, 12.0, 4, 2.4)
for _ in range(4):
    cap("10uF", "0603", "VDD_CPUX", "Power", "Output capacitor of DCDC2 and DCDC3", *next(spots))
spots = grid(-1.9, 10.2, 3)
for _ in range(6):
    cap("100nF", "0402", "VDD_SYS", "Processor", "Decoupling of the system supply", *next(spots))
cap("10uF", "0603", "VDD_SYS", "Power", "Output capacitor of DCDC6", -1.4, 7.2)
cap("10uF", "0603", "VDD_SYS", "Power", "Output capacitor of DCDC6", 1.0, 7.2)
spots = grid(-9.0, 32.6, 4)
for _ in range(6):
    cap("100nF", "0402", "VCC_DRAM", "Processor", "Decoupling of the memory interface", *next(spots))
cap("10uF", "0603", "VCC_DRAM", "Processor", "Bulk for the memory interface", -8.6, 29.6)

# DRAM: two x16 devices on the 32-bit bus; address and control go to both
for index, (ref, lanes, y) in enumerate((("U2", (0, 1), 24), ("U3", (2, 3), 36))):
    def ddr(name, ref=ref):
        found = balls(DDR, name)
        assert len(found) == 1, name
        return f"{ref}.{found[0]}"
    for half, lane in zip("LU", lanes):
        for bit in range(8):
            net(f"DDR_DQ{lane * 8 + bit}", "bus", a64(f"SDQ{lane * 8 + bit}"), ddr(f"DQ{half}{bit}"))
        net(f"DDR_DQS{lane}_P", "bus", a64(f"SDQS{lane}P"), ddr(f"DQS{half}"))
        net(f"DDR_DQS{lane}_N", "bus", a64(f"SDQS{lane}N"), ddr(f"DQS{half}#"))
        net(f"DDR_DM{lane}", "bus", a64(f"SDQM{lane}"), ddr(f"DM{half}"))
    for bit in range(15):
        name = {10: "A10/AP", 12: "A12/BC#"}.get(bit, f"A{bit}")
        net(f"DDR_A{bit}", "bus", ddr(name))
    for theirs, ours in (("BA0", "DDR_BA0"), ("BA1", "DDR_BA1"), ("BA2", "DDR_BA2"), ("CK", "DDR_CK_P"),
                         ("CK#", "DDR_CK_N"), ("CKE", "DDR_CKE"), ("CS#", "DDR_CS"),
                         ("RAS#", "DDR_RAS"), ("CAS#", "DDR_CAS"), ("WE#", "DDR_WE"),
                         ("ODT", "DDR_ODT"), ("RESET#", "DDR_RST"), ("VREFCA", "DDR_VREF"),
                         ("VREFDQ", "DDR_VREF")):
        net(ours, "analog_reference" if ours == "DDR_VREF" else "bus", ddr(theirs))
    net("VCC_DRAM", "power", *[f"{ref}.{b}" for b in balls(DDR, "VDD", "VDDQ")])
    net("GND", "ground", *[f"{ref}.{b}" for b in balls(DDR, "VSS", "VSSQ")])
    net(f"DDR_ZQ{index}", "analog_reference", ddr("ZQ"))
    res("240R", f"DDR_ZQ{index}", "GND", "Memory", "ZQ calibration, 240 ohm 1 %", -11.4, y + 2.4)
    spots = grid(-40.0, y - 3.4, 5)
    for _ in range(8):
        cap("100nF", "0402", "VCC_DRAM", "Memory", f"Decoupling of {ref}", *next(spots))
    cap("10uF", "0603", "VCC_DRAM", "Memory", f"Bulk for {ref}", -39.8, y - 6.4)
    cap("10uF", "0603", "VCC_DRAM", "Memory", f"Bulk for {ref}", -37.4, y - 6.4)
for bit in range(15):
    net(f"DDR_A{bit}", "bus", a64(f"SA{bit}"))
for theirs, ours in (("SBA0", "DDR_BA0"), ("SBA1", "DDR_BA1"), ("SBA2", "DDR_BA2"), ("SCKP", "DDR_CK_P"),
                     ("SCKN", "DDR_CK_N"), ("SCKE0", "DDR_CKE"), ("SCS0", "DDR_CS"), ("SRAS", "DDR_RAS"),
                     ("SCAS", "DDR_CAS"), ("SWE", "DDR_WE"), ("SODT0", "DDR_ODT"), ("SRST", "DDR_RST"),
                     ("SVREF", "DDR_VREF")):
    net(ours, "bus", a64(theirs))
net("DDR_SZQ", "analog_reference", a64("SZQ"))
res("240R", "DDR_SZQ", "GND", "Memory", "ZQ calibration of the processor's interface", -10.6, 14.0)
res("100R", "DDR_CK_P", "DDR_CK_N", "Memory", "Termination of the clock pair", -11.4, 30.4)
res("1k", "VCC_DRAM", "DDR_VREF", "Memory", "Reference divider", -30.0, 30.2)
res("1k", "DDR_VREF", "GND", "Memory", "Reference divider", -30.0, 28.8)
cap("100nF", "0402", "DDR_VREF", "Memory", "Reference bypass", -28.2, 30.2)
cap("100nF", "0402", "DDR_VREF", "Memory", "Reference bypass", -28.2, 28.8)


# eMMC on SDC2, four data lines (DAT4 to DAT7 are left open; the device pulls them up)
def emmc(name, which=0):
    return f"U4.{balls(EMMC, name)[which]}"


for theirs, ours in (("PC5", "CLK"), ("PC6", "CMD"), ("PC8", "DAT0"), ("PC9", "DAT1"), ("PC10", "DAT2"),
                     ("PC11", "DAT3"), ("PC16", "RST_n"), ("PC1", "DS")):
    net(f"EMMC_{ours.replace('_n', '')}", "bus", a64(theirs), emmc(ours))
# Routed through balls with no connection, as the datasheet allows: DAT3 leaves
# through B1, the internal regulator's pin through C1 and the ground of N2 through N1
net("EMMC_DAT3", "bus", "U4.B1")
net("EMMC_VDDI", "power", "U4.C1")
net("GND", "ground", "U4.N1", *[f"U4.{b}" for b in balls(EMMC, "VSS", "VSSQ")])
net("+3V3", "power", *[f"U4.{b}" for b in balls(EMMC, "VCC")])
net("+1V8", "power", *[f"U4.{b}" for b in balls(EMMC, "VCCQ")])
net("EMMC_VDDI", "power", emmc("VDDi"))
spots = grid(28.2, 27.0, 2, 2.4)
cap("2.2uF", "0603", "+3V3", "Storage", "eMMC core supply", *next(spots))
cap("100nF", "0402", "+3V3", "Storage", "eMMC core supply", *next(spots))
cap("2.2uF", "0603", "+1V8", "Storage", "eMMC interface supply", *next(spots))
cap("100nF", "0402", "+1V8", "Storage", "eMMC interface supply", *next(spots))
cap("1uF", "0402", "EMMC_VDDI", "Storage", "Bypass of the eMMC's internal regulator", *next(spots))
res("10k", "EMMC_CMD", "+1V8", "Storage", "Pull-up of the command line", *next(spots))

# The card socket on SDC0
add("J6", "MICROSD", "Storage", "microSD card", 18, -9)
for theirs, pin, ours in (("PF5", "1", "SD_D2"), ("PF4", "2", "SD_D3"), ("PF3", "3", "SD_CMD"),
                          ("PF2", "5", "SD_CLK"), ("PF1", "7", "SD_D0"), ("PF0", "8", "SD_D1"),
                          ("PF6", "CD", "SD_DET")):
    net(ours, "bus", a64(theirs), f"J6.{pin}")
net("+3V3", "power", "J6.4")
net("GND", "ground", "J6.6", "J6.SH")
cap("100nF", "0402", "+3V3", "Storage", "At the card socket", 28.5, -5.0)

# USB: port 0 to the receptacle, port 1 to the modem
add("J1", "USB_C_16P", "USB", "Charging and data", -36.0, -6, 270)
net("USB0_DP", "bus", a64("USB0-DP"), "J1.DP", *axp("DP"))
net("USB0_DM", "bus", a64("USB0-DM"), "J1.DM", *axp("DM"))
net("VBUS", "power", "J1.VBUS")
net("GND", "ground", "J1.GND", "J1.SH")
net("USB_CC1", "digital", "J1.CC1")
net("USB_CC2", "digital", "J1.CC2")
res("5.1k", "USB_CC1", "GND", "USB", "Marks the port as a device to the charger", -33.4, -3.0)
res("5.1k", "USB_CC2", "GND", "USB", "Marks the port as a device to the charger", -33.4, -4.4)
add("J2", "BATTERY_3P", "Power", "Battery", -35, -40, 270)
net("VBAT", "power", "J2.1")
net("BAT_TS", "analog_sense", *axp("TS"), "J2.2")
net("GND", "ground", "J2.3", "J2.MP")

# The modem
net("USB1_DP", "bus", a64("USB1-DP"), eg("USB_DP"))
net("USB1_DM", "bus", a64("USB1-DM"), eg("USB_DM"))
net("PS", "power", eg("USB_VBUS"))
net("VBAT", "power", *[f"U6.{n}" for n in numbers(EG25, "VBAT_BB", "VBAT_RF")])
net("GND", "ground", *[f"U6.{n}" for n in numbers(EG25, "GND", "USIM_GND") if n in ON_MODULE])
for theirs, ours in (("PD2", "RXD"), ("PD3", "TXD"), ("PD4", "RTS"), ("PD5", "CTS"), ("PD8", "STATUS"),
                     ("PD9", "W_DISABLE#"), ("PD10", "AP_READY"), ("PD11", "WAKEUP_IN"), ("PD12", "RI"),
                     ("PD13", "DTR"), ("PG12", "PCM_IN"), ("PG13", "PCM_OUT"), ("PG10", "PCM_SYNC"),
                     ("PG11", "PCM_CLK")):
    net(f"MODEM_{ours.replace('#', '')}", "digital", a64(theirs), eg(ours))
res("10k", "MODEM_STATUS", "+1V8", "Modem", "Pull-up of the open-drain status output", -24.0, -22.0)
for index, (pin, port, y) in enumerate((("PWRKEY", "PD6", -52.0), ("RESET_N", "PD7", -56.0))):
    ref = f"Q{index + 1}"
    add(ref, "SOT23_NPN", "Modem", f"Open-collector drive of {pin}", -24.0, y)
    net(f"MODEM_{pin}", "digital", eg(pin), f"{ref}.3")
    net("GND", "ground", f"{ref}.2")
    net(f"MODEM_{pin}_B", "digital", f"{ref}.1")
    net(f"MODEM_{pin}_EN", "digital", a64(port))
    res("4.7k", f"MODEM_{pin}_EN", f"MODEM_{pin}_B", "Modem", "Base resistor", -28.0, y + 0.7)
    res("47k", f"MODEM_{pin}_B", "GND", "Modem", "Keeps the transistor off at reset", -28.0, y - 0.7)
spots = grid(4.0, -22.6, 3)
for rail_why in ("the baseband supply", "the radio supply"):
    for value in ("100nF", "33pF", "10pF"):
        cap(value, "0402", "VBAT", "Modem", f"On {rail_why}", *next(spots))
cap("100uF", "1206", "VBAT", "Modem", "Reservoir of the baseband supply", 11.6, -22.6)
cap("100uF", "1206", "VBAT", "Modem", "Reservoir of the radio supply", 15.4, -22.6)
add("J9", "NANOSIM", "Modem", "SIM card", 33, -47)
net("USIM_VDD", "power", eg("USIM_VDD"), "J9.C1")
for theirs, pin, ours in (("USIM_RST", "C2", "USIM_RST"), ("USIM_CLK", "C3", "USIM_CLK"),
                          ("USIM_DATA", "C7", "USIM_DATA"), ("USIM_PRESENCE", "CD", "USIM_DET")):
    net(ours, "digital", eg(theirs), f"J9.{pin}")
net("GND", "ground", "J9.C5", "J9.SH")
spots = grid(24.0, -56.0, 3)
for name in ("USIM_RST", "USIM_CLK", "USIM_DATA"):
    cap("33pF", "0402", name, "Modem", "Filter at the card", *next(spots))
cap("100nF", "0402", "USIM_VDD", "Modem", "At the card", *next(spots))
res("15k", "USIM_DATA", "USIM_VDD", "Modem", "Pull-up of the card's data line", *next(spots))
for index, (pin, x, y, rx, ry) in enumerate((("ANT_MAIN", 24.0, -30.0, 19.0, -31.5),
                                             ("ANT_GNSS", 24.0, -37.0, 19.0, -38.5),
                                             ("ANT_DIV", 16.5, -58.5, 11.4, -57.0))):
    ref = f"J{10 + index}"
    add(ref, "COAX_UFL", "Modem", f"Antenna, {pin}", x, y)
    net(f"{pin}_M", "rf", eg(pin))
    net(pin, "rf", f"{ref}.1")
    net("GND", "ground", f"{ref}.2")
    res("0R", f"{pin}_M", pin, "Modem", "Place of the matching network", rx, ry)

# The display: MIPI DSI, the touch panel on TWI0, the backlight
add("J3", "FPC30_P0.5", "Display", "Display and touch panel", 37.5, 20, 270)
DSI = (("MDSI-D0N", 2), ("MDSI-D0P", 3), ("MDSI-D1N", 5), ("MDSI-D1P", 6), ("MDSI-CKN", 8),
       ("MDSI-CKP", 9), ("MDSI-D2N", 11), ("MDSI-D2P", 12), ("MDSI-D3N", 14), ("MDSI-D3P", 15))
for theirs, pin in DSI:
    net(theirs.replace("MDSI-", "DSI_"), "bus", a64(theirs), f"J3.{pin}")
for theirs, pin, ours in (("PD23", 17, "LCD_RST"), ("PD22", 18, "LCD_BL_PWM"), ("PH0", 19, "TP_SCL"),
                          ("PH1", 20, "TP_SDA"), ("PH4", 21, "TP_INT"), ("PH5", 22, "TP_RST"),
                          ("PD24", 29, "LCD_BL_EN")):
    net(ours, "digital", a64(theirs), f"J3.{pin}")
net("GND", "ground", *[f"J3.{pin}" for pin in (1, 4, 7, 10, 13, 16, 26, 30)], "J3.MP")
net("+1V8", "power", "J3.23")
net("+3V3", "power", "J3.24", "J3.25")
net("PS", "power", "J3.27", "J3.28")
res("2.2k", "TP_SCL", "+3V3", "Display", "Pull-up of the touch panel's bus", 33.0, 38.0)
res("2.2k", "TP_SDA", "+3V3", "Display", "Pull-up of the touch panel's bus", 33.0, 36.6)

# The camera: parallel CSI on port E
add("J4", "FPC24_P0.5", "Camera", "Camera module", 31, 3, 180)
CSI = (("PE4", 2, "D0"), ("PE5", 3, "D1"), ("PE6", 4, "D2"), ("PE7", 5, "D3"), ("PE8", 6, "D4"),
       ("PE9", 7, "D5"), ("PE10", 8, "D6"), ("PE11", 9, "D7"), ("PE0", 11, "PCLK"), ("PE1", 13, "MCLK"),
       ("PE2", 15, "HSYNC"), ("PE3", 16, "VSYNC"), ("PE12", 17, "SCK"), ("PE13", 18, "SDA"),
       ("PE14", 19, "RST"), ("PE15", 20, "PWDN"))
for theirs, pin, ours in CSI:
    net(f"CSI_{ours}", "bus", a64(theirs), f"J4.{pin}")
net("GND", "ground", *[f"J4.{pin}" for pin in (1, 10, 12, 14, 24)], "J4.MP")
net("VCC_CSI", "power", "J4.21", "J4.23")
net("+1V8", "power", "J4.22")
res("2.2k", "CSI_SCK", "VCC_CSI", "Camera", "Pull-up of the camera's bus", 40.6, 8.6)
res("2.2k", "CSI_SDA", "VCC_CSI", "Camera", "Pull-up of the camera's bus", 40.6, 7.2)

# Wireless module and low-speed lines, taken off the board
add("J5", "FPC30_P0.5", "Expansion", "SDIO, UART and the always-on port", 24, 8.8, 180)
EXP = (("PG0", 2, "SDC1_CLK"), ("PG1", 4, "SDC1_CMD"), ("PG2", 5, "SDC1_D0"), ("PG3", 6, "SDC1_D1"),
       ("PG4", 7, "SDC1_D2"), ("PG5", 8, "SDC1_D3"), ("PG6", 10, "UART1_TX"), ("PG7", 11, "UART1_RX"),
       ("PG8", 12, "UART1_RTS"), ("PG9", 13, "UART1_CTS"), ("PL2", 15, "PL2"), ("PL3", 16, "PL3"),
       ("PL4", 17, "PL4"), ("PL5", 18, "PL5"), ("PL6", 19, "PL6"), ("PL7", 20, "PL7"), ("PL8", 21, "PL8"),
       ("PL9", 22, "PL9"), ("PL10", 23, "PL10"), ("PL11", 24, "PL11"), ("PL12", 25, "PL12"),
       ("X32KFOUT", 26, "CLK_32K"))
for theirs, pin, ours in EXP:
    net(ours, "bus", a64(theirs), f"J5.{pin}")
net("GND", "ground", *[f"J5.{pin}" for pin in (1, 3, 9, 14, 30)], "J5.MP")
net("VCC_PG", "power", "J5.27")
net("VCC_PL", "power", "J5.28")
net("PS", "power", "J5.29")

# Audio, taken off the board
add("J7", "FPC16_P0.5", "Audio", "Earpiece, headset and microphones", 2, 37, 0)
AUDIO = (("HPOUTL", 2), ("HPOUTR", 3), ("HP-FB", 4), ("HP-DET", 5), ("MIC-DET", 6), ("HBIAS", 7),
         ("MBIAS", 8), ("MICIN1P", 9), ("MICIN1N", 10), ("MICIN2P", 11), ("MICIN2N", 12),
         ("EAROUTP", 13), ("EAROUTN", 14), ("LINEOUTP/L", 15))
for theirs, pin in AUDIO:
    net("AUD_" + theirs.replace("-", "_").replace("/L", ""), "analog_sense", a64(theirs), f"J7.{pin}")
net("GND", "ground", "J7.1", "J7.16", "J7.MP")

# Console
add("J8", "HDR_1X03", "Debug", "Serial console", 35, 50, 0)
net("UART0_TX", "debug", a64("PB8"), "J8.1")
net("UART0_RX", "debug", a64("PB9"), "J8.2")
net("GND", "ground", "J8.3")

used = [pin for pins in nets.values() for pin in pins]
assert len(used) == len(set(used)), sorted({p for p in used if used.count(p) > 1})
circuit = {"parts": parts, "nets": [{"name": name, "role": roles[name], "pins": pins}
                                    for name, pins in nets.items()]}
dump(os.path.join(HERE, "circuit.json"), circuit)
dump(os.path.join(HERE, "placement.json"), {"parts": places})

# --- the rules and the planes ----------------------------------------------------

dump(os.path.join(HERE, "rules.json"), {
    "clearance": "0.09mm", "track_width": "0.09mm", "via_diameter": "0.33mm", "via_drill": "0.2mm",
    "fine_pitch": True,
    # The supplies at the width of the signals: a wider track is searched on a grid of
    # its own, after the signals, and by then the pads of the decoupling capacitors are
    # walled in. What carries current here is on the planes of L5
    "roles": [{"role": "power", "clearance": "0.09mm", "track_width": "0.09mm"},
              {"role": "power_switch_node", "clearance": "0.09mm", "track_width": "0.09mm"}],
    "fab": {"name": "Eight layers, 0.09 mm line and space, 0.2 mm drill",
            "min_track_width": "0.09mm", "min_clearance": "0.09mm", "min_drill": "0.2mm",
            "min_annular_ring": "0.065mm", "min_edge_clearance": "0.2mm", "min_hole_to_hole": "0.25mm"}})

BOARD = (86.0, 124.0)
# Rectangles (x0, y0, x1, y1) on layer 5: each supply under what it feeds
PLANES = {
    "VCC_DRAM": [(-28.0, 18.0, -1.0, 42.0), (-42.0, -14.6, -27.6, 42.0), (-42.0, -14.6, -4.8, -12.4)],
    "VDD_CPUX": [(-27.2, 4.0, -3.3, 17.6)],
    "VDD_SYS": [(-2.9, -14.6, 2.6, 17.9), (-0.7, 17.5, 2.6, 22.5), (-3.6, -14.6, 2.6, -12.4)],
    "PS": [(-17.0, -12.0, -3.2, 3.6), (-27.2, -6.6, -17.0, 3.6)],
    "+3V3": [(2.9, -14.6, 42.0, 1.6), (9.5, 1.0, 42.0, 60.0), (2.9, 1.0, 9.6, 10.9)],
    "VBAT": [(-42.0, -60.5, 42.0, -15.0)],
}
zones = [{"net": "GND", "layers": [2], "x": "0mm", "y": "0mm", "width": mm(BOARD[0] - 1),
          "height": mm(BOARD[1] - 1), "clearance": "0.09mm", "min_width": "0.09mm",
          "why": "Ground plane, with the clearance of the rules so that it stays whole between the vias "
                 "under the arrays"}]
for name, rectangles in PLANES.items():
    for x0, y0, x1, y1 in rectangles:
        zones.append({"net": name, "layers": [5], "x": mm((x0 + x1) / 2), "y": mm((y0 + y1) / 2),
                      "width": mm(x1 - x0), "height": mm(y1 - y0), "clearance": "0.09mm",
                      "min_width": "0.09mm", "why": f"{name} under what it feeds"})
for stale in os.listdir(os.path.join(HERE, "zones")) if os.path.isdir(os.path.join(HERE, "zones")) else []:
    os.remove(os.path.join(HERE, "zones", stale))
for index, zone in enumerate(zones):
    dump(os.path.join(HERE, "zones", f"{index + 1:02d}-{zone['net'].strip('+')}.json"), zone)

print(f"{len(parts)} parts, {len(nets)} nets, {len(used)} pins connected, {len(zones)} zones")

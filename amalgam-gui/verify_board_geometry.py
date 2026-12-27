#!/usr/bin/env python3
"""Verify the logical -> SVG transform against the supplied board artwork.

The SVG contains the logical 45-unit lattice, then applies a group transform
of matrix(1.0405648,0,0,1.0405648,-24.338903,-24.338903) to the entire board
and intersection layer. The transformed positions are the visual truth used
by the GUI.
"""
import math
import re
import xml.etree.ElementTree as ET
from pathlib import Path

SVG = Path(__file__).parent / "assets" / "Board.svg"
NS = {"svg": "http://www.w3.org/2000/svg"}

LOGICAL_CENTER = 600.0
LOGICAL_SPACING = 45.0
A = 1.0405648
B = -24.338903
TOL = 0.02


def transform(x: float, y: float) -> tuple[float, float]:
    return A * x + B, A * y + B


def expected(coord: tuple[int, int]) -> tuple[float, float]:
    x, y = coord
    return transform(
        LOGICAL_CENTER + LOGICAL_SPACING * x,
        LOGICAL_CENTER - LOGICAL_SPACING * y,
    )


root = ET.parse(SVG).getroot()
assert root.attrib["width"] == "1200"
assert root.attrib["height"] == "1200"
assert root.attrib["viewBox"] == "0 0 1200 1200"

# Confirm the source SVG really contains the transform we rely on.
layer = next(e for e in root.iter() if e.attrib.get("id") == "layer-intersections")
intersection_group = list(layer)[0]
assert intersection_group.attrib.get("transform") == (
    "matrix(1.0405648,0,0,1.0405648,-24.338903,-24.338903)"
)

# Extract the logical board coordinate sets from the engine source data.
engine_root = Path(__file__).parents[1] / "amalgam-engine"
board_rs = (engine_root / "src" / "board.rs").read_text()

def parse_array(name: str):
    m = re.search(rf"pub const {name}: &\[\(i32, i32\)\] = &\[(.*?)\];", board_rs, re.S)
    if not m:
        raise AssertionError(f"Could not find {name} in board.rs")
    return [tuple(map(int, p)) for p in re.findall(r"\((-?\d+),\s*(-?\d+)\)", m.group(1))]

golden_engine = set(parse_array("GOLDEN_COORDS"))
standard_engine = set(parse_array("STANDARD_COORDS"))
all_engine = golden_engine | standard_engine
assert len(golden_engine) == 165, len(golden_engine)
standard_non_golden = standard_engine - golden_engine
assert len(standard_non_golden) == 292, len(standard_non_golden)
assert len(all_engine) == 457, len(all_engine)

# Extract actual intersection centers from the SVG *before* its group transform.
golden_group = next(e for e in root.iter() if e.attrib.get("id") == "golden-intersections")
svg_golden_raw = {
    (round(float(c.attrib["cx"]), 6), round(float(c.attrib["cy"]), 6))
    for c in golden_group
    if c.tag.endswith("circle")
    and c.attrib.get("fill", "").lower() == "#a58d20"
    and abs(float(c.attrib.get("r", "0")) - 4.05) < 0.01
}
assert len(svg_golden_raw) == 165, len(svg_golden_raw)

standard_group = next(e for e in root.iter() if e.attrib.get("id") == "standard-intersections")
svg_standard_raw = set()
for p in standard_group:
    if not p.tag.endswith("polygon") or p.attrib.get("fill", "").lower() != "#ada9a4":
        continue
    pts = [tuple(map(float, pair)) for pair in re.findall(r"(-?\d+(?:\.\d+)?),(-?\d+(?:\.\d+)?)", p.attrib.get("points", ""))]
    if len(pts) != 4:
        continue
    xs = [q[0] for q in pts]
    ys = [q[1] for q in pts]
    svg_standard_raw.add((round((min(xs) + max(xs)) / 2, 6), round((min(ys) + max(ys)) / 2, 6)))
assert len(svg_standard_raw) == 292, len(svg_standard_raw)

svg_all_raw = svg_golden_raw | svg_standard_raw
assert len(svg_all_raw) == 457
svg_all_transformed = {transform(x, y) for x, y in svg_all_raw}

# Each engine coordinate should map to one actual SVG intersection center.
def nearest_error(point, actual):
    return min(math.hypot(point[0] - q[0], point[1] - q[1]) for q in actual)

max_error = 0.0
for coord in all_engine:
    err = nearest_error(expected(coord), svg_all_transformed)
    max_error = max(max_error, err)
    assert err < TOL, (coord, expected(coord), err)

print("Board geometry verification passed.")
print(f"  Engine intersections: {len(all_engine)}")
print(f"  SVG intersections:    {len(svg_all_raw)}")
print(f"  SVG transform:        x'=1.0405648*x-24.338903; y'=1.0405648*y-24.338903")
print(f"  Rendered spacing:     {LOGICAL_SPACING * A:.6f} px")
print(f"  Maximum center error:  {max_error:.6f} px")

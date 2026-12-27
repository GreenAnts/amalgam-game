import re
import sys
from pathlib import Path

# Defaults are relative to this script, not to whatever directory happens to
# be current, so this runs unmodified as checked in -- see
# verify_board_geometry.py in amalgam-gui/ for the same pattern. Override
# either path positionally if you're extracting from a different snapshot of
# the upstream JS reference: `python3 extract_board_data.py [in.js] [out.rs]`.
SCRIPT_DIR = Path(__file__).resolve().parent
DEFAULT_INPUT = SCRIPT_DIR / 'reference_Constants.js'
DEFAULT_OUTPUT = SCRIPT_DIR / 'board_data.rs'

input_path = Path(sys.argv[1]) if len(sys.argv) > 1 else DEFAULT_INPUT
output_path = Path(sys.argv[2]) if len(sys.argv) > 2 else DEFAULT_OUTPUT

with open(input_path) as f:
    text = f.read()

def extract_array(name):
    m = re.search(rf'export const {name}\s*=\s*\[(.*?)\n\];', text, re.S)
    if not m:
        raise SystemExit(f'could not find array {name}')
    body = m.group(1)
    coords = re.findall(r'"(-?\d+),(-?\d+)"', body)
    return [(int(x), int(y)) for x, y in coords]

def extract_lines(name):
    m = re.search(rf'export const {name}\s*=\s*\{{(.*?)\n\}};', text, re.S)
    if not m:
        raise SystemExit(f'could not find object {name}')
    body = m.group(1)
    entries = re.findall(r'"(-?\d+,-?\d+)":\s*\[(.*?)\]', body, re.S)
    result = []
    for key, listbody in entries:
        pts = re.findall(r'\{x:\s*(-?\d+),\s*y:\s*(-?\d+)\}', listbody)
        kx, ky = key.split(',')
        result.append(((int(kx), int(ky)), [(int(x), int(y)) for x, y in pts]))
    return result

golden = extract_array('GOLDEN_COORDS')
standard = extract_array('STANDARD_COORDS')
circle_start = extract_array('CIRCLE_START_COORDS')
square_start = extract_array('SQUARE_START_COORDS')
golden_lines = extract_lines('GOLDEN_LINES_MOVEMENT')

# --- sanity checks, done here in Python where they're cheap to verify ---
golden_set = set(golden)
standard_set = set(standard)
all_valid = golden_set | standard_set

print(f'GOLDEN_COORDS: {len(golden)} entries, {len(golden_set)} unique', file=sys.stderr)
print(f'STANDARD_COORDS: {len(standard)} entries, {len(standard_set)} unique', file=sys.stderr)
print(f'union (valid board coordinates): {len(all_valid)} unique', file=sys.stderr)
print(f'CIRCLE_START_COORDS: {len(circle_start)} unique={len(set(circle_start))}', file=sys.stderr)
print(f'SQUARE_START_COORDS: {len(square_start)} unique={len(set(square_start))}', file=sys.stderr)
print(f'GOLDEN_LINES_MOVEMENT: {len(golden_lines)} keys', file=sys.stderr)

# every key and every referenced neighbor in the golden-line graph must be a golden coordinate
line_dict = dict(golden_lines)
bad_key = [k for k, _ in golden_lines if k not in golden_set]
bad_neighbor = [(k, n) for k, vs in golden_lines for n in vs if n not in golden_set]
print(f'golden-line keys not in GOLDEN_COORDS: {bad_key}', file=sys.stderr)
print(f'golden-line neighbors not in GOLDEN_COORDS: {bad_neighbor}', file=sys.stderr)

# symmetry check: A->B implies B->A
asymmetric = []
for k, vs in golden_lines:
    for n in vs:
        if k not in line_dict.get(n, []):
            asymmetric.append((k, n))
print(f'asymmetric golden-line edges (A->B but not B->A): {asymmetric}', file=sys.stderr)

# overlap between the two setup regions (should be none)
overlap = set(circle_start) & set(square_start)
print(f'overlap between CIRCLE_START_COORDS and SQUARE_START_COORDS: {overlap}', file=sys.stderr)

# setup regions must be subsets of valid board coordinates
circle_outside = set(circle_start) - all_valid
square_outside = set(square_start) - all_valid
print(f'circle start coords not on board: {circle_outside}', file=sys.stderr)
print(f'square start coords not on board: {square_outside}', file=sys.stderr)

# --- emit Rust source ---
def fmt_tuple(t):
    return f'({t[0]}, {t[1]})'

def emit_coord_array(name, coords):
    items = ', '.join(fmt_tuple(c) for c in coords)
    return f'pub const {name}: &[(i32, i32)] = &[{items}];'

def emit_golden_lines(name, entries):
    lines = [f'pub const {name}: &[((i32, i32), &[(i32, i32)])] = &[']
    for key, pts in entries:
        pts_str = ', '.join(fmt_tuple(p) for p in pts)
        lines.append(f'    ({fmt_tuple(key)}, &[{pts_str}]),')
    lines.append('];')
    return '\n'.join(lines)

with open(output_path, 'w') as f:
    f.write('// Generated from reference_Constants.js (GOLDEN_COORDS, STANDARD_COORDS,\n')
    f.write('// GOLDEN_LINES_MOVEMENT, CIRCLE_START_COORDS, SQUARE_START_COORDS) by\n')
    f.write('// extract_board_data.py. Do not hand-edit -- regenerate instead.\n\n')
    # dedupe while preserving first-seen order, since GOLDEN_COORDS has intentional
    # internal duplicates (e.g. "0,6" appears both as a hub point and a spoke start)
    def dedupe(coords):
        seen = set()
        out = []
        for c in coords:
            if c not in seen:
                seen.add(c)
                out.append(c)
        return out

    f.write(emit_coord_array('GOLDEN_COORDS', dedupe(golden)) + '\n\n')
    f.write(emit_coord_array('STANDARD_COORDS', dedupe(standard)) + '\n\n')
    f.write(emit_coord_array('CIRCLE_START_COORDS', dedupe(circle_start)) + '\n\n')
    f.write(emit_coord_array('SQUARE_START_COORDS', dedupe(square_start)) + '\n\n')
    f.write(emit_golden_lines('GOLDEN_LINES', golden_lines) + '\n')

print(f'wrote {output_path}', file=sys.stderr)
print(
    "note: board.rs's committed GOLDEN_LINES is typed as &[GoldenLineRow], "
    "not the raw &[((i32, i32), &[(i32, i32)])] tuple type emitted above -- "
    "adjust the type on paste, this script does not know about that wrapper.",
    file=sys.stderr,
)

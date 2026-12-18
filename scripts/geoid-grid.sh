#!/bin/bash
# Make crates/alidian-core/src/crs/egm2008_ph.bin: EGM2008 geoid undulations
# over the Philippines (4..21 N, 116..127 E, every 2.5 minutes), taken from
# NGA's 2.5' grid as PROJ serves it (us_nga_egm08_25.tif on cdn.proj.org).
# Run inside WSL with PROJ 9 (cct) and python3:   bash scripts/geoid-grid.sh
# The file: 409 rows (south to north) of 265 values (west to east), each a
# little-endian u16 counting 2 mm steps above 8 m (see crs/geoid.rs): the
# undulation there runs from about 8.1 to 75.3 m, too wide for millimetres.
set -euo pipefail
cd "$(dirname "$0")/.."
export PROJ_NETWORK=ON
out=crates/alidian-core/src/crs/egm2008_ph.bin
tmp=$(mktemp -d)
python3 -I - "$tmp/nodes.txt" <<'PY'
import sys
with open(sys.argv[1], 'w') as f:
    for r in range(409):
        for c in range(265):
            # Exact multiples of 2.5' land on the grid's nodes.
            f.write(f"{116 + c / 24:.12f} {4 + r / 24:.12f} 0\n")
PY
cct -d 6 +proj=vgridshift +grids=us_nga_egm08_25.tif +multiplier=1 < "$tmp/nodes.txt" > "$tmp/n.txt"
python3 -I - "$tmp/n.txt" "$out" <<'PY'
import struct, sys
vals = [float(l.split()[2]) for l in open(sys.argv[1]) if l.strip()]
assert len(vals) == 409 * 265, len(vals)
BASE_M, STEP_M = 8.0, 0.002
lo, hi = min(vals), max(vals)
print(f"undulation {lo:.3f} .. {hi:.3f} m")
steps = [round((v - BASE_M) / STEP_M) for v in vals]
assert 0 <= min(steps) and max(steps) <= 65535, (min(steps), max(steps))
with open(sys.argv[2], 'wb') as f:
    f.write(struct.pack(f"<{len(steps)}H", *steps))
print(f"{sys.argv[2]}: {len(steps) * 2} bytes")
PY
rm -r "$tmp"

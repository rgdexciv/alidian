#!/bin/bash
# Download the public data the validation report is made from, into
# ~/validate inside WSL (its own disk: nothing is written to C:).
#   bash scripts/validation-data.sh            (inside WSL)
# ISPRS filter test (Sithole & Vosselman 2003): 15 reference samples, every
# point marked ground (0) or object (1). UP DREAM product samples (Buayan
# River Basin, Philippines): a classified LAS and its DTM as XYZ text.
set -euo pipefail
mkdir -p ~/validate
cd ~/validate
for url in \
  https://www.itc.nl/isprs/wgIII-3/filtertest/reference.zip \
  https://dream.upd.edu.ph/assets/sample-data/Classified-LAS.zip \
  https://dream.upd.edu.ph/assets/sample-data/DTM-XYZ.zip; do
  name=$(basename "$url")
  [ -s "$name" ] || curl -sSL --max-time 600 -o "$name" "$url"
  echo "$name: $(stat -c %s "$name") bytes"
  dir="${name%.zip}"
  mkdir -p "$dir"
  (cd "$dir" && unzip -oq "../$name")
done
find ~/validate -type f ! -name '*.zip' -printf '%s\t%p\n' | sort -k2 | head -40

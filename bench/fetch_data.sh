#!/bin/sh
# Descarga los datasets de benchmark desde su fuente (repo de tdoku,
# BSD-2-Clause) con commit y SHA-256 fijados. No redistribuimos los
# datasets: proceden de terceros (Kaggle, MagicTour, foro EnjoySudoku).
set -eu
cd "$(dirname "$0")/.."
COMMIT=af426180dc53aef89b82868e7b3fdfcf42165654
SHA256=9be0601c721ac4e702e3fe097576f025fcb99b216aabfe9dbea37cac43e6bc4f
URL="https://github.com/t-dillon/tdoku/raw/${COMMIT}/data.zip"
mkdir -p data
if [ ! -f data/data.zip ]; then
  curl -fL "$URL" -o data/data.zip
fi
echo "${SHA256}  data/data.zip" | sha256sum -c -
mkdir -p data/data
# Solo los dos datasets de la comparativa; el zip completo trae 371 MB.
unzip -o -j data/data.zip \
  'data/puzzles3_magictour_top1465' \
  'data/puzzles6_forum_hardest_1106' \
  -d data/data
ls -l data/data

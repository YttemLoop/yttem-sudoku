# Registro de experimentos (fases 19-32)

Manifiesto generado por `tools/build_experiments.py`; la versión máquina es `EXPERIMENTS.json` (hashes SHA-256 de datasets y resultados, métricas por solver).

## Fase 19

- **Hipótesis:** Bajar guesses (orden de valores por frecuencia + MRV relajado ampliado) aumenta la velocidad.
- **Comando:** `./target/release/yttem-sudoku --v19 4 -r 40 < data/data/puzzles6_forum_hardest_1106`
- **Versión reproducible:** sin flag propio (ver README)
- **Decisión:** rechazado como defecto: guesses Forum 106,8->94,9 pero velocidad -0,3/-2,2%; queda tras --v19
- **Resultados:** 2 JSON en `bench/` (fase19-forum.json, fase19-top1465.json)

## Fase 20

- **Hipótesis:** Gatear la vía guesses y abaratar el nodo (cola-recursión, biv 0,75, bump 1,010) gana en Forum sin perder en Top1465.
- **Comando:** `./target/release/yttem-sudoku --v20 16384 --v20biv 75 --v20bump 1010 -r 40 < data/data/puzzles6_forum_hardest_1106`
- **Versión reproducible:** --v20champ
- **Decisión:** aceptado: nuevo campeón (Forum +1,28/+1,29% en dos sesiones limpias, Top neutro)
- **Resultados:** 10 JSON en `bench/` (fase20-3solvers-extreme-dual.json, fase20-3solvers-extreme.json, fase20-3solvers-forum.json, fase20-3solvers-top1465.json, …)

## Fase 21

- **Hipótesis:** Throughput por lotes: SIMD entre puzzles, interleaving escalar e init SWAR acercan a 100x separando métricas.
- **Comando:** `./target/release/yttem-sudoku -r 40 < data/data/puzzles3_magictour_top1465`
- **Versión reproducible:** --v22champ (incluye 21-22)
- **Decisión:** aceptado parcial: init SWAR + parse stride integrados (Kaggle +28,6%); SIMD entre puzzles e interleaving rechazados en duros
- **Resultados:** 4 JSON en `bench/` (fase21-17clue.json, fase21-forum.json, fase21-kaggle.json, fase21-top1465.json)

## Fase 22

- **Hipótesis:** El escaneo hidden itera dígitos muertos; iterar solo dígitos con cajas dirty abarata el nodo.
- **Comando:** `./target/release/yttem-sudoku -r 40 < data/data/puzzles3_magictour_top1465`
- **Versión reproducible:** --v22champ
- **Decisión:** aceptado: nuevo campeón (+19% Top, +14% Forum en A/B bajo carga; guesses idénticos)
- **Resultados:** 2 JSON en `bench/` (fase22-forum.json, fase22-top1465.json)

## Fase 23

- **Hipótesis:** Mismo patrón en naked singles (sin bucle de dígitos muertos) y selección con reúso de agregados.
- **Comando:** `./target/release/yttem-sudoku -r 40 < data/data/puzzles3_magictour_top1465`
- **Versión reproducible:** sin flag propio (ver README)
- **Decisión:** aceptado: campeón ~99-101k/s Top, ~13,7k/s Forum en sesión limpia

## Fase 24

- **Hipótesis:** El prototipo SIMD entre puzzles integrado como --batch gana throughput en fáciles y ráfaga.
- **Comando:** `./target/release/yttem-sudoku --batch -j 4 < corpus/splits/yttem-easy.txt`
- **Versión reproducible:** sin flag propio (ver README)
- **Decisión:** aceptado opt-in: --batch (Kaggle 2,50M/s -j 4 ráfaga); defecto sigue escalar

## Fase 25

- **Hipótesis:** Fáciles lite64, gate de guesses en régimen adversarial y --spec especulativo mejoran cada métrica por separado.
- **Comando:** `./target/release/yttem-sudoku -r 40 < data/data/puzzles6_forum_hardest_1106`
- **Versión reproducible:** sin flag propio (ver README)
- **Decisión:** aceptado: nuevo campeón (guesses Forum 105,4->99,1); --spec opt-in

## Fase 26

- **Hipótesis:** Queda alguna palanca algorítmica >2% repetible en esta arquitectura.
- **Comando:** `python3 bench/bench.py --rounds 15 --solver 'yttem=./target/release/yttem-sudoku -r {repeat} {print}' --print-flag 'yttem=--print' --repeat 40 --dataset data/data/puzzles3_magictour_top1465`
- **Versión reproducible:** sin flag propio (ver README)
- **Decisión:** rechazado: techo demostrado; medición final de la noche sin cambios de defecto
- **Resultados:** 4 JSON en `bench/` (fase26-final-17clue.json, fase26-final-forum.json, fase26-final-kaggle.json, fase26-final-top1465.json)

## Fase 27

- **Hipótesis:** LTO thin + codegen-units=16 gana a LTO fat en el binario integrado.
- **Comando:** `cargo build --release  # perfil en Cargo.toml`
- **Versión reproducible:** sin flag propio (ver README)
- **Decisión:** aceptado: perfil de compilación actual (Top +2,3-3,3%, Forum +2,7-3,0%)
- **Resultados:** 3 JSON en `bench/` (fase27-thin-forum.json, fase27-thin-kaggle.json, fase27-thin-top.json)

## Fase 28

- **Hipótesis:** El código de la noche (batch/spec/easy/gate) es correcto y publicable tras auditoría.
- **Comando:** `cargo test --release && python3 tools/certify.py`
- **Versión reproducible:** --v28champ
- **Decisión:** aceptado: campeón fase 28 (103.972/s Top, 15.176/s Forum, 2,00x/2,61x tdoku misma sesión)
- **Resultados:** 4 JSON en `bench/` (fase28-final-17clue.json, fase28-final-forum.json, fase28-final-kaggle.json, fase28-final-top1465.json)

## Fase 29

- **Hipótesis:** Loop adversarial: los tableros extreme propios explotan el orden de valores por etiqueta de dígito; fail-first en régimen adversarial lo cierra.
- **Comando:** `python3 corpus/extreme_f29.py --seed 20261230`
- **Versión reproducible:** --v29champ
- **Decisión:** aceptado: nuevo campeón (extreme entrenamiento 1,92x, reserva 1,81x, neutros en ruido)
- **Generación:** `corpus/extreme_f29.py` semillas [] (detalle en `corpus/extreme_f29_summary.json`)
- **Resultados:** 11 JSON en `bench/` (fase29-17clue.json, fase29-extreme-dual.json, fase29-extreme-holdout.json, fase29-extreme-newholdout.json, …)

## Fase 30

- **Hipótesis:** Adversarios frescos contra la 29 explotan el peso del grado en el score de selección.
- **Comando:** `python3 corpus/extreme_f30.py --seed 20261234`
- **Versión reproducible:** --v30champ
- **Decisión:** aceptado: nuevo campeón (entrenamiento 3,25x, reserva 2,92x, guesses 38,7->9,7)
- **Generación:** `corpus/extreme_f30.py` semillas [] (detalle en `corpus/extreme_f30_summary.json`)
- **Resultados:** 21 JSON en `bench/` (fase30-17clue-b.json, fase30-17clue.json, fase30-extreme-dual.json, fase30-extreme-f29-holdout.json, …)

## Fase 31

- **Hipótesis:** Adversarios frescos contra la 30 invierten el fail-first de la 29; un sub-régimen con orden inverso lo cierra.
- **Comando:** `python3 corpus/extreme_f31.py --mode pure --seed 20261239`
- **Versión reproducible:** --v31champ
- **Decisión:** aceptado: nuevo campeón (entrenamiento 1,75x, reserva 2,02x, neutros en ruido, dual -5% declarado)
- **Generación:** `corpus/extreme_f31.py` semillas [20261239, 20261240, 20261242, 20261243] (detalle en `corpus/extreme_f31_summary.json`)
- **Resultados:** 12 JSON en `bench/` (fase31-17clue.json, fase31-extreme-dual.json, fase31-extreme-f29-holdout.json, fase31-extreme-f29-train.json, …)

## Fase 32

- **Hipótesis:** Adversarios contra la 31 explotan ambos lados del umbral; un régimen alt por rasgos raíz baratos lo cierra.
- **Comando:** `python3 corpus/extreme_f32.py --mode pure --seed 20261245`
- **Versión reproducible:** (defecto; --v31champ reproduce la 31)
- **Decisión:** aceptado: campeón actual (entrenamiento 1,48x, reserva 1,41x, neutros <=1%; extreme 4,17x la fase 28)
- **Generación:** `corpus/extreme_f32.py` semillas [20261245, 20261246, 20261247, 20261248] (detalle en `corpus/extreme_f32_summary.json`)
- **Resultados:** 23 JSON en `bench/` (fase32-17clue.json, fase32-cierre-17clue.json, fase32-cierre-extreme-dual.json, fase32-cierre-extreme.json, …)

## Datasets propios (hashes en EXPERIMENTS.json)

- `corpus/splits/yttem-easy.txt`: 1075 puzzles, sha256 `8df61852d89b0bcc…`
- `corpus/splits/yttem-extreme-dual.txt`: 39 puzzles, sha256 `65d6b1b05c147204…`
- `corpus/splits/yttem-extreme-f29-holdout.txt`: 66 puzzles, sha256 `dca193869c59aaa0…`
- `corpus/splits/yttem-extreme-f29-train.txt`: 68 puzzles, sha256 `9287cb2f0308d53b…`
- `corpus/splits/yttem-extreme-f29new-holdout.txt`: 26 puzzles, sha256 `a11ff576edeea4ec…`
- `corpus/splits/yttem-extreme-f29new-train.txt`: 25 puzzles, sha256 `7495780afc91f90b…`
- `corpus/splits/yttem-extreme-f30-holdout.txt`: 89 puzzles, sha256 `442fa97093fe024d…`
- `corpus/splits/yttem-extreme-f30-train.txt`: 88 puzzles, sha256 `ac6db83ad40a6699…`
- `corpus/splits/yttem-extreme-f31-holdout.txt`: 52 puzzles, sha256 `0dfde6a8fdd43d41…`
- `corpus/splits/yttem-extreme-f31-train.txt`: 53 puzzles, sha256 `eb08a5c897cfb213…`
- `corpus/splits/yttem-extreme-f32-holdout.txt`: 78 puzzles, sha256 `f894a347f3538407…`
- `corpus/splits/yttem-extreme-f32-train.txt`: 78 puzzles, sha256 `29c0ebbfcec28d8a…`
- `corpus/splits/yttem-extreme.txt`: 134 puzzles, sha256 `87895fe1e1ed3a4e…`
- `corpus/splits/yttem-hard.txt`: 552 puzzles, sha256 `c76915259a0bd9ff…`
- `corpus/splits/yttem-medium.txt`: 1465 puzzles, sha256 `272ec3ae6efd7ec6…`
- `corpus/splits/yttem-top375.txt`: 375 puzzles, sha256 `f859be4dc09eb246…`

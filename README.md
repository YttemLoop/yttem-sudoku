# YTTEM Sudoku

Solver de sudoku en Rust, desarrollado por fases medidas: cada técnica
se prototipa tras un flag, se mide A/B entrelazado contra el campeón
anterior en la misma sesión y solo se integra como defecto si gana de
forma repetible sin perder en el otro dataset. El historial completo,
con los fracasos incluidos, está en [PAPER.md](PAPER.md) y la
investigación de papers en [RESEARCH.md](RESEARCH.md).

**English summary:** a Rust Sudoku solver built in measured phases
(digit bitboards, band matching with PEXT, dom/wdeg weights, relaxed
MRV selection). In a head-to-head run on the same machine and session
(AMD Zen 4, 1 thread) it beat tdoku and Rust Sudoku; tdoku's published
figures come from clang on Intel, where it is much stronger, so this is
first among the measured solvers on that machine, not a world title.
See [bench/BENCHMARK.md](bench/BENCHMARK.md) for conditions and caveats.

## Campeón actual (fase 18)

Bitboards por dígito (`B[d]`: u128 de celdas candidatas por dígito,
`U`: u128 de no resueltas), naked singles por once/twice, hidden
singles solo en cajas sucias, matching perfecto de banda con PEXT
(subsume locked candidates), ramificación en celdas bivaluadas —con
admisión selectiva de trivaluadas— y desempate por grado + pesos
dom/wdeg por celda. Cero dependencias.

## Comparativa real (misma máquina y sesión, 1 hilo)

Mediana de 9 rondas entrelazadas con orden rotado, datasets completos,
soluciones verificadas con validador independiente. Máquina: AMD EPYC
9D25 (Zen 4); tdoku compilado con g++ 13.3 `-O3 -march=native` (sin
clang disponible); Rust con `target-cpu=native`.

| Solver | Top1465 (1.465 puzzles) | Forum Hardest (375 puzzles) |
|---|---:|---:|
| **YTTEM fase 18** | **83.126/s** | **11.973/s** |
| tdoku | 52.110/s | 5.787/s |
| Rust Sudoku | 45.371/s | 4.345/s |

Cautelas, sin las cuales la tabla engaña:

- tdoku publica 117.068/s y 12.908/s: es el mejor resultado entre
  varias plataformas y compiladores (clang en Intel Ice Lake entre
  ellas), donde su SIMD AVX-512 rinde al máximo. En esta máquina AMD
  con g++ rinde ~45 % de esa cifra. En Intel+clang probablemente
  recupera gran parte de su ventaja.
- Es **primero entre los tres medidos en esta máquina, no un título
  mundial**. SK_BFORCE2, JCZSolve y fsss2 no se midieron por no tener
  licencia clara.
- La máquina de medición varía ~10 % entre sesiones: la comparación
  válida es la entrelazada dentro de la sesión, no cifras absolutas
  entre días.

Protocolo, condiciones exactas y datos crudos en
[bench/BENCHMARK.md](bench/BENCHMARK.md). El workflow
`.github/workflows/benchmark.yml` repite la medición en GitHub Actions
y solo etiqueta la comparativa como comparable si el runner es Intel.

## Uso

```sh
cargo build --release
# puzzles de 81 caracteres por línea (1-9, 0 o . para vacío) por stdin
./target/release/yttem-sudoku --print < puzzles.txt
./target/release/yttem-sudoku -r 40 < puzzles.txt   # repetir lote (benchmark)
./target/release/yttem-sudoku -j 4 < puzzles.txt    # paralelismo por lotes
./target/release/yttem-sudoku --count < puzzles.txt # cuenta como resueltos solo los de solución única
./target/release/yttem-sudoku --help
```

La salida es un resumen por stderr (`puzzles=… solved=… guesses=…
rate=…/s`); con `--print`, una solución de 81 caracteres por línea en
stdout, en orden de entrada también con `-j`.

Notas de entrada: por línea se extraen los caracteres `0-9` y `.`
(separadores como espacios se ignoran); una línea debe dar exactamente
81 celdas o se descarta y se cuenta como inválida en stderr. Las
líneas de comentario sin 81 celdas se ignoran.

La build usa `target-cpu=native` (`.cargo/config.toml`): el binario se
adapta a la CPU donde se compila y **no es portable** a CPUs más
antiguas. Compila en cualquier arquitectura; fuera de x86_64 o sin
BMI2/AVX-512 rinde menos (hay fallbacks escalares y detección en
runtime para los modos SIMD experimentales).

## Modos históricos y experimentos

El fichero `src/main.rs` conserva los campeones de fases anteriores y
los experimentos descartados tras flags, como banco de pruebas
reproducible del paper: `--v15`, `--v14`, …, `--v8`, `--fase7`
reproducen campeones anteriores; `--v13logic` es el modo de menos
guesses (3,3/47,1 por puzzle); `--v16` nogoods+restarts (no pagó);
`--simd`, `--triad`, `--logic`, `--count` son categorías de fases
tempranas. Los flags `--v19*` son el banco de la fase 19, opt-in: esa fase
no produjo campeón (orden de valores por frecuencia + MRV relajado
ampliado baja los guesses de Forum un 11 %, 106,8→94,9, pero pierde
2,2/0,3 % de velocidad; medición final en `bench/fase19-*.json`),
así que el defecto sigue siendo el campeón fase 18, reproducible
también con `--v18champ`. Esto hace el fichero grande (~9.000
líneas); es deliberado y está documentado fase a fase en PAPER.md,
pero no es una librería: es un binario de benchmark.

## Corpus propio

`corpus/` contiene 5.300 tableros **generados por nosotros**
(semilla 20261225, solución única verificada por excavación con
conteo tope 2), clasificados con el índice de complejidad YCI
(0–100, multivariable: esfuerzo del campeón y del modo logic,
densidad, entropía, resistencia a singles y bivaluadas; pesos por
regresión ridge sobre log-tiempo, R² = 0,88). Incluye
`corpus.jsonl`/`corpus.csv`, splits por banda
(`splits/yttem-{easy,medium,hard}.txt` y `yttem-top375.txt`),
`analysis.json` y el generador reproducible `generate.py`.
Coherencia: la misma escala ordena Top1465 (YCI mediana 52,4) y
Forum Hardest (80,7) con Spearman YCI–tiempo 0,93/0,95 en datos no
generados por nosotros. Limitación honesta: ningún tablero propio
alcanza la banda extreme (máximo YCI 64,2); `yttem-top375` es lo
más duro que generamos, no un equivalente a Forum Hardest.
Detalle, fórmula y limitaciones en `corpus/README.md`. Los datos
propios se publican bajo CC BY 4.0. Los datasets
de tdoku no se incluyen en el corpus publicado: solo se usaron
para validar la escala y se descargan de su fuente (abajo).

## Datasets

No se redistribuyen: proceden de la colección de tdoku y de terceros
(Kaggle, MagicTour, foro EnjoySudoku…). Descárgalos de su fuente con
commit y hash fijados:

```sh
bench/fetch_data.sh   # deja data/data/puzzles3_* y puzzles6_*
```

## Licencia

El código se publica bajo licencia dual **MIT OR Apache-2.0**, a tu
elección: ver `LICENSE-MIT` y `LICENSE-APACHE`. Los datos del corpus
propio (`corpus/`) se publican bajo **CC BY 4.0** con atribución a
YTTEM Loop; ver `corpus/README.md`.

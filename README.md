# YTTEM Sudoku

Solver de sudoku en Rust, desarrollado por fases medidas: cada técnica
se prototipa tras un flag, se mide A/B entrelazado contra el campeón
anterior en la misma sesión y solo se integra como defecto si gana de
forma repetible sin perder en los demás datasets. El historial
completo, con los fracasos incluidos, está en [PAPER.md](PAPER.md) y
la investigación de papers en [RESEARCH.md](RESEARCH.md).

**English summary:** a Rust Sudoku solver built in 32 measured phases
(digit bitboards, band matching with PEXT, dom/wdeg weights, relaxed
MRV selection, an adversarial loop that mines boards the solver is
slow on and fixes the weakness). In head-to-head runs on the same
machine and session (AMD Zen 4, 1 thread) it beat tdoku and Rust
Sudoku; tdoku's published figures come from clang on Intel, where it
is much stronger, so this is first among the measured solvers on that
machine, not a world title. See [bench/BENCHMARK.md](bench/BENCHMARK.md)
for conditions and caveats.

## Campeón actual (fase 32)

Bitboards por dígito (`B[d]`: u128 de celdas candidatas por dígito,
`U`: u128 de no resueltas), naked singles por once/twice, hidden
singles solo en cajas sucias y solo dígitos con cajas dirty, matching
perfecto de banda con PEXT (subsume locked candidates), ramificación
en celdas bivaluadas —con admisión selectiva de trivaluadas— y
desempate por grado + pesos dom/wdeg por celda. Encima, tres capas
medidas: init SWAR/vectorial con camino lite para fáciles y gate de
guesses para duros (fases 21-25), LTO thin (fase 27) y el **loop
adversarial** (fases 29-32): recocido que genera tableros donde el
campeón vigente ramifica mucho, diagnóstico de la debilidad
(orden de valores por etiqueta → peso del grado → orden fail-first
invertido → orden determinista por régimen) y corrección con gates
de raíz de coste cero, validada siempre en reserva intacta y en los
datasets neutros. Modos opt-in: `--batch` (throughput SIMD entre
puzzles, gana en fáciles y en ráfaga) y `--spec N` (latencia
especulativa con pool de hilos). Cero dependencias.

## Comparativa real (misma máquina y sesión, 1 hilo)

Cierre del loop adversarial (fase 32, mediana de 11 rondas
entrelazadas, soluciones verificadas con validador independiente;
crudo en `bench/fase32-cierre-*.json` y `bench/fase32-tdoku-*.json`).
Máquina: AMD EPYC 9D25 (Zen 4); tdoku compilado con g++ 13.3
`-O3 -march=native` (sin clang disponible); Rust con
`target-cpu=native` y LTO thin.

| Dataset | YTTEM fase 32 | Fase 28 | tdoku |
|---|---:|---:|---:|
| Top1465 (1.465) | 99.525/s · 10,8 guesses | 102.376/s | 46.945/s · 8,95 g |
| Forum Hardest (375) | 14.752/s · 99,1 guesses | 14.924/s | 5.167/s · 109,9 g |
| extreme propio (134) | **222.200/s · 6,7 guesses** | 53.278/s · 40,4 g | 93.419/s · 5,55 g |
| extreme dual (39) | **158.191/s · 12,3 guesses** | 63.810/s · 38,8 g | — |
| Kaggle fáciles 20k | 1.243.764/s | 1.230.381/s | — |
| 17 pistas 20k | 209.774/s | 212.309/s | — |

En la medición final de la fase 28 (otra sesión) el campeón hizo
103.972/s en Top1465 y 15.176/s en Forum frente a 51.981/5.806 de
tdoku (2,00×/2,61×): la máquina varía ~10 % entre sesiones y la
comparación válida es la entrelazada dentro de la sesión. El corpus
extreme propio se generó optimizando contra nuestro solver, así que
está sesgado contra nosotros por construcción; el loop adversarial
convirtió ese sesgo en una ventaja de 4,17× sobre la fase 28 y
2,37× sobre tdoku en ese mismo corpus, con los neutros dentro de
~1-3 % de ruido entre sesiones.

Cautelas, sin las cuales la tabla engaña:

- tdoku publica 117.068/s y 12.908/s: es el mejor resultado entre
  varias plataformas y compiladores (clang en Intel Ice Lake entre
  ellas), donde su SIMD AVX-512 rinde al máximo. En esta máquina AMD
  con g++ rinde ~45 % de esa cifra. En Intel+clang probablemente
  recupera gran parte de su ventaja.
- Es **primero entre los medidos en esta máquina, no un título
  mundial**. SK_BFORCE2, JCZSolve y fsss2 no se midieron por no tener
  licencia clara. Nominalmente superamos los 86.535/s publicados de
  SK_BFORCE2 en Top1465 y quedamos a ~1,13× de tdoku publicado.
- Throughput por lotes y latencia especulativa son métricas
  distintas de la latencia monohilo: `--batch -j 4` llegó a
  2,33M/s en fáciles en ráfaga y `--spec 4` baja la mediana de
  Forum de ~72 a ~30 µs en ráfaga, pero ambos pierden en sostenido
  en la máquina de medición (cuota ~1,5 CPU). Por eso son opt-in.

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
./target/release/yttem-sudoku --batch < puzzles.txt # throughput SIMD (opt-in)
./target/release/yttem-sudoku --spec 4 < puzzles.txt # latencia especulativa (opt-in)
./target/release/yttem-sudoku --count < puzzles.txt # cuenta como resueltos solo los de solución única
./target/release/yttem-sudoku --help
```

La salida es un resumen por stderr (`puzzles=… solved=… guesses=…
rate=…/s`); con `--print`, una solución de 81 caracteres por línea en
stdout, en orden de entrada también con `-j`, `--batch` y `--spec`.
Un flag desconocido o un valor no numérico es error (exit 2), no se
ignora en silencio.

Notas de entrada: por línea se extraen los caracteres `0-9` y `.`
(separadores como espacios se ignoran) y se toman las primeras 81
celdas; las líneas con menos de 81 se ignoran. Es el parseo histórico
del binario de benchmark, determinista y consistente entre modos.

La build usa `target-cpu=native` (`.cargo/config.toml`): el binario se
adapta a la CPU donde se compila y **no es portable** a CPUs más
antiguas. Para un binario portable compila con
`RUSTFLAGS="-C target-cpu=x86-64-v2"`: los modos SIMD (`--batch`,
`--simd`) detectan AVX-512/BMI2 en runtime y caen a caminos
escalares, y el campeón da los mismos guesses sin AVX-512 en
compilación (verificado compilando genérico; no ejecutado en ARM).

## Modos históricos y experimentos

`src/main.rs` conserva los campeones de fases anteriores y los
experimentos descartados tras flags, como banco reproducible del
paper: `--v31champ`, `--v30champ`, `--v29champ`, `--v28champ`,
`--v20champ`, `--v18champ`, `--v15`, `--v14`, …, `--v8`, `--fase7`
reproducen campeones anteriores exactos; `--v13logic` es el modo de
menos guesses (3,3/47,1 por puzzle); `--v16` nogoods+restarts (no
pagó); `--simd`, `--triad`, `--logic`, `--count` son categorías de
fases tempranas; los flags `--v19*`/`--v20*`/`--v30*`/`--v31*`/
`--v32*` ajustan los bancos de sus fases. Esto hace el fichero grande
(~11.000 líneas con `src/batch.rs` y `src/spec.rs`); es deliberado y
está documentado fase a fase en PAPER.md, pero no es una librería: es
un binario de benchmark.

## Corpus propio

`corpus/` contiene tableros **generados por nosotros** con solución
única verificada (conteo tope 2): el piloto de 5.300 clasificado con
el índice de complejidad YCI (`corpus.jsonl`/`corpus.csv`, splits por
banda, `analysis.json`, generador reproducible `generate.py`), el
conjunto **extreme** de 134 tableros (YCI ≥ 65) generado por recocido
contra nuestro propio solver —sesgado contra nosotros, útil como
estrés y como cantera del loop adversarial, no como benchmark
neutral—, el subconjunto dual de 39 optimizado contra nosotros y
tdoku, y los splits adversariales por fase del loop
(`splits/yttem-extreme-f29*` … `f32*`, entrenamiento y reserva) con
sus scripts de búsqueda y resúmenes. Detalle, fórmula YCI, método,
sesgo y limitaciones en `corpus/README.md`. Los datos propios se
publican bajo CC BY 4.0. Los datasets de tdoku no se incluyen: solo
se usaron para validar la escala y se descargan de su fuente (abajo).

## Reproducibilidad y certificación

El registro formal de experimentos de las fases 19-32 —hipótesis,
comando, semilla, datasets con hash, versión reproducible, resultados
y decisión— está en [EXPERIMENTS.md](EXPERIMENTS.md) /
`EXPERIMENTS.json`, regenerable con
`python3 tools/build_experiments.py`.

Los generadores adversariales (`corpus/extreme_f29.py` …
`extreme_f32.py`) funcionan desde un clon limpio tras
`cargo build --release`: evalúan contra el solver del repo con el
flag del campeón de su fase (`--v28champ` … `--v31champ`, equivalentes
a los binarios congelados originales) y las réplicas Python exactas
están en `proto-f30/replica.py` y `proto-f32/replica32.py`.

Certificación del loop sin datasets de terceros:

```sh
cargo test --release        # guesses exactos campeones 28-32 en corpus
                            # propios, splits sin contaminación,
                            # unicidad y validez (tests/loop_certification.rs)
python3 tools/certify.py    # equivalencia réplica <-> flag, suelo de
                            # tasa amplio y smoke de los generadores
```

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

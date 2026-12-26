# Corpus YTTEM de tableros de sudoku

Base de datos propia de tableros de sudoku **generados por nosotros**,
clasificados con una escala de complejidad multivariable (índice
YTTEM, YCI), pensada para comparaciones y publicaciones con datos
propios y para contrastar la coherencia con los datasets de
referencia de tdoku (MagicTour Top1465 y Forum Hardest).

Piloto actual: **5.300 tableros** generados y clasificados
(semilla 20261225). Los 1.840 tableros de tdoku (Top1465 y Forum
Hardest) se clasificaron con la misma escala para validar la
coherencia (abajo), pero **no se redistribuyen en este paquete**:
son datos de terceros y se descargan de su fuente con
`../bench/fetch_data.sh`. Generador reproducible en `generate.py`
(stdlib de Python, sin dependencias).

## Método de generación

1. Rejilla completa aleatoria por backtracking MRV con orden de
   valores aleatorio (semilla por tablero, registrada en la BBDD).
2. Excavación de huecos en orden aleatorio: una pista solo se retira
   si el tablero sigue teniendo **solución única**, verificada con
   conteo de soluciones con tope 2 en cada excavación.
3. Estrategias para cubrir el espectro:
   - `easy-dig`: excavar hasta 38–45 pistas.
   - `medium-dig`: hasta 30–35 pistas.
   - `hard-dig`: hasta 24–28 pistas.
   - `minimal-dig`: excavar hasta que ninguna pista más pueda
     retirarse preservando la unicidad (~24 pistas de media).
   - `directed-dig`: excavación dirigida — tras bajar a 35 pistas,
     cada paso elige entre varias excavaciones válidas la que más
     resistencia a singles deja. Produce tableros sistemáticamente
     más duros que la excavación aleatoria, a ~4× su coste.
   - En las estrategias aleatorias, una fracción de tableros se
     excava con simetría rotacional de 180° (registrada por tablero).

Cada tablero guarda: puzzle, solución, semilla, estrategia,
simetría, pistas y todas las métricas de clasificación.

## Métricas por tablero

Medidas con nuestro solver (campeón fase 18 fijado con
`--v18champ`, modo de pocos guesses `--v13logic`) y cálculo
estructural propio:

| Métrica | Definición |
|---|---|
| `clues` / `empties` | pistas / huecos |
| `guesses_champ` | decisiones de ramificación del campeón fase 18 |
| `guesses_logic` | guesses con probing (`--v13logic`, casi el mínimo alcanzable) |
| `branch_nodes_lb` | cota inferior de nodos de ramificación (`guesses_champ + 1`) |
| `propagation_only` | 1 si el campeón resuelve sin ramificar (`guesses_champ = 0`) |
| `time_us_champ` | µs/tablero del campeón, mediana por repetición en un solo proceso (excluye parseo) |
| `root_candidates` | candidatos totales en la raíz |
| `root_entropy` / `mean_entropy` | Σ log₂\|candidatos\| en la raíz / media por hueco |
| `bivalue_root` | celdas bivaluadas en la raíz |
| `singles_resolved_frac` | fracción de huecos resueltos solo con naked+hidden singles |
| `solved_by_singles` | 1 si los singles bastan para resolverlo |

## Índice de complejidad YTTEM (YCI)

Escala 0–100, combinación de seis componentes normalizados a [0,1]:

- `effort_champ = log1p(guesses_champ) / log1p(150)`
- `effort_logic = log1p(guesses_logic) / log1p(80)`
- `density = empties / 64`
- `entropy = mean_entropy / log2(9)`
- `resistance = 1 − singles_resolved_frac`
- `bivalue = bivalue_root / empties`

```
YCI = 100 · Σ wᵢ · componenteᵢ
```

Los pesos **no están elegidos a ojo**: se ajustan por regresión
ridge de `log(time_us_champ)` sobre los componentes usando el
corpus propio + los dos datasets de tdoku (7.140 tableros,
R² = 0,88 sobre log-tiempo), con suelo 0,03 por componente para
que la escala siga siendo multivariable:

| Componente | Peso |
|---|---:|
| `effort_champ` | 0.448 |
| `effort_logic` | 0.127 |
| `density` | 0.124 |
| `entropy` | 0.242 |
| `resistance` | 0.030 |
| `bivalue` | 0.030 |

Bandas absolutas (ancladas a los datasets de referencia, no a
cuantiles del corpus propio):

| Banda | YCI | Referencia |
|---|---:|---|
| easy | < 20 | por debajo de Top1465 |
| medium | 20–40 | |
| hard | 40–65 | mediana de Top1465 ≈ 52,4 |
| extreme | ≥ 65 | mediana de Forum Hardest ≈ 80,7 |

Validación (Spearman YCI vs tiempo / vs guesses): propio
0,92 / 0,78, Top1465 0,93 / 0,97, Forum 0,95 / 0,95. El nº de
pistas por sí solo correlaciona mucho peor con los guesses
(−0,42 propio, +0,15 Top1465, +0,02 Forum), lo que justifica la escala multivariable.

## Contenido

- `corpus.jsonl` / `corpus.csv` — los 5.300 tableros propios con
  solución, semilla, estrategia y todas las métricas e YCI.
- `splits/yttem-{easy,medium,hard}.txt` — puzzles por banda en
  formato estándar de benchmark (tope 1.465 por banda, muestreo
  uniforme por YCI; la banda extreme quedó vacía en el piloto, ver
  limitaciones), y `splits/yttem-top375.txt` con los 375 más duros
  del corpus propio (tamaño comparable a Forum Hardest).
- `analysis.json` — distribuciones, correlaciones y coherencia
  (incluye los resúmenes agregados de Top1465/Forum usados para
  validar la escala; no contiene tableros de terceros).
- `generate.py` — generador + clasificador + análisis. Para
  regenerar necesita el solver compilado (`cargo build --release`
  en la raíz del repo) y, para la parte de coherencia, los datasets
  de tdoku descargados con `../bench/fetch_data.sh` en
  `../data/data/`. La BBDD SQLite y los exports de tdoku clasificado
  se generan localmente y no se incluyen en el paquete.

Tamaños del piloto por banda: easy 1.075 · medium 3.673 · hard 552 · extreme 0. Splits:
easy 1.075 · medium 1.465 · hard 552 · extreme 0 · top375 375.

## Coherencia con los datasets de tdoku

La misma escala, aplicada sin reajustar a los datasets ajenos,
ordena igual de bien que en el corpus propio:

| Corpus | n | YCI mediana | guesses mediana | µs mediana | Spearman YCI–tiempo | Spearman YCI–guesses |
|---|---:|---:|---:|---:|---:|---:|
| Propio (YTTEM) | 5.300 | 24,9 | 0 | 1,5 | 0,92 | 0,78 |
| Top1465 | 1.465 | 52,4 | 8 | 4,8 | 0,93 | 0,97 |
| Forum Hardest | 375 | 80,7 | 94 | 39,9 | 0,95 | 0,95 |

- El orden de dificultad entre datasets coincide con el esperado y
  con las cifras ya medidas en `bench/BENCHMARK.md`: propio <
  Top1465 < Forum, tanto en YCI como en guesses y tiempo de
  nuestro solver, y tdoku también rinde mucho peor en Forum que
  en Top1465 (5.787 frente a 52.110 puzzles/s en esta máquina).
  A nivel de dataset (solo dos puntos ajenos) la coherencia es
  total; a nivel de tablero, el YCI ordena el tiempo con
  Spearman 0,93–0,95 en datos que no generamos.
- Distribución por bandas: Top1465 cae sobre todo en `hard`
  (1.180/1.465, con 106 `extreme`) y Forum en `extreme`
  (336/375), como cabía esperar de sus nombres.
- Dónde discrepa: dentro del corpus propio el YCI correlaciona
  menos con los guesses (0,78) que en los ajenos (0,95+), porque
  el 73 % de nuestros tableros se resuelven solo por propagación
  (guesses = 0) y ahí el índice ordena por estructura
  (entropía/densidad), no por ramificación. Es el comportamiento
  deseado para una escala publicable —distingue tableros que los
  guesses empatan a cero—, pero conviene saberlo.
- El nº de pistas apenas ordena la dificultad en datos ajenos
  (Spearman pistas–guesses: +0,15 en Top1465, +0,02 en Forum):
  publicar solo «tableros de N pistas» sería engañoso; de ahí la
  escala multivariable.

## Limitaciones (importante para publicar)

- **Sesgo del generador**: los tableros excavados al azar, incluso
  minimales o dirigidos, rara vez alcanzan la dureza de Forum
  Hardest, que es una selección extrema de años de búsqueda de la
  comunidad. En el piloto, ningún tablero propio alcanza la banda `extreme`
(YCI ≥ 65; máximo propio 64,2) y solo el 0,75 % supera la mediana
de Top1465; el máximo de guesses propio es 27 frente a una mediana
de 94 en Forum. La excavación dirigida mejora la cola (mediana YCI
34,3 frente a 26,9 de la minimal; 197/700 en banda `hard`), pero
cerrar la brecha con Forum exigiría búsqueda dirigida mucho más
larga (hill-climbing sobre guesses, selección entre millones de
candidatos), no solo excavar. El split `yttem-top375` es «lo más
duro que generamos», no un equivalente a Forum Hardest.
- El YCI mide dificultad **para nuestro solver** (y su familia de
  propagación: bitboards + matching de banda). Otro solver con otra
  propagación puede ordenar distinto, sobre todo en la zona media.
  Las correlaciones en datos ajenos (Top1465/Forum) miden cuánto
  se transfiere la escala, no una verdad universal.
- `time_us_champ` depende de la máquina; los guesses y las métricas
  estructurales no. Para publicar comparaciones entre solvers
  conviene usar guesses y YCI, y tiempos solo dentro de la misma
  sesión/máquina.
- La rejilla completa por backtracking MRV no muestrea uniformemente
  el espacio de rejillas; la excavación aleatoria tampoco muestrea
  uniformemente los puzzles minimales. Es un corpus de benchmark,
  no una muestra estadística del espacio de sudokus.

## Licencia

Los tableros generados y su clasificación son obra nuestra y se
publican bajo **CC BY 4.0** (uso libre con atribución a YTTEM
Loop), la licencia habitual de datasets de benchmark. El código del
solver va bajo licencia dual MIT OR Apache-2.0 (ver
`../LICENSE-MIT` y `../LICENSE-APACHE`). Los datasets de tdoku usados para validar la
escala siguen siendo de sus autores, no se incluyen y no se
relicencian.

## Escalar el corpus

```bash
# Piloto actual (5.300 tableros a escala 1.0)
nice -n 19 python3 generate.py build --seed 20261225

# ~100k tableros (escala ~19): coste estimado ~2,5 h en un núcleo con prioridad baja (el piloto tardó ~8 min con `nice -n 19` compartiendo VM; ~1,5–2 h sin contención), paralelizable por semilla
nice -n 19 python3 generate.py build --seed 20261225 --scale 19

# Recalcular índice/bandas/BBDD sin regenerar (necesita los
# raw_*.json de una ejecución build previa; no van en el paquete)
python3 generate.py analyze
```

El coste dominante es la excavación con verificación de unicidad
(la dirigida, ~4× la aleatoria); la clasificación son 3 ejecuciones
del solver por tablero. Para escalar en serio conviene paralelizar
por semilla entre procesos (cada tablero es independiente y su
semilla queda registrada).

# Corpus YTTEM de tableros de sudoku

Base de datos propia de tableros de sudoku **generados por nosotros**,
clasificados con una escala de complejidad multivariable (índice
YTTEM, YCI), pensada para comparaciones y publicaciones con datos
propios y para contrastar la coherencia con los datasets de
referencia de tdoku (MagicTour Top1465 y Forum Hardest).

Piloto actual: **5.300 tableros** generados y clasificados
(semilla 20261225), más los 1.840 tableros de tdoku clasificados
con la misma escala. Generador reproducible en `generate.py`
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

- `corpus.sqlite` — BBDD: tablas `puzzles` (propios),
  `external_puzzles` (tdoku clasificado), `meta` (semilla, pesos,
  análisis) y vista `band_summary`.
- `corpus.jsonl` / `corpus.csv` — export del corpus propio.
- `tdoku_classified.jsonl` / `.csv` — Top1465 y Forum Hardest con
  las mismas métricas e índice (datos de tdoku, solo clasificación).
- `splits/yttem-{easy,medium,hard,extreme}.txt` — puzzles por banda
  en formato estándar de benchmark (tope 1.465 por banda, muestreo
  uniforme por YCI), y `splits/yttem-top375.txt` con los 375 más
  duros del corpus propio (tamaño comparable a Forum Hardest).
- `analysis.json` — distribuciones, correlaciones y coherencia.
- `generate.py` — generador + clasificador + análisis.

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

## Tableros extreme propios (2026-12-26)

Búsqueda dirigida para cerrar la brecha de la banda `extreme`:
recocido simulado sobre el conjunto de pistas (`extreme_search.py`,
semillas 20261226–20261228), sembrado desde los tableros más duros
del piloto y luego desde el propio archivo. Mutaciones que preservan
la solución (intercambiar/retirar/añadir pistas tomadas de la
solución, perturbación + re-excavación), unicidad verificada con
`--count` (tope 2) en cada candidato, objetivo guesses del campeón
`--v18champ`, diversidad forzada (tope por solución origen y
distancia mínima de pistas). ~800.000 evaluaciones en un hilo con
`nice -n 19`. Una segunda fase dual (`extreme_dual.py`, semilla
20261229) optimizó `log1p(guesses_campeón)+log1p(guesses_tdoku)`
con tdoku como caja negra vía su librería compartida.

Resultado (`extreme.jsonl/.csv`, `splits/yttem-extreme.txt`,
resumen en `extreme_summary.json`): **134 tableros propios con
YCI ≥ 65** (mediana 67,9, máx 75,7; guesses campeón mediana 38,
media 40,2, máx 69; 22–26 pistas), unicidad y soluciones
verificadas, sin duplicados ni solape con el piloto.
`splits/yttem-top375.txt` pasa a ser los 375 propios más duros
(piloto + extreme); el anterior se conserva como
`splits/yttem-top375-pilot.txt`.

**Sesgo, explícito**: optimizar contra nuestro solver produce
tableros duros *para nosotros* mucho más que duros en general.
En la misma sesión/máquina: en `yttem-extreme` nuestro campeón
hace 40,2 guesses/puzzle a 50.613/s, pero tdoku solo 5,55
guesses/puzzle a 96.052/s; en Forum Hardest ambos sufren
(106,8 y 110,2 guesses; 11.716 y 5.324/s). El subconjunto dual
`splits/yttem-extreme-dual.txt` (39 tableros con guesses tdoku
≥ 8, media 13,6; campeón 38,7) es el más defendible para
benchmark entre solvers, y aun así está muy por debajo de la
dureza de Forum para tdoku. Conclusión honesta: tenemos extreme
propios según YCI, útiles como estrés de nuestro propagador y
como corpus propio, pero **no son un sustituto neutral de Forum
Hardest** para comparar solvers; para eso haría falta optimizar
contra varios solvers a la vez o selección entre millones de
candidatos sin optimizar contra ninguno.

### Re-evaluación con el campeón fase 28 (2026-12-26, fase 29)

¿Cambia el sesgo el campeón final de la noche (gate de guesses +
vía easy-lite; Top1465 103.972/s y 10,9 guesses, Forum 15.176/s
y 99,1 guesses, monohilo)? Medición entrelazada en la misma
sesión (`bench/bench.py`, 11 rondas + calentamiento, mediana;
tdoku caja negra vía `bench/wrap_tdoku.py`, binario nativo;
soluciones validadas de forma independiente, 134/134, 39/39 y
552/552; crudo en `bench/fase29-extreme.json`). Se incluye el
campeón anterior (`--v18champ`, el usado para generar el corpus)
en la misma sesión para atribuir el cambio sin ruido entre
sesiones:

| Split | n | YTTEM fase 28 | YTTEM v18 | tdoku | guesses Y/T |
|---|---:|---|---|---|---:|
| `yttem-extreme` | 134 | 53.557/s · 40,4 g | 51.948/s · 40,2 g | 111.855/s · 5,54 g | 7,29× |
| `yttem-extreme-dual` | 39 | 63.571/s · 38,8 g | 62.632/s · 38,7 g | 56.583/s · 13,64 g | 2,84× |
| `yttem-hard` (piloto) | 552 | 167.613/s · 5,5 g | 155.269/s · 5,5 g | 114.368/s · 2,64 g | 2,08× |

- **El sesgo queda prácticamente intacto.** En `yttem-extreme`
  la razón de guesses frente a tdoku pasa de 7,26× (v18, misma
  sesión) a 7,29×: el gate de guesses, que en Forum baja los
  guesses un 6 % (105,4→99,1), aquí no baja nada —los guesses
  suben ligeramente, 40,2→40,4— porque estos tableros se
  optimizaron contra la ramificación del campeón y su estructura
  no es la que el gate premia. La vía easy-lite ni siquiera se
  activa: los 134 extreme y los 39 dual tienen 22–26 pistas
  (<28, camino campeón siempre); en `hard` solo 19/552 llegan a
  ≥28 pistas.
- Lo que sí mejora es la velocidad bruta frente a v18 en la
  misma sesión: +3,1 % en extreme, +1,5 % en dual y +8,0 % en
  hard, con guesses iguales o casi. Eso estrecha la brecha de
  tasa en extreme de 2,15× (tdoku/v18) a 2,09× (tdoku/fase 28),
  un ~3 % relativo: el sesgo en tasa sigue siendo de ~2,1× a
  favor de tdoku en nuestro propio corpus extreme.
- En dual y en el `hard` del piloto (no optimizado contra el
  campeón, solo clasificado por YCI) YTTEM ya supera a tdoku en
  tasa (1,12× y 1,47×) pese a hacer 2,84× y 2,08× sus guesses:
  el sesgo de guesses persiste incluso sin optimización directa,
  porque el YCI que define las bandas pondera los guesses de
  nuestro solver (peso 0,448 de `effort_champ`).
- Contraste con corpus neutros (fase 28): en Forum nuestros
  guesses son *menores* que los de tdoku (99,1 frente a 110,6) y
  en Top1465 comparables (10,9 frente a 8,94). El 7,3× de
  extreme es, por tanto, sesgo de selección del corpus, no una
  regresión del solver; y ninguna mejora de la noche lo corrige,
  porque no era un problema del solver. La conclusión anterior
  se mantiene: extreme propios útiles como estrés y corpus
  propio, no como sustituto neutral de Forum Hardest.

### Loop adversarial fase 29: splits train/holdout y adversarios frescos

Para atacar el sesgo sin sobreajustar, el extreme existente se
dividió antes de diseñar la mejora en entrenamiento (68) y
reserva/holdout (66), estratificado por pertenencia al dual
(semilla 20261229): `splits/yttem-extreme-f29-train.txt` y
`splits/yttem-extreme-f29-holdout.txt` (guesses campeón fase 28:
40,4 y 40,3). Además se generaron adversarios frescos contra el
campeón fase 28 congelado (`extreme_f29.py`, recocido sobre pistas
preservando la solución, unicidad con `--count` tope 2, distancia
de pistas ≥4 frente a todo el extreme existente): semilla
20261230 desde el piloto archivó solo 2 tableros con ≥30 guesses
en 90.000 evaluaciones; semillas 20261231/20261232 desde el split
de entrenamiento archivaron 49 en 150.000 evaluaciones. Los 51
frescos (guesses fase 28 media 40,5, mín 30, máx 98;
`extreme_f29_all.jsonl`, resumen en `extreme_f29_summary.json`) se
dividieron 25/26 entrenamiento/reserva con semilla 20261233:
`splits/yttem-extreme-f29new-train.txt` (37,1 guesses) y
`splits/yttem-extreme-f29new-holdout.txt` (43,7). La reserva no se
usó para diseñar la mejora. Diagnóstico y resultado (orden de
valores por candidatos ascendentes gateado; extreme reserva
58.097→104.916/s y frescos reserva 61.945→124.226/s, neutros
dentro de ~1 %): ver README fase 29. El sesgo frente a tdoku se
reduce pero no desaparece: en extreme completo la fase 29 hace
93.637/s y 21,3 guesses frente a tdoku 107.276/s y 5,54 guesses
en la misma sesión.

## Licencia

Los tableros generados y su clasificación son obra nuestra y se
publican bajo **CC BY 4.0** (uso libre con atribución a YTTEM
Loop), que es la licencia habitual de datasets de benchmark y
maximiza que otros los usen y nos citen. Los
datasets de tdoku incluidos solo como clasificación
(`tdoku_classified.*`) siguen siendo de sus autores y no se
relicencian.

## Escalar el corpus

```bash
# Piloto actual (5.300 tableros a escala 1.0)
nice -n 19 python3 generate.py build --seed 20261225

# ~100k tableros (escala ~19): coste estimado ~2,5 h en un núcleo con prioridad baja (el piloto tardó ~8 min con `nice -n 19` compartiendo VM; ~1,5–2 h sin contención), paralelizable por semilla
nice -n 19 python3 generate.py build --seed 20261225 --scale 19

# Recalcular índice/bandas/BBDD sin regenerar
python3 generate.py analyze
```

El coste dominante es la excavación con verificación de unicidad
(la dirigida, ~4× la aleatoria); la clasificación son 3 ejecuciones
del solver por tablero. Para escalar en serio conviene paralelizar
por semilla entre procesos (cada tablero es independiente y su
semilla queda registrada).

### Loop adversarial fase 30: adversarios contra el campeón fase 29

Recocido contra el campeón fase 29 congelado (`extreme_f30.py`,
semillas 20261234/20261237, 400.000 evaluaciones, sembrado solo
desde los splits de entrenamiento de la fase 29, unicidad con
`--count` tope 2, distancia de pistas ≥4 frente a todo el corpus
existente y entre archivados): **177 tableros con ≥25 guesses**
del campeón 29 (media 38,7, mediana 33, máx 74, 22-25 pistas;
`extreme_f30_all.jsonl`, resumen en `extreme_f30_summary.json`),
divididos antes de diseñar en entrenamiento (88, 38,7 guesses) y
reserva/holdout (89, 38,6) estratificado por guesses con semilla
20261238: `splits/yttem-extreme-f30-train.txt` y
`splits/yttem-extreme-f30-holdout.txt`. Es decir, el recocido
contra la 29 sigue encontrando tableros muy duros para nosotros
(tdoku hace 3,26 guesses en el train f30): el sesgo de selección
se renueva con cada campeón y estos splits son el estrés vigente,
no un benchmark neutral. Diagnóstico y resultado (selección
reponderada degree*1+bivp*2+5*w en el régimen elegible; f30
reserva 54.529→159.019/s, 38,6→10,6 guesses, neutros dentro de
~1 %): ver README fase 30.

### Loop adversarial fase 31: adversarios contra el campeón fase 30

Recocido contra el campeón fase 30 congelado (`extreme_f31.py`,
800.000 evaluaciones en cuatro corridas pure/boundary con semillas
20261239/20261240 desde los splits de entrenamiento y
20261242/20261243 desde el piloto hard; objetivo guesses del
campeón 30 vía réplica exacta, unicidad con `--count` tope 2,
distancia de pistas ≥4 frente a todo el corpus existente y entre
archivados): **105 tableros** (media 23,8 guesses del campeón 30,
mediana 22, máx 64, 23-25 pistas, 43 soluciones distintas;
`extreme_f31_all.jsonl`, resumen en `extreme_f31_summary.json`),
divididos antes de diseñar en entrenamiento (53, 23,6 guesses) y
reserva/holdout (52, 24,0) con semilla 20261244:
`splits/yttem-extreme-f31-train.txt` y `-holdout.txt`. El 91 % cae
dentro del régimen elegible (raíz ne2≈8, nu≈48) y solo 8 en la zona
frontera del gate: el sesgo se renueva dentro del régimen, no en su
borde. Diagnóstico y resultado (sub-régimen nu≤50 con houses_desc,
dw0 y e3; f31 reserva 75.340→152.519/s, 24,0→11,5 guesses, neutros
dentro de ~1 %): ver README fase 31.

### Loop adversarial fase 32: adversarios contra el campeón fase 31 (cierre)

Recocido contra el campeón fase 31 congelado (`extreme_f32.py`,
600.000 evaluaciones en cuatro corridas pure/mid/sub/pure con
semillas 20261245/20261246 desde los splits de entrenamiento y
20261247/20261248 desde el piloto hard; objetivo guesses del
campeón 31 vía réplica exacta, unicidad con `--count` tope 2,
distancia de pistas ≥4 frente a todo el corpus existente y entre
archivados): **156 tableros** (media 20,0 guesses del campeón 31,
mediana 19, máx 47, 23-25 pistas, 55 soluciones distintas;
`extreme_f32_all.jsonl`, resumen en `extreme_f32_summary.json`),
divididos antes de diseñar en entrenamiento (78, 20,2 guesses) y
reserva/holdout (78, 19,9) con semilla 20261249:
`splits/yttem-extreme-f32-train.txt` y `-holdout.txt`. El régimen
raíz se reparte sub (nu≤50) 93, medio (nu 51-56) 56 y fuera del
elegible 7: el sesgo se renueva a ambos lados del umbral del
sub-régimen de la fase 31. Diagnóstico y resultado (régimen alt
de raíz por cand/nu y grado medio, orden invertido y dw propio;
f32 reserva 76.897→108.141/s, 19,9→13,7 guesses, neutros dentro
de ~1 %): ver README fase 32, que cierra el loop con la tabla
final frente a la fase 28 (extreme completo 53.278→222.200/s,
40,4→6,7 guesses) y tdoku (93.419/s, 5,55 guesses).

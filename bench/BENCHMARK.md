# Comparativa en igualdad de condiciones (fases 18-32)

## Estado: ejecutada contra tdoku y Rust Sudoku (2026-12-25)

El usuario aprobó expresamente «compilar y ejecutar tdoku y Rust
Sudoku para el benchmark» y, tras el aviso de riesgo de ejecución
del sistema sobre el código clonado de Rust Sudoku, lo reconfirmó
literalmente: «Sí, sabiendo el aviso, compila y ejecuta Rust Sudoku
para el benchmark». Ambos se compilaron y midieron como cajas negras
fuera del repo, en una única sesión entrelazada de tres solvers
(fase 18c). fsss2, SK_BFORCE2 y JCZSolve siguen fuera por licencia
no clara (ver tabla abajo).

## Resultado real (misma máquina y sesión, 1 hilo)

Mediana de 9 rondas entrelazadas con orden rotado + 1 de
calentamiento, harness `bench/bench.py`, datasets completos,
soluciones de cada solver verificadas con validador independiente
(givens + 27 unidades: 1.465/1.465 y 375/375, sin error, en los
cuatro binarios). Sesión de tres solvers (fase 18c); crudo en
`bench/fase18c-top1465.json` y `bench/fase18c-forum.json`. La sesión
previa solo contra tdoku (fase 18b, 84.423/52.283 y 11.931/5.751)
queda en `bench/fase18b-*.json` y es coherente con esta.

| Solver | Top1465 puzzles/s (IQR) | µs/puzzle | Guesses/puzzle* | Forum puzzles/s (IQR) | µs/puzzle | Guesses/puzzle* |
|---|---:|---:|---:|---:|---:|---:|
| **YTTEM (fase 18)** | **83.126** [82.616, 83.432] | 12,0 | 10,9 | **11.973** [11.915, 12.142] | 83,5 | 106,8 |
| tdoku (`-march=native`) | 52.110 [51.868, 52.346] | 19,2 | 8,94 | 5.787 [5.761, 5.791] | 172,8 | 110,4 |
| Rust Sudoku (defecto) | 45.371 [44.895, 45.596] | 22,0 | no reporta | 4.345 [4.324, 4.394] | 230,1 | no reporta |
| Rust Sudoku (`unchecked_indexing`) | 45.578 [45.362, 45.773] | 21,9 | no reporta | 4.436 [4.418, 4.443] | 225,4 | no reporta |

*Guesses según la definición de cada solver (decisiones de
ramificación reportadas por él); no está garantizado que la unidad
sea idéntica entre implementaciones. Rust Sudoku es una biblioteca y
su API pública no expone contador de guesses: no se comparan.

**En esta máquina ganamos a tdoku por 1,60× en Top1465 y 2,07× en
Forum Hardest, y a Rust Sudoku por 1,83× y 2,76×.** tdoku, a su vez,
supera a Rust Sudoku por 1,15×/1,33× aquí. La variante documentada
`unchecked_indexing` de Rust Sudoku apenas mueve la aguja
(+0,5/+2,1 %). La estimación nominal anterior (tdoku a 1,39×/1,07×
por delante, con sus cifras publicadas de 117.068/12.908 en otro
hardware) se desviaba por completo: tdoku rinde aquí el 45 %/45 % de
su cifra publicada. Causas plausibles, no demostradas una a una: sus
cifras publicadas son con clang 11 en Intel Ice Lake, donde su SIMD
AVX-512 rinde al máximo; aquí compila g++ 13.3 (no hay clang++) sobre
AMD EPYC 9D25 (Zen 4, AVX-512 de doble ciclo). Nuestro solver, en
cambio, apenas usa SIMD ancho y rinde parecido en ambas máquinas
según la comparación indirecta. Conclusión honesta: **posición 1.º
entre los tres medidos en esta máquina; no es un título mundial** —
en Intel+clang tdoku probablemente recupera gran parte de su
ventaja, y SK_BFORCE2/JCZSolve/fsss2 no se pudieron medir por
licencia.

Condiciones exactas:

- tdoku: commit `af426180dc53aef89b82868e7b3fdfcf42165654`
  (2023-05-24), BSD-2-Clause, fuera del repo en
  un clon externo de tdoku. Build por su CMake:
  g++ 13.3.0 `-O3 -march=native` (variante: `-O3 -mavx512vl
  -mavx512bitalg`; otra variante `-mavx2` midió peor, 48.335/5.276 en
  cribado, y no entró en la tabla). Ejecución: su `run_benchmark -r 0
  -t 3 -w 1 -s tdoku <dataset>` vía `bench/wrap_tdoku.py`; repite el
  dataset internamente hasta el tiempo objetivo y reporta su propia
  tasa. Comprobación de robustez: con `-r 1 -v 0` (permutación y sin
  validación en calentamiento) midió 52.001/5.675 en cribado: sin
  cambio material. La variante SCC (`-DTDEV=ON`) **no compila** con
  g++ 13.3 en este commit (errores de nombres no declarados en
  `solver_dpll_triad_scc.cc`); no se parcheó código ajeno.
- Rust Sudoku (Emerentius/sudoku): commit `b3f8f469` (2023-12-04),
  AGPL-3.0, fuera del repo en
  un clon externo de Rust Sudoku. Es una biblioteca
  sin binario de benchmark: se midió con un driver propio mínimo
  (`bench/rust-sudoku-driver/`, solo API pública documentada en su
  readme: parse una vez, `solution()` repetido, checksum para que el
  compilador no elimine el trabajo), compilado release con el mismo
  perfil que YTTEM (opt-level 3, LTO fat, codegen-units 1,
  panic=abort) y `RUSTFLAGS="-C target-cpu=native"`, rustc 1.101.
  Configuración estándar = features por defecto; variante etiquetada
  con su feature documentada `unchecked_indexing` (sin comprobación
  de límites en el solver). Repeticiones por ronda: 100 (Top1465) /
  40 (Forum), ~3,2/3,5 s de wall por ronda. Su crate genera 2
  warnings con el rustc actual; no se tocó su código.
- YTTEM: binario release del repo, `target-cpu=native`, `-r 150`
  (Top1465) / `-r 100` (Forum) por ronda, ~2,6/3,1 s por ronda frente
  a ~4,9/7,1 s de wall por invocación de tdoku (incluye su
  calentamiento interno y pasadas completas que exceden el objetivo;
  la tasa es la interna de cada solver).
- Verificación de soluciones de tdoku: su ejemplo `solve 1`
  compilado contra `libtdoku_static.a` (`gcc -O3 -march=native`),
  salida filtrada por el wrapper y validada independientemente.

## Comparativa tres solvers x cuatro datasets (fase 20, 2026-12-26)

Misma máquina y sesión, 1 hilo, 11 rondas entrelazadas con orden
rotado + 1 de calentamiento, harness `bench/bench.py`, soluciones
de los tres solvers verificadas con el validador independiente en
cada dataset (1.465/375/134/39, sin error). YTTEM es el campeón
fase 20 ya integrado (biv 0,75, bump 1,010, cola-recursión);
tdoku `-march=native` vía wrapper (`-t 2 -w 0.5`); Rust Sudoku
configuración por defecto vía driver. Repeticiones por ronda:
`-r 40` Top1465/Forum, `-r 200` extreme, `-r 500` extreme-dual.
Crudo en `bench/fase20-3solvers-*.json`.

| Dataset | YTTEM f20 | tdoku | Rust Sudoku | Guesses YTTEM/tdoku |
|---|---:|---:|---:|---:|
| Top1465 (1.465) | **83.350/s** | 51.668/s | 45.756/s | 10,9 / 8,95 |
| Forum Hardest (375) | **12.087/s** | 5.836/s | 4.407/s | 105,4 / 110,3 |
| yttem-extreme (134) | 51.436/s | 108.993/s | **162.204/s** | 40,4 / 5,55 |
| yttem-extreme-dual (39) | 72.035/s | 55.766/s | **126.570/s** | 38,8 / 13,64 |

Rust Sudoku no reporta guesses (su API no expone contador).
Ratios: en los datasets ajenos ganamos a tdoku 1,61x (Top1465)
y 2,07x (Forum) y a Rust Sudoku 1,82x y 2,74x, coherente con la
fase 18c. En yttem-extreme perdemos contra tdoku por 2,12x y
contra Rust Sudoku por 3,15x; en extreme-dual ganamos a tdoku
1,29x pero Rust Sudoku nos gana 1,76x.

**Lectura honesta del sesgo:** yttem-extreme no es un benchmark
neutral: los tableros se generaron optimizando contra nuestro
propio solver (YCI>=65, esfuerzo del campeón), así que seleccionan
exactamente los tableros donde nuestro propagador/selección sufre
(40,4 guesses/puzzle) y donde otros propagadores apenas ramifican
(tdoku 5,55). Es un test de estrés sesgado contra nosotros, útil
para encontrar debilidades propias, no para ordenar solvers. El
dual (optimizado también contra tdoku) mitiga el sesgo —tdoku
sube a 13,64 guesses y pasamos a ganarle— pero no lo elimina:
Rust Sudoku, contra el que no se optimizó ninguno de los dos,
gana en ambos extreme con holgura, lo que sugiere que esos
tableros son en realidad fáciles para un propagador distinto del
nuestro. La ordenación defendible sigue siendo la de los
datasets ajenos (Top1465/Forum), con las cautelas de hardware y
compilador de arriba: 1.º entre los tres medidos en esta máquina,
no título mundial.

## Disponibilidad y licencias (verificado por búsqueda pública)

| Solver | Fuente pública | Licencia | ¿Medible si hay aprobación? |
|---|---|---|---|
| tdoku (T. Dillon) | github.com/t-dillon/tdoku | BSD-2-Clause | Sí: compilar y ejecutar para benchmark está permitido por la licencia. |
| Rust Sudoku (Emerentius) | github.com/Emerentius/sudoku | AGPL-3.0 | Sí, como caja negra; no incorporar su código al nuestro. Medido en la fase 18c compilando el crate directamente con cargo + `target-cpu=native` (su setup histórico en tdoku/other pedía clang 9/10/11, innecesario por esta vía). |
| fsss2 (M. Dobrichev, 2014-2015) | github.com/dobrichev/fsss2; fork de benchmark t-dillon/fsss2_bench como submódulo de tdoku | **Sin licencia clara encontrada** | No, salvo evidencia de licencia o permiso. Que tdoku lo incluya como submódulo no concede licencia. |
| SK_BFORCE2 (GPenet, 2018) | github.com/GPenet/SK_BFORCE2; fork t-dillon/SK_BFORCE2_bench | **Sin licencia clara encontrada** | No, salvo evidencia de licencia o permiso. Además hay referencias de foro a que sk_bforce podía romperse en Linux con optimizaciones y compilarse con `-O2`; si algún día se mide, esa desviación debe documentarse. |
| JCZSolve (Zhouyundong et al., 2012-2016) | zip de foro descargado/parcheado por `other/setup_jczsolve.sh` de tdoku | **Copyright no especificado** («Copyright unspecified and sources not directly included», tdoku/other) | No. |

Otros solvers con nombre propio en tdoku/other (norvig-sudoku, FSSS,
JSolve, bb_sudoku, LHL, gss…) quedan por debajo de los anteriores en
la tabla publicada; solo merecerían entrar si su licencia es clara y
para completar la tabla, no para decidir la posición de cabeza.

## Por qué antes «no se pudo compilar tdoku»

README decía que no se pudo compilar tdoku en esta máquina. Hoy consta:
git 2.43.0, cmake 3.28.3, g++ 13.3.0 y python3 presentes; **`clang++`
ausente**; cargo/rustc del toolchain habitual.
El setup de Rust Sudoku dentro de tdoku pedía clang 9/10/11, así que
una compilación «con todo» fallaría por ahí; el núcleo tdoku solo
necesita C++17/CMake. No consta que esa fuera la causa original; es la
explicación compatible con lo verificado hoy. CPU: AMD EPYC 9D25,
AVX2/BMI2/AVX-512, `nproc=4` con cuota sostenida ~1,5 CPU (fase 17).

## Protocolo (ejecutado para tdoku y Rust Sudoku)

Harness: `bench/bench.py` (en este repo). Trata cada solver como caja
negra: comando con plantillas `{repeat}`/`{print}`, dataset por stdin
en formato 81 caracteres, verificación previa de soluciones con
validador independiente (givens + 27 unidades), rondas entrelazadas
con orden rotado para neutralizar deriva/cuota, calentamiento,
mediana + IQR, wall y CPU time. Si un solver no emite resumen
`puzzles=… rate=…`, el harness lo cronometra desde fuera.

Condiciones fijadas:

- Misma máquina y sesión, 1 hilo, datasets completos:
  `puzzles3_magictour_top1465` (**1.465** puzzles) y
  `puzzles6_forum_hardest_1106` (**375** puzzles en el fichero; el
  «1106» es el nombre histórico del dataset, no su tamaño aquí).
- Compilación equivalente: C/C++ `-O3 -march=native`, Rust
  `target-cpu=native`; cualquier desviación (p. ej. `-O2`, ausencia de
  clang, setup especial) se documenta junto a la cifra.
- Código externo fuera del repo,
  con origen, commit, licencia y flags registrados aquí.
- Guesses solo si la definición es comparable entre solvers; si no,
  se dice y no se comparan.

## Línea base previa de la fase 18 (nuestro solver)

Línea base del campeón fase 15 con el harness nuevo, 1 hilo,
`-r 20`, mediana de 7 rondas entrelazadas: Top1465 **84.579/s**
(10,92 guesses), Forum Hardest **11.770/s** (112,56 guesses),
soluciones verificadas por el validador independiente. Coherente con
la cifra de cierre de la fase 15 (84.179/11.934) dentro de la deriva
entre sesiones (~10 %).

## Cierre del loop adversarial (fase 32, 2026-12-26)

Campeón fase 32 frente a fase 28 y tdoku caja negra, misma sesión
entrelazada (11 rondas, mediana, 1 hilo; crudo
`bench/fase32-cierre-*.json`, `bench/fase32-tdoku-*.json`):

| Dataset | Fase 28 | Fase 32 | Factor | tdoku |
|---|---:|---:|---:|---:|
| extreme completo (134) | 53.278/s · 40,4 g | **222.200/s · 6,7 g** | **4,17×** | 93.419/s · 5,55 g |
| extreme dual (39) | 63.810/s · 38,8 g | **158.191/s · 12,3 g** | **2,48×** | — |
| Top1465 (1.465) | 102.376/s · 10,9 g | 99.525/s · 10,8 g | 0,97× | 46.945/s · 8,95 g |
| Forum Hardest (375) | 14.924/s · 99,1 g | 14.752/s · 99,1 g | 0,99× | 5.167/s · 109,9 g |
| Kaggle 20k | 1.230.381/s | **1.243.764/s** | 1,01× | — |
| 17 pistas 20k | 212.309/s | 209.774/s | 0,99× | — |

El corpus extreme propio está sesgado contra nosotros por
construcción (generado optimizando contra nuestro solver); no es un
benchmark neutral entre solvers, es el estrés que alimentó el loop
adversarial de las fases 29-32. En la medición final de la fase 28
(otra sesión) el campeón hizo 103.972/s en Top1465 y 15.176/s en
Forum frente a 51.981/5.806 de tdoku (2,00×/2,61×; crudo
`bench/fase28-final-*.json`). Datos crudos de todas las fases
20-32 en `bench/fase2*.json` y `bench/fase3*.json`.

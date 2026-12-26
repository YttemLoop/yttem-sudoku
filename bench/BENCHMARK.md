# Comparativa en igualdad de condiciones (fase 18)

## Estado: ejecutada contra tdoku y Rust Sudoku (2026-12-25)

tdoku y Rust Sudoku se compilaron y midieron como cajas negras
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
  un directorio externo al repo. Build por su CMake:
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
  un directorio externo al repo. Es una biblioteca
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

## Disponibilidad y licencias (verificado por búsqueda pública)

| Solver | Fuente pública | Licencia | ¿Medible? |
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
ausente**; cargo/rustc instalados.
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

## Fase 19 (sin nuevo campeón)

Medición final de la fase 19 con este harness, 15 rondas
entrelazadas, `-r 40`, 1 hilo, soluciones verificadas (crudo en
`fase19-top1465.json` y `fase19-forum.json`): Top1465 campeón
fase 18 **82.623/s**, modo 0 del banco `--v19` 82.823/s (+0,2 %),
candidato e3+vord 80.774/s (−2,2 %); Forum campeón **12.003/s**,
modo 0 11.947/s (−0,5 %), candidato 11.972/s (−0,3 %) con guesses
94,9 frente a 106,8 del campeón. Ninguna variante ganó velocidad
repetible en ambos datasets: el defecto sigue siendo el campeón
fase 18 (`--v18champ` lo reproduce) y el banco queda tras
`--v19 MODE` con parámetros. Detalle en PAPER.md, fase 19.

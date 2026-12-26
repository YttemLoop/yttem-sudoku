# Investigación fase 7: técnicas de papers aplicables a nuestro solver

Objetivo: pequeños avances medidos, compatibles con la arquitectura actual
(máscaras de 9 bits, naked/hidden singles en unidades sucias, locked+naked
pairs en raíz, MRV con desempate por grado aproximado acotado, estado
copiable de 162 bytes). Campeón fase 6: Top1465 20.375/s, 20,1 guesses;
Forum Hardest 3.284/s, 265,9 guesses (A/B en su sesión). tdoku publicado en
otro hardware: ~117.000/s, 9,1 guesses; ~12.900/s, 113 guesses.

Solo se citan fuentes abiertas o cuyos datos constan en resultados de
búsqueda de esta sesión. Lo no verificado se marca como tal.

## Heurísticas CSP de ramificación

### dom/deg y dom+deg (Brélaz; Bessière & Régin)
- Evidencia: dom+deg elige menor dominio y desempata por mayor grado
  dinámico (nº de restricciones con otra variable sin asignar); dom/deg
  minimiza dominio/grado y funciona bien en problemas aleatorios. Resumen
  en la entrada «Unit Propagation» de ScienceDirect Topics y en Ortiz-Bayliss
  et al., GECCO 2012, que describe BZ/dom-deg como MRV con desempate por
  grado futuro.
  - https://www.sciencedirect.com/topics/computer-science/unit-propagation
  - https://people.cs.nott.ac.uk/pszeo/docs/publications/vectorHH.pdf
- En nuestro solver: ya hacemos una aproximación (suma de conteos de
  bivaluadas por unidad, que cuenta dos veces las intersecciones
  caja-fila/columna). Refinamiento barato: grado exacto de peers
  bivaluados usando conteos por unidad y por tríada
  (unión = fila+columna+caja − tríada-fila − tríada-columna, por
  inclusión-exclusión). Coste: 2 contadores extra por celda bivaluada en
  el escaneo que ya hacemos. Riesgo bajo. **Candidata 1.**

### dom/wdeg (Boussemart, Hemery, Lecoutre & Saïs, ECAI 2004)
«Boosting systematic search by weighting constraints», ECAI'04, pp. 146–150.
- Evidencia: cada restricción tiene un peso que se incrementa cuando causa
  un domain wipe-out; wdeg de una variable = suma de pesos de sus
  restricciones con otra variable sin instanciar; dom/wdeg minimiza
  dominio/wdeg. Descrito como muy eficiente y mejor heurística general en
  comparativas citadas; aprende de los fallos con coste bajo.
  - http://www.cril.fr/CPAI06/descriptionSolvers/abscon109.pdf (Abscon 109,
    Lecoutre & Tabary: describe dom/wdeg tal como se usa en competición)
  - http://www.cril.univ-artois.fr/~sais/papers/ECAI2006CORE.pdf (definición
    operativa de dom/wdeg)
- En nuestro solver: las «restricciones» naturales son las 27 unidades.
  Pesos por unidad [f32;27] fuera del estado (contexto por puzzle),
  incrementados cuando una rama muere en propagación. Desempate entre
  bivaluadas por suma de pesos de sus 3 unidades. Coste casi nulo por nodo
  (solo en el escaneo acotado). Riesgo: en sudoku todas las unidades son
  simétricas y el fallo no identifica una unidad culpable clara; puede no
  discriminar. **Candidata 2.**

### Impact-Based Search (Refalo, CP 2004)
«Impact-Based Search Strategies for Constraint Programming», CP 2004,
LNCS 3258, pp. 557–571.
- Evidencia: impacto de x=a = fracción del espacio de búsqueda (producto
  de dominios) que elimina la propagación; se aprende de las reducciones
  observadas, con probing inicial de todas las asignaciones y restarts.
  Supera a estrategias clásicas en multiknapsack, cuadrado mágico y
  compleción de cuadrados latinos (esto último, primo del sudoku).
  - https://cse.unl.edu/~choueiry/Documents/Refalo-Impact-CP2004.pdf
- En nuestro solver: la versión completa exige probing inicial caro
  (suma de dominios propagaciones por puzzle: inasumible a 50 µs/puzzle).
  Versión pequeña: strong branching acotado en profundidad baja sobre
  pocas celdas bivaluadas, midiendo reducción. Riesgo alto de coste por
  nodo; el probing de literales fallidos (abajo) captura parte del valor.
  **No implementar en esta fase salvo como probing acotado.**

### Activity-Based Search (Michel & Van Hentenryck, CPAIOR 2012)
«Activity-Based Search for Black-Box Constraint-Programming Solvers».
- Evidencia: contador por variable de cuántas veces la propagación reduce
  su dominio, con decaimiento tipo VSIDS e inicialización por probing;
  elige máx. actividad/dominio. En sus benchmarks, más robusta que IBS y
  WDEG, con mejoras significativas al crecer la complejidad.
  - https://arxiv.org/pdf/1105.6314
- En nuestro solver: instrumentar cada contracción de dominio en `assign`
  añade trabajo en el camino caliente (cada peer eliminado). Versión
  barata tipo VSIDS: actividad por celda incrementada solo en conflictos
  (rama que muere), con incremento creciente (decaimiento implícito).
  Es en la práctica el análogo VSIDS/dom-wdeg a nivel celda.
  **Candidata 3 (variante barata).**

### Last-Conflict reasoning (Lecoutre, Saïs, Tabary & Vidal, AIJ 2009)
«Reasoning from last conflict(s) in constraint programming»,
Artificial Intelligence 173 (2009) 1592–1614.
- Evidencia: tras un conflicto, la última variable asignada se selecciona
  en prioridad hasta encontrar un valor singleton-consistente, guiando la
  búsqueda al culpable y reduciendo thrashing; se injerta con un solo
  array/variable extra. Efectivo en CSP y planificación.
  - https://cse.unl.edu/~choueiry/Documents/Lecoutre-LastConflictAIJ-2009.pdf
- En nuestro solver: recordar la celda de la última rama que murió en
  propagación y priorizarla si sigue bivaluada en nodos ancestros.
  Coste ~cero. Riesgo: nuestro backtracking es cronológico y la celda del
  conflicto suele ser la propia rama reciente, ya resuelta al volver.
  **Candidata 4 (barata de probar).**

## Técnicas SAT

### VSIDS (Moskewicz et al., Chaff, DAC 2001)
- Evidencia: contador por literal, incrementado al añadirse cláusulas de
  conflicto, decaimiento periódico; decisión = literal libre con mayor
  contador. Chaff fue 1–2 órdenes de magnitud más rápido que GRASP/SATO en
  benchmarks duros (sin aislar el efecto de VSIDS del resto).
  - https://rg1-teaching.mpi-inf.mpg.de/advancedc-ws08/exercises/Chaff.pdf
- En nuestro solver: sin aprendizaje de cláusulas no hay «cláusulas
  añadidas»; el análogo es la actividad por conflicto de la candidata 3.

### Phase saving (Pipatsrisawat & Darwiche, SAT 2007)
«A Lightweight Component Caching Scheme for Satisfiability Solvers»,
SAT 2007, LNCS 4501, pp. 294–299.
- Evidencia: guardar el valor de cada variable al desasignarla y reusarlo
  como fase; en MiniSat sobre 1.251 instancias industriales resolvió 21
  más, aunque fue más lento en algunas. Su valor está ligado a
  backjumping/restarts y estructura en componentes.
  - http://reasoning.cs.ucla.edu/fetch.php?id=69&type=pdf
- En nuestro solver: recordar último valor probado por celda y probarlo
  primero al re-ramificar. Coste ~cero. Riesgo: sin restarts ni
  componentes independientes claras en sudoku, puede repetir el valor
  equivocado. **Candidata 5 (barata de probar).**

### Failed-literal probing + SCC del grafo de implicaciones binarias
- Evidencia SAT: probing de literales fallidos y descomposición SCC para
  equivalencias son técnicas estándar de inprocessing en Lingeling/CaDiCaL
  (Biere): se prueban raíces del grafo binario, se aprenden binarias por
  hyper-binary resolution y se eliminan equivalentes vía SCC.
  - https://cca.informatik.uni-freiburg.de/papers/Biere-SAT-Competition-2017-solvers.pdf
  - https://satisfiability.org/competition/sat-race-2010/descriptions/solver_1+2+3+6.pdf
- Evidencia sudoku (tdoku): SCC sobre el grafo de implicaciones binarias
  baja guesses en Top1465 de 12,68 a 3,35 (inferencia+heurística), pero
  el solver SCC iba a 2.381/s frente a 3.403/s del triad sin SCC: la
  poda no pagaba su coste recalculando en cada nodo.
  - https://t-dillon.github.io/tdoku/
- En nuestro solver: SCC completo por nodo, descartado por coste (ya
  registrado en el README). Versión pequeña: probing de literales
  fallidos solo en raíz (o profundidad muy baja) sobre celdas bivaluadas:
  si un valor muere en propagación, el otro es forzado (singleton
  consistency parcial). Coste acotado a la raíz. **Candidata 6.**

### Nogood learning / restarts
- Evidencia: Lecoutre et al., «Nogood Recording from Restarts», IJCAI 2007:
  nogoods reducidos de la última rama antes de reiniciar, número
  polinómico, propagados con watched literals; efectivo en CSP.
  - https://ijcai.org/proceedings/2007/19
- En nuestro solver: exige restarts + aleatorización + estructura de
  nogoods con watched literals: cambio arquitectónico grande, y a
  ~20-270 guesses/puzzle el aprendizaje probablemente no amortiza.
  **Descartado para pasos pequeños; queda como vía futura.**

## Solvers de sudoku punteros

- tdoku (Dillon): DPLL con variables auxiliares de tríada que hacen los
  locked candidates alcanzables por propagación unitaria, estado de caja
  en vectores SIMD de 256 bits, bandas con 6 configuraciones por dígito y
  ramificación por banda/dígito. 117.068/s y 9,08 guesses en Top1465;
  12.908/s y 113 guesses en Forum Hardest 1106 (su hardware).
  - https://t-dillon.github.io/tdoku/
- fsss2 (Dobrichev, 2014-2015): rediseño SIMD bitboard; JCZSolve
  (Zhouyundong et al., 2012-2016): representación innovadora de foro;
  SK_BFORCE2 (GPenet, 2018): derivado de JCZSolve con más optimizaciones.
  En Forum Hardest 1106 (tabla tdoku): fsss2 6.391/s, 277 guesses;
  JCZSolve 6.596/s, 366; SK_BFORCE2 7.248/s, 272. Es decir: ganan por
  nodos baratísimos (bitboards SIMD), no por pocos guesses; tdoku gana
  en duros por guesses (113) y nodos baratos a la vez.
  - https://github.com/t-dillon/tdoku/tree/master/other
  - https://github.com/emerentius/sudoku/ (solver Rust basado en JCZSolve;
    nota: prioridad a celdas y dígitos bivaluados en la secuencia de
    guesses, según el hilo del foro citado en búsqueda — no verificado en
    fuente primaria)
- Lección para nosotros: sin representación bitboard/SIMD por caja-banda,
  nuestra palanca pequeña es bajar guesses sin encarecer el nodo
  (heurística) y podar barato en raíz (probing), no más propagación por
  nodo (fases 2/4 ya lo demostraron).

## Otras propagaciones pequeñas no probadas aún
- Locked candidates + naked pairs solo a profundidad acotada (1-2), no en
  cada nodo (--logic) ni solo en raíz (campeón): punto intermedio no
  medido. **Candidata 7.**
- Hidden pairs en raíz (la raíz ya hace locked + naked pairs; hidden
  pairs es la técnica simétrica no incluida). **Candidata 8.**

## Tabla de candidatas (ganancia esperada / coste)

| # | Técnica | Fuente | Coste impl. | Ganancia esperada | Riesgo |
|---|---|---|---|---|---|
| 1 | Grado exacto peers bivaluados (dom/deg refinado) | Brélaz; Bessière&Régin | Bajo | Media: acerca al -41% guesses del grado exacto caro | Bajo |
| 6 | Probing literales fallidos en raíz | Biere; tdoku SCC | Bajo-medio | Media en duros, coste solo raíz | Medio (coste raíz en fáciles) |
| 2 | dom/wdeg por unidades | Boussemart et al. 2004 | Bajo | Incierta en sudoku simétrico | Medio |
| 3 | Actividad VSIDS/ABS barata por celda | Chaff 2001; Michel&VH 2012 | Bajo | Incierta | Medio |
| 7 | Locked+pairs a profundidad ≤1-2 | — (interpolación fases 2/6) | Muy bajo | Baja-media | Medio (coste/nodo) |
| 8 | Hidden pairs en raíz | técnicas sudoku clásicas | Bajo | Baja | Bajo |
| 4 | Last-conflict | Lecoutre et al. 2009 | Muy bajo | Baja en DFS cronológico | Bajo |
| 5 | Phase saving | Pipatsrisawat&Darwiche 2007 | Muy bajo | Baja sin restarts | Bajo |
| — | SCC por nodo | tdoku | Alto | Guesses -74% pero tiempo peor en tdoku | Alto: descartado |
| — | Nogoods+restarts | Lecoutre et al. 2007 | Alto | Incierta a esta escala | Alto: futuro |
| — | Tríadas/bandas SIMD | tdoku | Muy alto | La grande (igualar tdoku) | Fuera de «pasos pequeños» |

## Resultado de la fase 7 (medido, ver README)

Integrado como defecto: last-conflict + grado exacto de peers bivaluados
+ dom/wdeg como bonus (wcoef 0,003): +2,2 % Top1465 y +2,4 % Forum
Hardest A/B contra fase 6, guesses −8,5 %/−7,6 %. Hidden pairs en raíz
quedó tras flag `--hpair` (guesses −29 % Top1465, velocidad −3 % ahí,
+1,5 % en Forum Hardest sobre el nuevo campeón). Probing en raíz, phase
saving, actividad por celda sola y locked a profundidad ≤1 no pagaron en
nuestro solver, aunque la literatura los respalda en otros contextos:
sin restarts/componentes el phase saving no tiene qué recuperar, y el
probing en raíz no encuentra forzadas en los puzzles más duros.

## Resultado de la fase 18 (medido, ver README)

Comparativa en igualdad de condiciones ejecutada (harness
`bench/bench.py` + protocolo y tabla cara a cara en
`bench/BENCHMARK.md`): YTTEM 83.126/11.973 puzzles/s, tdoku
52.110/5.787, Rust Sudoku 45.371/4.345 en la misma máquina AMD
Zen 4 y sesión; tdoku rinde ahí ~45 % de su cifra publicada con
clang en Intel, así que es 1.º entre los medidos en esa máquina,
no título mundial. Licencias: tdoku BSD-2-Clause, Rust
Sudoku AGPL-3.0, fsss2/SK_BFORCE2 sin licencia clara, JCZSolve
copyright no especificado. Mejoras probadas sobre el campeón fase
15: hidden singles fila/columna en el nodo (guesses idénticos,
−32/−30 % velocidad: el matching de banda ya los subsume), naked/
hidden pairs de caja en el nodo o raíz, actividad a peers
(ABS/VSIDS), bonus bivaluado cuadrático, dom/deg ponderado y orden
de valores por eliminaciones — ninguno pagó. Pagó el MRV relajado
selectivo: celdas trivaluadas admitidas con penalización 40 solo si
hay ≤2 celdas bivaluadas, con peso de grado 7: +0,3/+2,3 % A/B,
guesses 10,92→10,89 y 112,56→106,78. Nuevo campeón por defecto;
`--v15` reproduce el anterior.

## Resultado de la fase 19 (medido, ver README)

Objetivo: aumentar la ventaja sobre tdoku medida en la fase 18.
Sin nuevo campeón. Hallazgo de guesses: orden de valores por
frecuencia ascendente del dígito en ramas bivaluadas (probar
primero el dígito menos colocado) baja guesses de Forum de 106,8
a 102,6; combinado con MRV relajado ampliado (e3 admitidas con
penalización 40 hasta ne2<=8 desde profundidad 2) baja a 94,9
(−11 %) con Top1465 neutro, pero pierde velocidad (−2,2/−0,3 %
en medición final entrelazada): evaluar e3 y ramificar a tres
hijos cuesta más que los guesses ahorrados, misma lección que
probing/pairs en fases anteriores. Descartados además: fixpoint
interno de banda, batch de singles, grado aproximado por conteos
de unidad (guesses 150 en Forum), bonus por peers e3, dirty
refinado por eliminaciones reales, selección en dos pasadas y
variantes de compilación/PGO. El banco queda tras `--v19 MODE`
con parámetros, marcado frío para no degradar el campeón.

## Resultado de las fases 20-32 (medido, ver README/PAPER)

Fase 20: nuevo campeón por coeficientes (biv 0,75, bump 1,010,
cola-recursión) tras re-medición en limpio. Fases 21-28 (noche de
throughput): SIMD entre puzzles pierde en duros y queda como
`--batch` opt-in; interleaving escalar no paga; latencia especulativa
`--spec` gana en ráfaga y pierde en sostenido con cuota de CPU. En el
campeón escalar pagaron init SWAR/vectorial, escaneo hidden sin
dígitos muertos, singles sin bucle de dígitos vacíos, camino lite
para fáciles, gate de guesses, LTO thin y auditoría: 103.972/s
Top1465 y 15.176/s Forum en la medición final fase 28 (2,00×/2,61×
tdoku misma sesión). La fase 26 demuestra el techo de la
arquitectura: ninguna palanca nueva >2 % repetible.

Fases 29-32 (loop adversarial): en vez de buscar técnicas en la
literatura, recocido sobre pistas genera tableros donde el campeón
vigente ramifica mucho, se diagnostica el canal explotado y se
cierra con gates de raíz validados en reserva intacta y datasets
neutros. Canales cerrados: orden de valores por etiqueta de dígito
(fase 29, fail-first por casas restantes), peso del grado en el
score de selección (fase 30, reponderación en régimen), orden
fail-first invertido por el recocido (fase 31, sub-régimen nu≤50) y
orden determinista por régimen (fase 32, régimen alt por rasgos de
raíz). Resultado: corpus extreme propio de 53.278 a 222.200/s
(4,17×, guesses 40,4→6,7) con neutros dentro del ruido entre
sesiones. Lección: un corpus adversarial contra tu propio solver es
una herramienta de diagnóstico más afilada que otro dataset neutro,
siempre que la mejora se valide en reserva y no se sobreajuste a
los tableros.

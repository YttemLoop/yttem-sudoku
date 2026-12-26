# Moonshot Sudoku: treinta y dos fases persiguiendo a los solvers más rápidos del mundo

## Abstract

Este documento relata la construcción, en Rust y desde cero, de un
solver de sudoku 9×9 orientado a puzzles duros, con el objetivo
declarado —un *moonshot*— de construir el mejor solver del mundo y
superar en un factor 10 a los referentes conocidos (tdoku,
SK_BFORCE2, JCZSolve, fsss2). El objetivo no se alcanzó: el solver
final resuelve los 1.465 puzzles MagicTour Top1465 a unas
84.000 soluciones por segundo (1 hilo, AMD EPYC) y los 375 puzzles
del fichero Forum Hardest a unas 11.900 por segundo, lo que lo sitúa
nominalmente tercero entre los solvers con nombre propio de la tabla
pública de referencia, por delante de JCZSolve y fsss2 en Top1465,
disputando el segundo puesto a SK_BFORCE2 sin alcanzarlo, y a un
factor ~1,4 (Top1465) y ~1,1 (Forum Hardest) de tdoku, con la
cautela de que las cifras ajenas se publicaron en otro hardware. El
valor del ejercicio está en el proceso: dieciocho fases iterativas con
campeón reproducible por flag, medición A/B entrelazada en la misma
sesión, y un registro completo de lo que funcionó, lo que fracasó y
por qué. Los tres giros decisivos fueron corregir el seguimiento de
unidades «sucias» para hidden singles (+24/+47 %), cambiar la
representación a bitboards `u128` por dígito (+101/+88 %) y añadir
matching perfecto de banda con PEXT (+29/+18 %). Las técnicas que la
literatura respalda pero que aquí no pagaron en velocidad —probing,
SCC, pairs por nodo, SIMD sobre el tablero completo, DPLL con trail,
PGO y nogoods con restarts— quedan documentadas con sus cifras.
La fase 17 convierte el paralelismo por lotes en categoría
medida: reparto dinámico guiado que en lote único llega a ~3,4×
con 4 hilos, mientras el sostenido topa en ~1,5× por la cuota de
CPU de la máquina de medición, demostrada con un quemador puro.
La fase 18 ejecuta por fin la comparativa en igualdad de
condiciones contra tdoku y Rust Sudoku, con aprobación expresa: en
esta máquina (AMD EPYC, g++ para tdoku) nuestro solver gana a tdoku
por 1,60× en Top1465 y 2,07× en Forum Hardest, y a Rust Sudoku por
1,83× y 2,76×, porque tdoku rinde aquí ~45 % de su cifra publicada
con clang en Intel; es primer puesto entre los tres medidos en esta
máquina, no título mundial. Cierra además con un campeón nuevo
por selección MRV relajada selectiva (+0,3/+2,3 % A/B, guesses de
Forum −5,1 %). La fase 19 intentó aumentar esa ventaja y no lo
consiguió en velocidad: el orden de valores por frecuencia
ascendente del dígito combinado con MRV relajado ampliado baja
los guesses de Forum un 11 % (106,8→94,9) pero pierde un
2,2/0,3 % de velocidad, así que el campeón no cambia. Las fases 20-28 sí lo cambian: la 20
integra su candidato tras re-medición en limpio, la noche de las
21-28 aporta init SWAR/vectorial, escaneo hidden sin dígitos muertos
(+14-19 %), singles sin bucle de dígitos vacíos, camino lite para
fáciles, gate de guesses, modos opt-in de throughput SIMD (`--batch`)
y latencia especulativa (`--spec`), LTO thin y auditoría, hasta
103.972/s en Top1465 y 15.176/s en Forum (2,00×/2,61× tdoku en la
misma sesión). Las fases 29-32 son un loop adversarial: recocido que
genera tableros donde el campeón vigente ramifica mucho (el corpus
extreme propio, sesgado contra nosotros: 40,4 guesses frente a 5,55
de tdoku), diagnóstico de la debilidad explotada y corrección con
gates de raíz validados en reserva intacta; el extreme pasa de
53.278 a 222.200/s (4,17×, guesses 40,4→6,7) con los datasets
neutros dentro del ruido entre sesiones.

**Palabras clave:** sudoku, CSP, backtracking, bitboards, PEXT,
dom/wdeg, MRV, matching perfecto, optimización de rendimiento, Rust.

## Title and abstract (English)

**Moonshot Sudoku: thirty-two phases chasing the world's fastest solvers**

We built, from scratch in Rust, a 9×9 Sudoku solver for hard puzzles,
with the stated moonshot goal of becoming the world's best solver and
beating known references (tdoku, SK_BFORCE2, JCZSolve, fsss2) by a
factor of 10. The goal was not met: the final solver solves the 1,465
MagicTour Top1465 puzzles at about 84,000 solutions per second
(1 thread, AMD EPYC) and the 375 puzzles in the Forum Hardest file at
about 11,900 per second, nominally third among named solvers in the
public reference table, ahead of JCZSolve and fsss2 on Top1465,
contesting second place with SK_BFORCE2 without reaching it, and
within a factor ~1.4 (Top1465) and ~1.1 (Forum Hardest) of tdoku,
with the caveat that published figures come from different hardware.
The value lies in the process: nineteen iterative phases with a
flag-reproducible champion, interleaved same-session A/B measurement,
and a complete record of what worked, what failed, and why. The three
decisive turns were fixing dirty-unit tracking for hidden singles
(+24/+47%), switching to per-digit `u128` bitboards (+101/+88%), and
adding band perfect matching with PEXT (+29/+18%). Techniques backed
by the literature that did not pay here in speed — probing, SCC,
per-node pairs, whole-board SIMD, DPLL with trail, PGO, and
nogoods with restarts — are documented with their numbers. Phase
17 turns batch parallelism into a measured category: guided
dynamic scheduling reaching ~3.4x with 4 threads on a single
batch, while sustained throughput caps at ~1.5x due to the
measurement machine's CPU quota, demonstrated with a pure CPU
burner. Phase 18 finally runs the equal-conditions comparison
against tdoku and Rust Sudoku, with express approval: on this
machine (AMD EPYC, g++ for tdoku) our solver beats tdoku by 1.60x
on Top1465 and 2.07x on Forum Hardest, and Rust Sudoku by 1.83x and
2.76x, because tdoku achieves here ~45% of its published
clang/Intel figure; first among the three measured on this machine,
not a world title. It also closes with a new champion via selective
relaxed-MRV selection (+0.3/+2.3% A/B, Forum guesses −5.1%). Phase
19 tried to widen that lead and failed on speed: ascending
digit-frequency value ordering combined with wider relaxed MRV
cuts Forum guesses by 11% (106.8 to 94.9) but loses 2.2/0.3%
speed, so the champion stands.

**Keywords:** Sudoku, CSP, backtracking, bitboards, PEXT, dom/wdeg,
MRV, perfect matching, performance optimization, Rust.

## 1. El reto

El encargo inicial, el 25 de diciembre de 2026, fue deliberadamente
desmedido: construir en Rust el mejor solver de sudoku del mundo,
aspirando a mejorar en un factor 10 a tdoku, Sudoku Explainer, HoDoKu
y cualquier otro, analizando las matemáticas del problema y las
técnicas de desarrollo avanzadas. No se copió código de ningún solver
existente; todo se implementó desde conceptos y papers.

El objetivo evolucionó en varias etapas, y esa evolución es parte del
relato:

1. **Velocidad pura** en puzzles duros (fases 1 y 3).
2. **Categorías**: además de velocidad, menos guesses, técnica
   humana/rating, conteo de soluciones y unicidad, generación,
   puzzles fáciles masivos, explicación y variantes (fase 2). De ahí
   salieron los modos `--logic` (menos guesses) y `--count`
   (unicidad con tope 2).
3. **Pequeños avances apoyados en papers** (fase 7): leer la
   literatura CSP/SAT antes de implementar, y quedarse solo con lo
   que midiera bien.
4. **Salto de arquitectura** (fase 8): al comprobar que los pequeños
   avances no cerraban la brecha, prototipar tres representaciones
   nuevas y quedarse con la ganadora.
5. **Caza por ranking** (fases 9-15): perseguir secuencialmente a
   fsss2, JCZSolve y SK_BFORCE2 en Top1465, acercándose a tdoku, con
   la consigna de «sin humo»: cifras medidas, comparación A/B en la
   misma sesión, reconocer los fracasos y no afirmar adelantamientos
   en el ranking sin cautelas.

## 2. Metodología de ejecución

### 2.1 Iteraciones por fases con campeón reproducible

El trabajo se organizó en quince fases. Cada fase partía del campeón
anterior, probaba ideas una a una tras flag, e integraba como defecto
solo lo que ganara de forma repetible sin hundir el otro dataset. El
campeón anterior quedaba reproducible con un flag (`--fase7`, `--v8`,
`--v9`, `--v10`, `--v11`, `--v12`, `--v13`, `--v14`), de modo que
cualquier cifra del historial puede regenerarse. Los experimentos
descartados se retiraban del camino caliente para no pagar coste de
layout de binario, y sus resultados quedaban anotados en el README
del proyecto, que es la fuente de verdad de este paper junto con
RESEARCH.md (la investigación de papers de la fase 7).

### 2.2 Medición A/B entrelazada en la misma sesión

La máquina de medición varía aproximadamente un 10 % entre sesiones,
así que comparar cifras absolutas de días distintos no es válido. La
medición válida fue siempre A/B entrelazado dentro de la misma
sesión: variantes ejecutadas alternando el orden por ronda, 1 hilo,
varias rondas (7-15 según la fase), mediana de puzzles por segundo y
guesses por puzzle. Las cifras absolutas que se citan por fase son
las de su sesión; los porcentajes A/B son la comparación fiable.

### 2.3 Datasets

- **MagicTour Top1465**: 1.465 puzzles útiles, el benchmark clásico
  de puzzles duros.
- **Forum Hardest**: el fichero se llama «1106» pero contiene 375
  puzzles; se usaron esos 375.
- **Kaggle** y **17 pistas**: controles de puzzles fáciles/masivos,
  medidos sobre los primeros 20.000 registros de cada fichero, para
  detectar regresiones fuera del régimen duro.

### 2.4 Métricas

- **Puzzles por segundo** (1 hilo): la métrica principal.
- **Guesses por puzzle**: asignaciones de rama probadas; mide la
  calidad de la inferencia y la heurística, independientemente del
  coste por nodo. Un solver puede ganar por pocos guesses (tdoku) o
  por nodos baratísimos (fsss2, JCZSolve, SK_BFORCE2, que en Forum
  Hardest publican 272-366 guesses frente a los 113 de tdoku).

### 2.5 Verificación de corrección

Cada campeón nuevo debía producir soluciones `--print` idénticas a
las del campeón anterior en ambos datasets completos, o pasar un
validador independiente (givens respetados y las 27 unidades
válidas). Todos los modos existentes debían seguir resolviendo
Top1465, y la build release debía compilar sin errores ni warnings.

### 2.6 Hardware y build

AMD EPYC, 1 hilo salvo en el modo `-j` de paralelismo por lotes.
Rust edition 2021, `opt-level=3`, LTO fat, `codegen-units=1`,
`panic="abort"`, `target-cpu=native` (el binario se adapta a la CPU
donde se compila; las instrucciones PEXT y popcount se asumen
disponibles) y alineación de funciones a 32 bytes.

### 2.7 Cautela de ranking

Las cifras de tdoku, SK_BFORCE2, JCZSolve y fsss2 proceden de la
tabla publicada por tdoku, medida en otro hardware. No se pudo
compilar tdoku en esta máquina para una comparación directa. Por
tanto, «superar» a un solver significa aquí superarlo nominalmente
contra su cifra publicada, no en una medición cara a cara. El solver
Rust Sudoku no figura en esa tabla.

| Solver | Top1465 (puzzles/s) | Forum Hardest (puzzles/s) |
|---|---:|---:|
| tdoku | 117.068 | 12.908 |
| SK_BFORCE2 | 86.535 | 7.248 |
| JCZSolve | 77.888 | 6.596 |
| fsss2 | 69.752 | 6.391 |

Guesses de referencia: tdoku 9,1 en Top1465 y 113 en Forum Hardest;
en Forum Hardest, fsss2 277, JCZSolve 366 y SK_BFORCE2 272.

## 3. Fundamento algorítmico

### 3.1 Máscaras de candidatos y MRV

La primera arquitectura (fases 1-7) guardaba por celda una máscara de
9 bits de candidatos. La propagación combinaba naked singles, hidden
singles y, en la raíz, locked candidates y naked pairs. La
ramificación elegía la celda de dominio mínimo (MRV, *minimum
remaining values*), desempatando por grado: el número de celdas
bivaluadas vecinas. Es la heurística dom/deg clásica de CSP: menor
dominio, mayor grado dinámico.

La importancia de la inferencia quedó clara desde el primer día: solo
MRV sin hidden singles disparaba los guesses a 4.783 por puzzle en
Top1465; los hidden singles por escaneo de unidades los bajaban a 52;
locked candidates y naked pairs en cada nodo, a 13,3, pero con una
propagación tan cara que el tiempo empeoraba. En la raíz, en cambio,
eran óptimos. Esa tensión —inferencia que ahorra guesses pero cuesta
por nodo— recorre todo el proyecto.

### 3.2 Last-conflict y dom/wdeg

De la literatura CSP se adoptaron dos ideas. **Last-conflict**
(Lecoutre et al.): tras un conflicto, priorizar la última variable
asignada hasta encontrar un valor singleton-consistente.
**dom/wdeg** (Boussemart et al.): cada restricción tiene un peso que
crece cuando causa un vaciado de dominio; se elige la variable que
minimiza dominio/peso ponderado. En la fase 7 se aplicó como bonus
pequeño por unidades; en la fase 12, como pesos por celda sumados al
grado (coeficiente 1,0, bump ×1,015 por conflicto), donde pagó de
verdad, sobre todo en Forum Hardest (+8,4 %).

### 3.3 Bitboards por dígito y once/twice

El giro de la fase 8 cambió la representación: en vez de candidatos
por celda, nueve tableros `B[d]` de `u128` con las celdas candidatas
de cada dígito, más `U`, el conjunto de celdas no resueltas. Asignar
y propagar se convierten en aritmética de conjuntos sobre enteros de
128 bits. Los naked singles se detectan con la técnica
*once/twice*: acumulando los tableros, `once` marca celdas presentes
en algún dígito y `twice` las presentes en al menos dos; las celdas
de `U & once & !twice` tienen exactamente un candidato. Los hidden
singles se buscan solo en cajas y solo en pares (dígito, caja)
«sucios». La ramificación sigue siendo bivaluada con desempate por
grado. El estado copiable por nodo bajó a unos 224 bytes (208 en la
fase 15), y copiar estado resultó más barato que registrar y deshacer
cambios (trail), como ya se había visto en la fase 1.

### 3.4 Matching perfecto de banda

La fase 9 añadió la inferencia más elegante del proyecto. Para cada
banda horizontal (tres filas), stack vertical (tres columnas) y
dígito, considérese la matriz 3×3 de presencia del dígito en las
nueve tríadas (intersecciones caja-fila o caja-columna). En cualquier
solución, el dígito ocupa exactamente una tríada por fila y por
columna de la matriz: es decir, la matriz debe contener un matching
perfecto, uno de las 6 permutaciones de 3 elementos. Si una tríada
no participa en ningún matching perfecto compatible con la presencia
actual, el dígito puede eliminarse de ella; si no existe matching,
hay contradicción.

Este matching subsume los locked candidates (pointing y claiming) y
los hidden singles de fila y columna: todo lo que esas técnicas
deducen es un caso particular de «esta tríada no está en ningún
matching». La propagación quedó así en naked singles + hidden singles
solo en cajas + matching de banda, sin locked. Las matrices se reúnen
desde `B[d]` con la instrucción PEXT (extracción paralela de bits),
que comprime los bits de las tríadas en un índice de 9 bits, y una
tabla precalculada de 512 entradas da, para cada matriz, las tríadas
sin soporte. La poda es eliminación de conjuntos sobre el bitboard.

### 3.5 Probing y SCC: por qué no pagaron en velocidad

El probing de literales fallidos —probar un valor de la celda de rama
y, si muere en propagación, forzar el otro— y la descomposición SCC
del grafo de implicaciones binarias son técnicas estándar en SAT
(Biere) y tdoku las usa para bajar guesses. Aquí también bajaban los
guesses espectacularmente: probing en todos los nodos dejaba 3,5/40,9
guesses (Top1465/Forum), muy por debajo de los 9,1/113 de tdoku. Pero
la velocidad caía siempre, porque cada probing cuesta una propagación
casi completa y los guesses ahorrados no la compensaban. Quedaron
como modo de menos guesses (`--v13logic`, probing incremental con
reutilización de hijos: 3,3/47,1 guesses), no como camino de
velocidad. Es la misma lección que tdoku ya documentaba para su SCC:
la poda no paga su coste recalculando en cada nodo.

## 4. Cronología fase a fase

### Fase 1 — V1 escalar

Solver escalar con máscaras de 9 bits, naked/hidden singles, locked
candidates y naked pairs en raíz, ramificación MRV, estado copiable
de 162 bytes y paralelismo por lotes. Top1465: 18.442 puzzles/s,
24,8 guesses; Forum Hardest: 2.483/s, 316,5 guesses. tdoku publicaba
unas 117.000/s y 12.900/s: estábamos a más de 6×. Aprendizajes:
DPLL incremental con máscaras de posición (estado ~650 bytes) y DPLL
con trail/undo fueron peores; ramificar por unidad-dígito (hidden
MRV) también.

### Fase 2 — Categorías

Modo `--logic` (13,3 guesses en Top1465 frente a 24,8, a 10.279/s;
203 frente a 316 en Forum) y `--count` de unicidad con tope 2
(12.342/s en Top1465, 54.065/s en 17 pistas). Kaggle: unas 92.700/s.
Se descartó entonces el hidden singles solo en unidades sucias porque
alteraba los guesses; después se descubrió que había un bug de
marcado (ver fase 6).

### Fase 3 — Velocidad y posición estimada

Sin locked en raíz: peor (13.715/s). Orden de valores inverso:
similar. Escaneo MRV inverso: Top1465 subía a 18.706/s pero Forum
caía a 1.847/s; revertido. Base confirmada: ~18.000/s en Top1465,
~2.518/s en Forum, ~57.600/s en 17 pistas, ~93.600/s en Kaggle.
Posición estimada: 6.º-7.º entre solvers con nombre propio en puzzles
duros, detrás de tdoku, SK_BFORCE2, JCZSolve, fsss2 y Rust Sudoku, por
delante de un SAT genérico tipo MiniSat.

### Fase 4 — Tríadas localizadas (fracaso instructivo)

Inferencia locked candidates caja-línea y línea-caja solo en unidades
tocadas (`--triad`). Los guesses bajaban (24,8 → 22,3 en Top1465;
316,5 → 254,6 en Forum) pero la velocidad también (18.000 → 14.552/s;
2.518 → 2.024/s). Kaggle mejoraba (93.607 → 98.543/s). Conclusión:
sin una representación SIMD por cajas/bandas, el coste por nodo ganaba
en puzzles duros. Campeón sin cambio.

### Fase 5 — SIMD sobre el tablero completo (fracaso)

Eliminación de peers con AVX2 y AVX-512 sobre candidatos con padding
a 96 y máscaras de peers precalculadas (`--simd`). Top1465: solo
5.536-6.167/s frente a ~18.680/s escalar; Kaggle ~43.000/s frente a
~96.000/s. Causas: cargar máscaras de 192 bytes por asignación, estado
de 208 bytes copiado por nodo y falta de locked en raíz en ese modo
(51,9 guesses). Lección: SIMD solo paga cuando el vector es una unidad
con significado —caja o banda—, no el tablero entero.

### Fase 6 — Hidden singles sucios corregidos y grado acotado

Se corrigió el bug de la fase 2: al asignar o eliminar, se marcan las
tres unidades de toda celda cuya máscara cambia, no solo las de la
celda asignada. Se añadió desempate MRV por grado aproximado entre
celdas bivaluadas, acotado a profundidad < 6 y menos de 40 celdas
resueltas. A/B misma sesión: Top1465 16.468 → 20.375/s (+24 %),
guesses 24,8 → 20,1; Forum 2.235 → 3.284/s (+47 %), guesses
316,5 → 265,9. Solo hidden sucios daba 21.248/s y 3.064/s; se aceptó
perder ~4 % en Top1465 para ganar ~7 % en Forum. Descartados: LCV,
MCV, grado exacto caro por peers (guesses −41 % pero más lento),
grado sin cota.

### Fase 7 — Papers primero, pequeños avances

Investigación previa guardada en RESEARCH.md: dom/deg, dom/wdeg
(Boussemart et al., ECAI 2004), Impact-Based Search (Refalo, CP
2004), Activity-Based Search (Michel & Van Hentenryck, CPAIOR 2012),
last-conflict (Lecoutre et al., AIJ 2009), VSIDS (Chaff, DAC 2001),
phase saving (Pipatsrisawat & Darwiche, SAT 2007), probing/SCC
(Biere; tdoku), nogoods (Lecoutre et al., IJCAI 2007) y los solvers
tdoku/fsss2/JCZSolve/SK_BFORCE2. Se integraron last-conflict, grado
exacto de peers bivaluados por inclusión-exclusión con conteos por
tríada, y dom/wdeg por unidades como bonus pequeño. A/B: Top1465
20.605 → 21.058/s (+2,2 %), guesses 20,1 → 18,4; Forum 3.303 →
3.381/s (+2,4 %), guesses 265,9 → 245,6. Hidden pairs en raíz bajaba
guesses un 29 % en Top1465 pero perdía ~3 % de velocidad ahí; quedó
tras flag. Probing en raíz, phase saving, actividad sola y
locked+pairs a profundidad ≤ 1 no pagaron, aunque la literatura los
respalda en otros contextos: sin restarts ni componentes, el phase
saving no tiene qué recuperar, y el probing en raíz no encuentra
forzadas en los puzzles más duros.

### Fase 8 — Salto de arquitectura: bitboards por dígito

Se prototiparon tres arquitecturas propias, sin copiar código
externo:

- **A, bitboards por dígito**: 45.873/s en Top1465, 6.700/s en Forum,
  guesses 16,3/170,2.
- **B, tríadas/bandas tipo tdoku**: ~26.241/5.060/s, guesses
  12,0/96,8.
- **C, híbrido raíz fuerte + núcleo barato**: ~32.013/4.096/s,
  guesses 11,9/175,4.

El campeón de la fase 7 medía en esa sesión 22.807/3.570/s. Ganó A,
con +101 % en Top1465 y +88 % en Forum. En fáciles: Kaggle ×3,8 hasta
351.432/s; 17 pistas ×2,0 hasta 133.043/s. `--v8logic` dejaba
10,5/124,5 guesses a 32.683/5.346/s. La distancia a tdoku bajó de
5,6× a 2,6× en Top1465 y de 3,8× a 1,9× en Forum. Lección inversa a
las fases 4-5: la inferencia paga cuando la representación la hace
casi gratis.

### Fase 9 — Matching de banda sobre bitboards

El matching perfecto de la sección 3.4, con matrices reunidas por
PEXT y poda como eliminación de conjuntos. A/B: Top1465 47.231 →
60.974/s (+29 %), guesses 16,3 → 11,9; Forum 6.860 → 8.114/s
(+18 %), guesses 170,2 → 126,5. El dirty tracking por banda/dígito
perdió frente al escaneo completo con PEXT; matching solo horizontal
o solo vertical, acotado por profundidad, ramificación por
tríada/configuración y hidden pairs por nodo no pagaron como defecto.
tdoku quedó a 1,9× en Top1465 y 1,6× en Forum; fsss2, a 1,14× en
Top1465.

### Fase 10 — Abaratar el nodo: camino caliente especializado

Objetivo: cazar a fsss2 en Top1465 (69.752/s publicados). Perfil por
puzzle en Top1465: 88 iteraciones de propagación, 176 assigns, 339
chequeos hidden, ~840 PEXT, 13 nodos y 78 popcounts de grado. El
grado exacto era imprescindible: quitarlo empeoraba −27/−37 %. Se
integraron camino caliente sin ramas de configuración, assign de
naked singles sin tocar otros tableros, once/twice sin `& U` con dos
acumuladores, raíz directa, dirty solo en cajas y matrices de banda
con 3 PEXT. A/B: Top1465 60.810 → 71.243/s (+17,2 %); Forum 8.112 →
9.544/s (+17,7 %); guesses idénticos 11,9/126,5; Kaggle +19,3 % hasta
429.066/s; 17 pistas +16,0 % hasta 176.343/s. Se superó nominalmente
a fsss2 en Top1465 por un 2,1 %. JCZSolve quedó a 1,09×, SK_BFORCE2 a
1,22× y tdoku a 1,64× en Top1465; tdoku a 1,35× en Forum.

### Fase 11 — Micro-optimización del nodo: caza de JCZSolve

Objetivo: +9,3 % para los 77.888/s de JCZSolve. Parse rápido de
líneas de 81 bytes, tabla `BIT[c]`, hidden en cajas compacto, estado
de 224 bytes, dirty por dígito en banda con marcado barato,
`solved_packed`, alineación de funciones a 32 bytes. A/B: Top1465
69.470 → 76.152/s (+9,6 %); Forum 9.407 → 9.958/s (+5,9 %); guesses
idénticos; Kaggle +46,4 % hasta 620.729/s; 17 pistas +7,5 % hasta
189.194/s. PGO perdió −0,1/−1,6 %. JCZSolve no se cazó en cifra
absoluta de esa sesión (76.152 frente a 77.888); normalizando por
deriva de máquina, empate técnico (~78.100/s).

### Fase 12 — Probing/SCC selectiva y dom/wdeg

El probing de la celda de rama bajaba guesses con la profundidad de
probing (raíz 11,2/126,5; profundidad ≤ 1: 8,9/126,4; ≤ 2:
6,4/124,3; todos los nodos: 3,5/40,9, muy por debajo de tdoku), pero
la velocidad caía siempre (todos los nodos: 47.174/7.567/s). Quedó
`--v12logic` como modo de menos guesses. La SCC de celdas bivaluadas
también se descartó (todos los nodos: 9,8/108,3 guesses pero
34.910/4.506/s). Lo que pagó fue dom/wdeg por celda (coeficiente 1,0,
bump ×1,015) sumado al grado al elegir celda. A/B: Top1465 73.806 →
74.680/s (+1,2 %), guesses 11,9 → 11,4; Forum 9.673 → 10.485/s
(+8,4 %), guesses 126,5 → 114,4. tdoku a ~1,52× en Top1465 y 1,23×
en Forum.

### Fase 13 — Probing incremental y reutilización del dirty

El probing incremental con reutilización de hijos mejoró el modo
logic (`--v13logic`: 3,3/47,1 guesses a 62.831/8.678/s, frente a
3,5/40,9 a 47.506/7.521/s de `--v12logic`), pero como defecto siguió
sin pagar. La SCC extendida se descartó; la caché de literales
fallidos entre hermanos no se implementó por incorrecta sin nogoods
con supuestos. Lo que pagó fue no rehacer trabajo en el dirty: la
asignación de rama bivaluada solo toca los dos tableros presentes, la
de hidden single marca band dirty solo en dígitos presentes, y las
eliminaciones de banda marcan la única caja de su tríada. A/B:
Top1465 75.494 → 79.692/s (+5,6 %); Forum 10.542 → 11.551/s
(+9,6 %); guesses idénticos 11,4/114,4. Se superó nominalmente a
JCZSolve en Top1465 por un 2,3 %. SK_BFORCE2 quedó a 1,09× y tdoku a
1,47× en Top1465; tdoku a 1,12× en Forum.

### Fase 14 — Caza de SK_BFORCE2, no alcanzado

Objetivo: superar 86.535/s; hacían falta +8,6 %. El perfil mostraba
el tiempo repartido sin fase dominante. Top1465 por puzzle: 82,8
iteraciones de propagación, 109,1 naked singles, 268,1 chequeos
hidden, 55,9 dígitos de banda escaneados, 6,3 nodos y 71,3 candidatos
evaluados. Forum: 655,2 iteraciones, 797,8 singles, 1.678,8 chequeos
hidden, 413,6 dígitos de banda, 57,7 nodos y 595,1 candidatos. Se
integraron camino caliente especializado sin ramas de configuración,
último dígito de rama asignado in situ sin copiar 224 bytes, bonus
0,2 por peer bivaluado en selección, banda más barata con shifts u64
y tabla `MATCH_UNSUP[512]`, once/twice en 3 vías, score con aritmética
entera previa, contexto de pesos reutilizado, dispatch directo y
entrada aplanada a `[u8;81]`. A/B (mediana de 15 rondas): Top1465
81.098 → 83.608/s (+3,1 %), guesses 11,4 → 10,9; Forum 11.498 →
11.571/s (+0,6 %), guesses 114,4 → 112,6, ya por debajo de los 113 de
tdoku. Kaggle −0,4 %; 17 pistas +0,7 %. SK_BFORCE2 no se cazó: 83.608
frente a 86.535, todavía un 3,5 % por encima nominalmente. tdoku a
1,40× en Top1465 y 1,12× en Forum.

### Fase 15 — Último empujón: estado de 208 bytes

Objetivo: el +3,5 % nominal que faltaba para SK_BFORCE2. Se probaron
las ideas restantes, una a una tras flag con A/B entrelazado:

- **Barridos de coeficientes** (`--v14biv` 100-300, `--v14wcoef`
  750-1750, `--v14bump` 1005-1050, `--v14e3`, `--v14lc`,
  `--v14vord`): sin ganancia repetible en ambos datasets.
- **Score de selección escalado** (`degree*5+bivp + 5*w` en vez de
  `degree + 0,2*bivp + w`): +0,7/+1,5 % frente al mismo binario,
  guesses idénticos. Integrado.
- **Sin grado en selección** (solo bonus bivaluado + wdeg):
  −5,7/−15,5 %, guesses 12,5/140,0. El grado manda.
- **Saltar hidden sin dirty, banda con salida temprana, once/twice
  en 2 vías**: −1 a −3 %. Descartados.
- **Estado de 208 B con dirty combinado** `(dígito,caja)` en un
  `u128` + `solved_box: [u16;9]`: −16,8/−14,5 % en la primera
  versión (desplazamientos variables u128 e iteración por bits) y
  −2,6/−4,6 % con tablas de máscaras. El dirty clásico `[u16;9]` +
  `dirty_all` es más barato que el bitset combinado. Descartado.
- **Estado de 208 B con dirty clásico** y solo `solved_box: [u16;9]`
  en vez de `solved_packed: [u32;9]`, con score escalado:
  +2,0/+3,0 % en su sesión de cribado. Integrado como defecto;
  `--v14` reproduce el campeón anterior.
- Sobre ese núcleo: raíz con tablas de unión, `band_mats10`,
  dispatch directo desde main, naked sin chequeo de `u`, dirty de
  banda acumulado en local, score entero con w truncado, once/twice
  5/4, wcoef/bump vecinos, bonus bivaluado 0,175/0,225 y alineación
  de funciones 16/64/ninguna: todo neutro o peor. Descartado.

Resultado final A/B (mediana de 15 rondas, `-r 40`): Top1465 82.330 →
84.179/s (+2,3 %), Forum 11.683 → 11.934/s (+2,2 %), guesses
idénticos 10,9/112,6. Controles: Kaggle 20k +2,0 % (637.439/s), 17
pistas 20k +1,4 % (188.822/s). **SK_BFORCE2 no se cazó
nominalmente**: 84.179/s en la sesión final frente a 86.535
publicados (−2,7 %); normalizando por deriva de sesión
(83.608 × 1,023 ≈ 85.500/s) sigue faltando ~1,2 %; en las sesiones
más rápidas de la fase, las medianas llegaron a 86.048-86.123/s,
todavía justo por debajo. El empujón ganó ~2,3 % repetible, pero no
bastó para dar la caza por hecha.


### Fase 16 — Nogoods y restarts contra tdoku (no paga)

Objetivo: bajar guesses sin pagar propagación extra por nodo,
atacando Forum Hardest (tdoku a 1,08×) sin perder Top1465, con la
vía que la fase 7 había dejado como futura: nogood learning con
restarts (Lecoutre et al., IJCAI 2007). Diseño sólido por
construcción: un nogood es un conjunto de literales de rama cuyo
subárbol se exploró hasta agotarlo —ancestros más valor fallido—,
así que ninguna solución lo extiende; nada de caché de literales
fallidos sin supuestos. Se implementaron, tras `--v16`, los
nogoods reducidos nld de Lecoutre (uno por decisión negativa de
la última rama al llegar al cutoff, número acotado por la
longitud de la rama), el registro de todo hijo fallido con
longitud acotada, explotación por índice invertido contra el
camino de decisiones, restarts con presupuesto de conflictos
(Luby, geométrico o fijo), pesos dom/wdeg persistentes, phase
saving, ruido de score y orden de valores aleatorizado solo
desde el segundo run, y run final sin límite para garantizar
completitud.

Resultado: no paga en ninguna variante y el campeón sigue siendo
la fase 15. El núcleo v16 sin restarts ni nogoods ya cuesta
−2,2/−1,8 % (Top1465/Forum, A/B entrelazado, guesses idénticos),
y más en fáciles. Los nogoods sin restarts registran decenas de
miles de cláusulas y podan **cero** veces: en búsqueda
sistemática la misma combinación de decisiones no reaparece.
Restarts con nogoods empeoran siempre los guesses (presupuesto
384 conflictos: 112,6 → 113,2 en Forum; 256 geométrico: 120,1;
128: 132,1; 32: 174,2), aunque los nogoods ayudan frente a
restarts solos (120,1 frente a 126,5 a presupuesto 256): no hay
cola pesada que explotar —ningún puzzle de Forum pasa de 512
conflictos y con presupuesto 256 solo reinician 32 de 375— y
aleatorizar una heurística ya buena (grado + bonus bivaluado +
dom/wdeg) solo la empeora, con cualquier amplitud de ruido,
phase saving u orden aleatorio de los barridos. La variante con
nogoods minimizados por borrado (quitar literales mientras el
resto siga contradiciendo por propagación desde la raíz; longitud
media 4,8 en Forum) sí poda sin restarts y baja los guesses a
104,8 en Forum y 10,6 en Top1465, pero cada minimización cuesta
varias propagaciones completas y la velocidad se desploma a
~1.041/s en Forum. Sin razones de propagación tipo 1-UIP no hay
nogoods cortos baratos, y registrar razones encarecería cada
nodo. Queda como experimento documentado tras `--v16`; `--v15`
reproduce el campeón.

### Fase 17 — Paralelismo por lotes como categoría

Objetivo: medir y optimizar el throughput por lotes (`-j N`,
existente desde la V1 sin medir), sin tocar el núcleo campeón.
Primero, el límite de la máquina: `nproc` dice 4, pero un
quemador de CPU puro demuestra cuota sostenida de ~1,5 CPU
(cpu/wall 0,99 con 1 proceso, 1,48 con 2-8; throughput máximo
~1,58×). En sostenido ningún reparto pasa de ~1,5×; en lote
único hay ráfaga (cpu/wall ~3,0-3,4 durante ~10 ms). Son dos
regímenes y se miden por separado; ninguno es comparable con las
cifras monohilo de tdoku/SK_BFORCE2.

La línea base antigua (chunks estáticos contiguos, hilos
relanzados por repetición tras barrera, hilo principal ocioso,
parse con alocación por línea y `--print` mudo en paralelo)
escalaba en sostenido a 1,42× (Top1465, `-j 2`) y 1,37× (`-j 4`).
La cola estática cuesta de verdad: el cuarto contiguo más lento
tarda +12 % sobre la media en Top1465 y +8 % en Forum, un techo
de eficiencia del 89-92 % antes de contar la cuota.

Cambios: reparto dinámico guiado con contador atómico (chunks
decrecientes, tope 64, mínimo 1) sobre todo el lote incluidas
repeticiones, un solo spawn con el hilo principal trabajando,
parse plano directo a `[u8;81]` (wall extremo a extremo en
Kaggle 100k: 232 → 189 ms con `-j 1`, misma tasa interna),
`--print` en paralelo con orden de entrada preservado, y lotes
de menos de 64 puzzles en monohilo aunque se pida `-j`.
Resultados A/B misma sesión: sostenido `-r 40`, Top1465 `-j 4`
116.401 → 119.730/s (+2,9 %) y Forum `-j 2` 17.004 → 17.906/s,
`-j 4` 15.872 → 16.707/s (+5,3 % en ambos); lote único, Top1465
`-j 4` 267.612 → 285.802/s (+6,8 %, 3,44× sobre monohilo,
eficiencia 86 %) y Forum `-j 4` 33.790 → 39.942/s (+18,2 %,
3,37×, eficiencia 84 %), sin degradar el monohilo ni cambiar un
guess. El óptimo sostenido es `-j 2` (1,52-1,54×, ~100 % de la
cuota); el de lote único, `-j 4`. Estático y strided pierden en
lote único (−7 % Top1465, −14/−7 % Forum); chunk fijo 1-16,
guiado y ordenar por givens quedan dentro del ruido entre sí en
sostenido. Proyección etiquetada, no medición: sin cuota, la
eficiencia de ráfaga sugiere ~3,4× sostenido con 4 núcleos si el
reparto dinámico la mantiene.

### Fase 18 — Comparativa en igualdad de condiciones y MRV relajado

La fase 18 tenía dos encargos: medirnos cara a cara con los
referentes en la misma máquina y sesión, y seguir mejorando con el
corpus acumulado.

**Comparativa: ejecutada contra tdoku y Rust Sudoku.** Licencias
verificadas: tdoku BSD-2-Clause y Rust Sudoku (Emerentius) AGPL-3.0
medibles como cajas negras; fsss2 y SK_BFORCE2 sin licencia clara y
JCZSolve con copyright no especificado, fuera. Con aprobación
expresa del usuario se compiló tdoku fuera del repo (commit
`af426180`, 2023-05-24; g++ 13.3 `-O3 -march=native`, variante
AVX512 explícita casi idéntica, AVX2 peor, SCC no compila con g++
13.3). Rust Sudoku (commit `b3f8f469`, 2023-12-04), tras
reconfirmación posterior a un aviso de riesgo de ejecución del
sistema, se midió como biblioteca con un driver propio mínimo (solo
API pública documentada, mismo perfil release que YTTEM,
`target-cpu=native`; configuración estándar y variante documentada
`unchecked_indexing`). Sesión final de tres solvers con
`bench/bench.py`: 9 rondas entrelazadas con orden rotado +
calentamiento, 1 hilo, datasets completos, soluciones de todos
verificadas con validador independiente. Resultado: **Top1465
YTTEM 83.126/s [IQR 82.616-83.432], tdoku 52.110 [51.868-52.346],
Rust Sudoku 45.371 [44.895-45.596] (`unchecked` 45.578); Forum
Hardest YTTEM 11.973 [11.915-12.142], tdoku 5.787 [5.761-5.791],
Rust Sudoku 4.345 [4.324-4.394] (`unchecked` 4.436)**: ganamos a
tdoku por 1,60×/2,07× y a Rust Sudoku por 1,83×/2,76× en esta
máquina, con guesses 10,9/106,8 frente a 8,94/110,4 según la
definición de cada solver (Rust Sudoku no los expone). La estimación
nominal anterior (tdoku a 1,39×/1,07× por delante) se desviaba por
completo para esta máquina: tdoku rinde aquí ~45 % de sus
117.068/12.908 publicados con clang 11 en Intel Ice Lake, frente a
g++ sobre AMD EPYC Zen 4 sin clang disponible. Detalle y crudo en
`bench/BENCHMARK.md` y `bench/fase18c-*.json`.

**Mejoras: lo que no pagó.** Sobre el núcleo fase 15, tras flag y
con A/B entrelazado: hidden singles de fila/columna en el nodo de
ramificación dejaron los guesses idénticos (10,92/112,56) a
−32/−30 % de velocidad — el matching de banda más hidden de caja ya
subsume su efecto antes de ramificar. Naked pairs de caja en el
nodo (vía celdas bivaluadas) bajaron guesses a 9,83/107,66 a
−24/−22 % de velocidad; selectivos o solo en raíz, tampoco.
Hidden pairs de caja: −27/−36 %. Actividad a peers al fallar
(ABS/VSIDS), bonus bivaluado cuadrático y dom/deg ponderado por
dominio de peers empeoraron los guesses de Forum (118-125). Orden
de valores por eliminaciones: descendente baja guesses de Forum a
109,34 pero pierde velocidad en ambos datasets. Es la misma
lección de las fases 12-16: a ~12 µs por puzzle, toda inferencia
que cuesta propagación pierde; solo paga lo que cuesta casi cero
en el nodo.

**Lo que pagó: MRV relajado selectivo.** Admitir celdas
trivaluadas en la selección solo cuando hay como mucho 2 celdas
bivaluadas — donde la elección MRV es pobre — con penalización 40
en el score, y subir el peso del grado de 5 a 7. La interacción
importa: grado 7 sin celdas e3 pierde en ambos datasets. A/B
final, mediana de 15 rondas entrelazadas, `-r 40`, 1 hilo:
Top1465 84.219 → **84.433/s** (+0,3 %), guesses 10,92 → 10,89;
Forum Hardest 11.834 → **12.102/s** (+2,3 %), guesses 112,56 →
106,78 (−5,1 %). En dos sesiones previas del mismo ajuste, Top1465
midió +1,1/−0,1 % (neutro dentro del ruido) y Forum +2,3/+2,1 %
(gana siempre). Fáciles A/B: Kaggle 20k +2,7 %, 17 pistas neutro.
Queda como defecto; `--v15` reproduce el campeón anterior,
`--v18 MODE` y `--v18sel` conservan el banco de pruebas. Soluciones
idénticas a las del campeón fase 15 en ambos datasets completos,
validador independiente OK, modos existentes intactos, release sin
warnings. Nominalmente a 1,39× de tdoku en Top1465 y 1,07× en
Forum, con guesses de Forum (106,8) por debajo de los 113 de
tdoku.

### Fase 19 — Aumentar la ventaja sobre tdoku: guesses sí, velocidad no

Objetivo: ampliar la ventaja de la fase 18 (1,60×/2,07× sobre
tdoku en esta máquina) con velocidad absoluta y portable. Perfil
del campeón por puzzle: Top1465 82,5 iteraciones de propagación,
267 chequeos hidden, 53,6 dígitos de banda, 6,3 nodos con 73
candidatos; Forum 632 iteraciones, 1.647 chequeos, 376 dígitos de
banda, 54,3 nodos con 613 candidatos. Sin fase dominante.

El hallazgo fue de guesses: **orden de valores por frecuencia
ascendente del dígito** en ramas bivaluadas (probar primero el
dígito menos colocado) baja los guesses de Forum de 106,8 a
102,6; combinado con **MRV relajado ampliado** (celdas e3
admitidas con penalización 40 hasta `ne2<=8` desde profundidad
2) baja a 94,9 (−11 %) con Top1465 neutro (10,89→10,88). Pero en
la medición final entrelazada (15 rondas, `-r 40`) el candidato
pierde velocidad: Top1465 82.623→80.774/s (−2,2 %) y Forum
12.003→11.972/s (−0,3 %). Evaluar e3 y ramificar a tres hijos
cuesta más que los guesses ahorrados: la lección 3 otra vez. El
modo 0 del banco (pesos preescalados, semántica del campeón) fue
neutro (+0,2/−0,5 %). Descartados con datos: fixpoint interno de
banda, batch de singles, grado aproximado por conteos de unidad
(guesses 150 en Forum), bonus por peers e3, dirty refinado por
eliminaciones reales (−13/−23 %), selección en dos pasadas,
barridos de parámetros y variantes de compilación/PGO. Todo
queda tras `--v19 MODE` marcado frío para no degradar el layout
del campeón; `--v18champ` reproduce el campeón fase 18. La
ventaja sobre tdoku en esta máquina queda como estaba; en
Intel+clang sigue sin medirse.

### Fase 20 — Gatear la vía guesses y abaratar el nodo

Se intentó convertir en velocidad las palancas de guesses de la
fase 19 gateándolas por profundidad o huecos restantes, y
abaratar el nodo con micro-variantes nuevas. El gateo fracasa
por una razón instructiva: el beneficio del orden de valores por
frecuencia ascendente vive en nodos someros —gateado a
profundidad ≥1 los guesses de Forum ya empeoran (107,2 frente a
106,8 del campeón y 102,6 sin gatear)—, así que no existe un
régimen «solo Forum» separable por profundidad o tamaño. El MRV
relajado ampliado gateado tampoco paga en ambos datasets. Como
inferencia nueva se probó el **matching conjunto H×V exacto por
dígito** (soporte exacto de colocaciones en las 9 cajas): a
profundidad ≤2 baja los guesses a 9,2/82,8, pero a ~8× el
coste; acotado por trabajo deja de eliminar y sigue costando.
Es la lección 3 en su forma más pura: la inferencia que cuesta
enumeraciones no paga a 12-83 µs/puzzle.

El único candidato con datos a favor es de coeficientes:
**bonus bivaluado 0,75 y bump 1,010** (frente a 1,0 y 1,015)
bajan los guesses de Forum un 1,3 % (40.043→39.514) con
Top1465 neutro (+0,1 %), combinado con cola-recursión del
último hijo de semántica exacta (guesses idénticos por sí
sola). La medición final entrelazada se hizo bajo carga externa
de otro agente (generación de tableros extreme compartiendo la
cuota de CPU): ratios emparejados por ronda de +0,8/+1,5 % en
tiempo CPU y −1,5/+0,2 % en tasa, con repetición de cribado en
−0,2/+1,7 % CPU. Sin ganancia repetible demostrable en ambos
datasets bajo esa carga, no se integró entonces. La
re-medición en limpio (2026-12-26, dos sesiones A/B
entrelazadas de 15 rondas, `-r 40`) dio Top1465 neutro
(−0,25/+0,66 % de mediana, emparejado 0,997/1,003) y Forum
+1,29/+1,28 % (emparejado 1,012/1,012), con guesses de Forum
106,8→105,4: **se integra como campeón defecto** y
`--v18champ` reproduce la fase 18. Descartados además: prefilter exacto de bivp,
once/twice en 2 cadenas, prechequeo OR de banda, orden
banda-antes-que-hidden, fallthrough hidden→banda, tablas peer
lo/hi, candidato único sin selección y score en punto fijo.

### Fases 21-28 — La noche del throughput y el techo de la arquitectura

La fase 20 integra su candidato (cola-recursión + biv 0,75 + bump
1,010) tras re-medición en limpio en dos sesiones: Forum +1,28/+1,29 %
repetible, Top1465 neutro. La noche de las fases 21-28 separó
métricas —latencia monohilo, throughput por lotes, máquina entera—
sin vender throughput como latencia: SIMD entre puzzles (8 lanes
AVX-512) pierde en duros (0,82× Top1465, 0,73× Forum) y gana en
fáciles, así que queda como `--batch` opt-in (fase 24); el
interleaving escalar no paga en ninguna granularidad; la latencia
especulativa work-stealing (`--spec`, fase 25) baja la mediana de
Forum de ~72 a ~30 µs en ráfaga pero pierde en sostenido por la
cuota de CPU de la máquina de medición. Lo que sí pagó en el campeón
escalar: init SWAR + parse stride (Kaggle +28,6 %, fase 21), escaneo
hidden sin iterar dígitos muertos (+19 % Top, +14 % Forum, fase 22),
singles sin bucle de dígitos vacíos y selección con reúso (fase 23),
camino lite64 para fáciles con política por givens y gate de guesses
para duros (Forum 105,4→99,1 guesses, fase 25), LTO thin (+2-3 % en
duros, fase 27) y auditoría completa sin hallazgos altos (fase 28).
La fase 26 demostró el techo: ninguna palanca algorítmica nueva
supera el 2 % repetible y un 100× monohilo en latencia es
inalcanzable con esta arquitectura. Medición final fase 28:
103.972/s Top1465 y 15.176/s Forum frente a 51.981/5.806 de tdoku en
la misma sesión (2,00×/2,61×), Kaggle 1.250.047/s, 17 pistas
213.947/s.

### Fase 29 — Loop adversarial: el orden de valores por etiqueta

El corpus extreme propio (134 tableros generados optimizando contra
nuestro solver) nos costaba 40,4 guesses/puzzle frente a 5,55 de
tdoku. Dividiendo el corpus en entrenamiento/reserva antes de
diseñar (semilla 20261229) y generando 51 adversarios frescos
contra el campeón fase 28 (recocido sobre pistas, unicidad con
conteo tope 2, semillas 20261230-20261232, divididos 25/26), el
diagnóstico fue que la debilidad no era la propagación —hidden en
filas/columnas y locked son no-op sobre el matching de banda, y
pairs solo baja a ~29 guesses— sino el **orden de valores por
etiqueta de dígito**: permutar las etiquetas de los tableros de
entrenamiento baja los guesses del campeón de 40,4 a ~25,5 sin
cambiar el puzzle. Con la misma propagación, primera celda
bivaluada hace 9,2 guesses, grado mínimo 7,0 y ramificación por
tríada 4,8 en entrenamiento, pero en neutros el grado es
imprescindible (Top1465 21,3 frente a 11,9; Forum 241 frente a
126), así que la mejora es gateada por régimen de raíz: si tras la
propagación raíz quedan ≥4 celdas bivaluadas y ≤56 sin resolver
(disjunto del gate duro de la fase 25), las ramas bivaluadas
prueban primero el dígito con menos casas restantes, invariante a
permutación de etiquetas salvo empates. Validación A/B
entrelazada (11 rondas, mediana, 1 hilo): extreme entrenamiento
56.847→109.168/s (40,4→21,1 guesses), reserva 58.097→104.916/s
(40,3→21,5), frescos entrenamiento 72.294→109.295/s y reserva
61.945→124.226/s (43,7→19,5), dual 64.709→86.734/s, con Top1465
−1,5 %, Forum −0,8 %, Kaggle +2,5 % y 17 pistas −0,6 % en mediana
(ratios emparejados 0,990-1,009: dentro de ~1 % de ruido).
Integrado como defecto; `--v28champ` reproduce la fase 28.
Descartados con datos: tríada/primera-e2/grado mínimo siempre,
orden inverso, frecuencia descendente, pairs en raíz o por nodo,
switch a tríada tras presupuesto y restart a tríada+pairs (todos
ganan en extreme y pierden en Top/Forum). Queda para una fase 30
la selección por grado máximo, explotable por geometría, y la
ausencia de ramificación por tríada en el régimen elegible: en
extreme completo seguimos a 21,3 guesses frente a 5,54 de tdoku,
aunque la brecha de tasa baja de ~2,0× a 1,15×.

### Fase 30 — Loop adversarial contra la 29: el peso del grado

Repitiendo el loop contra el campeón fase 29 congelado (recocido
sobre pistas, unicidad tope 2, semillas 20261234/20261237,
400.000 evaluaciones, sembrado solo desde entrenamiento fase 29,
distancia de pistas ≥4 frente a todo el corpus), el adversario
sigue encontrando tableros muy duros: 177 archivados con ≥25
guesses (media 38,7, máx 74), divididos 88/89
entrenamiento/reserva antes de diseñar. El diagnóstico con
réplica exacta cambia de canal: permutar etiquetas ya no mueve
los guesses (38,7→38,4 en f30-train) y la geometría solo baja a
32,9-35,2; la debilidad es el **peso del grado en el score de
selección** (`degree*7 + bivp*0,75 + 5*w`) en el régimen elegible
de la fase 29, donde grado mínimo haría 6,1 guesses y max-bivp
9,9 frente a 38,7 del campeón (tdoku: 3,26). La mejora, no
probada en la fase 29, es reponderar el score solo en ese
régimen: `degree*1 + bivp*2 + 5*w`, con coeficientes en locales
del marco para no pagar cargas en el bucle. Validación A/B
entrelazada (11 rondas, mediana, 1 hilo): f30 entrenamiento
53.318→173.559/s (38,7→9,7 guesses, 3,25×), reserva
54.529→159.019/s (38,6→10,6, 2,92×), extreme fase 29
entrenamiento/reserva 1,94×/1,90×, dual 1,91×, con Top1465
0,996×, Forum 1,007×, Kaggle y 17 pistas dentro de ~1 % de ruido
y guesses neutros idénticos. Contra cajas negras en la misma
sesión ya ganamos también en el corpus adversarial: f30-train
177.095/s frente a tdoku 143.051/s (3,26 guesses) y Rust Sudoku
118.606/s; extreme completo 201.386/s y 8,7 guesses frente a
tdoku 108.436/s y 5,55. Integrado como defecto; `--v29champ`
reproduce la fase 29 exacta y `--v28champ` la 28. Descartados:
desempate estructural/eps-tie, switch tras presupuesto a
primera-e2/grado mínimo/max-bivp/pairs/tríada, pairs siempre, e3
en elegible y peer-descendente sobre la reponderación. Queda
para una fase 31 el recocido contra la 30, que explotará el
score dw1/bw2 y el gate de raíz; seguimos a 9,7/10,6 guesses en
f30 frente a 3,26 de tdoku en entrenamiento.

### Fase 31 — Loop adversarial contra la 30: el orden houses_asc

Tercera iteración del loop, contra el campeón fase 30 congelado:
800.000 evaluaciones de recocido sobre pistas (pure/boundary,
semillas 20261239/20261240 desde entrenamiento y
20261242/20261243 desde el piloto hard, unicidad tope 2, distancia
≥4) archivan 105 tableros con media 23,8 guesses del campeón 30
(máx 64), divididos 53/52 entrenamiento/reserva antes de diseñar
(semilla 20261244). El 91 % cae dentro del régimen elegible
(ne2≈8, nu≈48) y solo 8 en la frontera del gate: el borde apenas
es explotable. El diagnóstico con réplica exacta muestra que el
canal ya no es la etiqueta ni la geometría (permutar/transponer
apenas mueve los guesses) sino el **orden de valores houses_asc**
de la fase 29: houses_desc haría 9,1 guesses en f31-train frente
a 23,6 del campeón (tdoku: 4,85), porque fail-first es el orden
para refutar, no para encontrar la primera solución. Como
houses_desc en todo el elegible cuesta en Top1465, la mejora vive
en un sub-régimen de raíz nu≤50 (76 % del elegible adversarial
frente a 19 % en Top): orden houses_desc, score
`degree*0 + bivp*2 + 5*w`, admisión trivaluada con penalización
10, y elegible ampliado a ne2≥3. Validación A/B entrelazada
(11 rondas, mediana, 1 hilo): f31 entrenamiento
83.800→146.968/s (23,6→11,6 guesses, 1,75×), reserva
75.340→152.519/s (24,0→11,5, 2,02×), extreme f30
entrenamiento/reserva 1,18×/1,29×, f29 1,03×/1,08×, dual 0,95×
con los mismos guesses, y neutros dentro de ~1 % emparejado
(Top 0,996, Forum 0,990, Kaggle 0,993, 17 pistas 0,993). En
f31-train ganamos en tasa a tdoku (148.843 frente a 99.752/s)
con más del doble de guesses (11,6 frente a 4,85). Integrado como
defecto; `--v30champ` reproduce la fase 30 exacta. Descartados:
houses_desc/freq/peer en todo el elegible, umbrales de diferencia
de casas, grado mínimo, dw negativo, pesos por literal, switch a
tríada/pairs tras presupuesto y ampliar el gate a nu≤58/60. El
sub-régimen nu≤50 es ahora el canal que explotará el recocido de
una fase 32.

### Fase 32 — Loop adversarial contra la 31: el régimen alt y cierre

Cuarta y última iteración, contra el campeón fase 31: 600.000
evaluaciones de recocido (pure/mid/sub/pure, semillas
20261245-20261248, desde entrenamiento y desde el piloto hard,
unicidad tope 2, distancia ≥4) archivan 156 tableros con media
20,0 guesses del campeón 31 (máx 47), divididos 78/78
entrenamiento/reserva antes de diseñar (semilla 20261249). El
régimen raíz se reparte sub (nu≤50) 93, medio (nu 51-56) 56 y
fuera del elegible 7: el recocido explota ambos lados del umbral
de la fase 31. El diagnóstico muestra que cualquier orden de
valores fijo por régimen es el canal (houses_asc en todo el
elegible haría 13,4 guesses en f32-train frente a 20,2, pero dual
exige houses_asc en el medio y el train antiguo houses_desc en
sub), y que voltear el dw sin gate es oscilación (f32-train 10,2,
Top1465 10,8→12,5 guesses). Lo intrínseco —hidden pairs en raíz
más probing elim depth≤1— deja 7,9 guesses en f32-train y 9,9 en
Top, pero cuesta −26 % de tasa en Top en el binario real. La
separación que paga es por rasgos de raíz de coste cero: los
tableros tipo extreme tienen candidatos/nu≈3,42 y grado medio de
celdas bivaluadas≈10,3 frente a 3,60/11,3 en Top. La mejora es un
régimen alt dentro del elegible (cand/nu≤3,55 y grado medio
≤11,4): orden de valores invertido y dw −1/−0,5 en sub/medio;
fuera, campeón 31 exacto (`--v31champ`). Validación A/B
entrelazada (11 rondas, mediana, 1 hilo): f32 entrenamiento
77.921→115.227/s (20,2→12,9 guesses, 1,48×), reserva
76.897→108.141/s (19,9→13,7, 1,41×, 11/11 rondas), f31/f30
train y holdout entre 0,97× y 1,07×, dual 1,01× y neutros
dentro de ~1 % emparejado (Top 1,003, Forum 0,991, Kaggle
0,986-0,994, 17 pistas 1,008). En f32-train/holdout ganamos en
tasa a tdoku (113.420/108.198 frente a 100.086/90.472/s) con
~2,5× sus guesses (12,9/13,7 frente a 4,88/5,94). Descartados:
orden fijo único, dw negativo sin gate, probing y pairs en
todas sus variantes limitadas (coste por nodo), triada en raíz,
switch/restart tras presupuesto y pesos por literal.

**Cierre del loop (fases 29-32).** Campeón fase 32 frente a fase
28 en la misma sesión: extreme completo 53.278→222.200/s
(40,4→6,7 guesses, 4,17×), dual 63.810→158.191/s (2,48×),
Top1465 102.376→99.525/s, Forum 14.924→14.752/s, Kaggle
1.230.381→1.243.764/s y 17 pistas 212.309→209.774/s; frente a
tdoku caja negra en la misma sesión: extreme 222.200 frente a
93.419/s (6,7 frente a 5,55 guesses), Top1465 99.778 frente a
46.945/s (10,8 frente a 8,95) y Forum 15.073 frente a 5.167/s
(99,1 frente a 109,9). El sesgo original del corpus extreme
—perder ~2× en tasa contra tdoku con 7,3× sus guesses— queda
invertido sin pagar en los neutros. La debilidad residual es de
guesses, no de tasa: 12,9/13,7 frente a 4,88/5,94 de tdoku en el
corpus f32, y el régimen alt es el siguiente canal explotable.
Las vías con recorrido tras el loop son probing/pairs con
reutilización del estado propagado, ramificación por
tríada/unidad-dígito sin escaneo por nodo, representación nueva
y medición en Intel+clang.

## 5. Resultados

### 5.1 Evolución del campeón

Cifras absolutas de la sesión de cada fase (la máquina varía ~10 %
entre sesiones; los porcentajes A/B de la sección 4 son la
comparación fiable).

| Fase | Top1465 (puzzles/s) | Guesses | Forum (puzzles/s) | Guesses | Hito |
|---|---:|---:|---:|---:|---|
| 1 | 18.442 | 24,8 | 2.483 | 316,5 | V1 escalar |
| 6 | 20.375 | 20,1 | 3.284 | 265,9 | Hidden sucios corregidos |
| 7 | 21.058 | 18,4 | 3.381 | 245,6 | Papers: last-conflict, dom/wdeg |
| 8 | 45.873 | 16,3 | 6.700 | 170,2 | Bitboards por dígito |
| 9 | 60.974 | 11,9 | 8.114 | 126,5 | Matching de banda (PEXT) |
| 10 | 71.243 | 11,9 | 9.544 | 126,5 | Camino caliente; supera a fsss2 |
| 11 | 76.152 | 11,9 | 9.958 | 126,5 | Micro-optimización |
| 12 | 74.680 | 11,4 | 10.485 | 114,4 | dom/wdeg por celda |
| 13 | 79.692 | 11,4 | 11.551 | 114,4 | Dirty estrecho; supera a JCZSolve |
| 14 | 83.608 | 10,9 | 11.571 | 112,6 | Bonus bivaluado, in situ |
| 15 | 84.179 | 10,9 | 11.934 | 112,6 | Estado 208 B, score escalado |
| 18 | 84.433 | 10,9 | 12.102 | 106,8 | MRV relajado selectivo, grado×7 |
| 20 | 83.350 | 10,9 | 12.087 | 105,4 | Coeficientes biv 0,75, bump 1,010 |
| 22 | ~96.000 | 10,9 | ~13.900 | 105,4 | Hidden dirty_digits/narrow + init SWAR |
| 25 | 102.688 | 10,9 | 14.852 | 99,1 | Singles diferidos, easy lite64, gate guesses |
| 28 | 103.972 | 10,9 | 15.176 | 99,1 | LTO thin + auditoría; tdoku misma sesión 51.981/5.806 |
| 29 | 103.141 | 10,9 | 15.149 | 99,1 | Loop adversarial: orden por casas en elegible |
| 30 | 101.045 | 10,9 | 15.142 | 99,1 | Loop: score dw1/bw2 en elegible |
| 31 | 102.049 | 10,8 | 14.763 | 99,1 | Loop: sub-régimen nu≤50 houses_desc/dw0 |
| 32 | 100.111 | 10,8 | 15.035 | 99,1 | Loop y cierre: régimen alt por rasgos de raíz |

La fase 16 (nogoods+restarts) no produjo campeón: quedó como
experimento tras `--v16`. La fase 17 no tocó el núcleo: convirtió
el paralelismo por lotes en categoría medida (reparto dinámico
guiado; ~3,4× en lote único con `-j 4`, ~1,5× sostenido por la
cuota de CPU de la VM). La fase 18 ejecutó la comparativa cara a
cara contra tdoku y Rust Sudoku (ganamos 1,60×/2,07× a tdoku y
1,83×/2,76× a Rust Sudoku en esta máquina; ver 5.2) y
dejó un campeón monohilo nuevo por selección MRV relajada
selectiva. La fase 19 no produjo campeón: bajó guesses de Forum
un 11 % con orden de valores por frecuencia y MRV relajado
ampliado, pero perdió velocidad. La fase 20 tampoco: gatear esa
vía por profundidad destruye su beneficio, el matching conjunto
H×V exacto por dígito baja guesses a 82,8 en Forum a ~8× el
coste, y el candidato de coeficientes (biv 0,75, bump 1,010)
no demostró ganancia repetible bajo carga externa. En puzzles
fáciles, el campeón final mide ~619.000/s en Kaggle 20k y
~187.400/s en 17 pistas 20k en su sesión. El modo de menos guesses, `--v13logic`,
deja 3,3/47,1 guesses a 62.831/8.678/s en su sesión.

### 5.2 Tabla final frente a los referentes

Dos tablas, porque miden cosas distintas. La primera es la
comparativa real en igualdad de condiciones (esta máquina, AMD
EPYC; tdoku con g++ 13.3 `-O3 -march=native`, nosotros y Rust
Sudoku con Rust `target-cpu=native`; mediana de 9 rondas
entrelazadas de tres solvers):

| Solver | Top1465 (puzzles/s) | Forum Hardest (puzzles/s) |
|---|---:|---:|
| **Este trabajo (fase 18)** | **83.126** | **11.973** |
| tdoku (medido aquí) | 52.110 | 5.787 |
| Rust Sudoku (medido aquí) | 45.371 | 4.345 |
| Rust Sudoku `unchecked_indexing` | 45.578 | 4.436 |

La segunda es la nominal de siempre, con cifras ajenas publicadas en
otro hardware (clang 11, Intel Ice Lake) y las nuestras de la sesión
final de la fase 18:

| Solver | Top1465 (puzzles/s) | Forum Hardest (puzzles/s) |
|---|---:|---:|
| tdoku (publicado) | 117.068 | 12.908 |
| SK_BFORCE2 (publicado) | 86.535 | 7.248 |
| **Este trabajo (fase 18)** | **84.433** | **12.102** |
| JCZSolve (publicado) | 77.888 | 6.596 |
| fsss2 (publicado) | 69.752 | 6.391 |

La lectura honesta: en esta máquina somos el solver más rápido de
los tres medidos, por 1,60×/2,07× sobre tdoku y 1,83×/2,76× sobre
Rust Sudoku; la estimación nominal que nos ponía a 1,39×/1,07× por
detrás de tdoku no describía esta máquina, porque tdoku rinde aquí
~45 % de su cifra publicada. En Intel+clang, su terreno, tdoku
probablemente recupera gran parte de la ventaja, y
SK_BFORCE2/JCZSolve/fsss2 (licencia no clara) no se pudieron medir:
no hay título mundial, hay un primer puesto local bien medido y una
lección sobre comparaciones entre hardwares.

### 5.3 Objetivos conseguidos y no conseguidos

- **Factor 10 sobre tdoku: no.** Se partió de 6,3× por debajo en
  Top1465 y se llegó a 1,4× por debajo: una mejora propia de ~4,6×
  (18.442 → 84.433/s) y ~4,9× en Forum (2.483 → 12.102/s).
- **Mejor solver del mundo: no demostrado.** En esta máquina
  ganamos a tdoku (1,60×/2,07×) y a Rust Sudoku (1,83×/2,76×) cara
  a cara, pero en su terreno
  publicado (Intel+clang) tdoku marca cifras que no alcanzamos, y
  varios referentes no se pudieron medir.
- **Superar a fsss2 y JCZSolve en Top1465: sí**, nominalmente, en
  las fases 10 y 13 respectivamente.
- **Categorías**: modos de menos guesses (`--v13logic`, 3,3/47,1,
  por debajo de tdoku en guesses), conteo/unicidad (`--count`),
  paralelismo por lotes medido como categoría (fase 17: ~3,4× en
  lote único con `-j 4`, ~1,5× sostenido por cuota de VM) y
  rendimiento en fáciles
  (637.439/s en Kaggle) quedaron cubiertos; explicación humana,
  generación y variantes no se desarrollaron.
- **Registro completo**: cada fase dejó campeón reproducible, cifras
  A/B y descartes documentados, incluidos los fracasos.

### 5.4 Lecciones aprendidas

1. **La representación manda.** El mayor salto (+101 %) no vino de
   una heurística sino de cambiar candidatos-por-celda por
   bitboards-por-dígito. La inferencia paga cuando la representación
   la hace casi gratis; antes de eso, tríadas escalares (fase 4) y
   SIMD de tablero completo (fase 5) fracasaron por coste por nodo.
2. **SIMD solo paga con significado.** Un vector debe ser una unidad
   (caja, banda, dígito), no el tablero entero.
3. **Guesses no es velocidad.** Probing, SCC y pairs bajan guesses
   hasta por debajo de tdoku y aun así pierden en puzzles/s: cada
   unidad de inferencia cuesta propagación, y a ~12 µs por puzzle el
   presupuesto es brutal.
4. **El dirty tracking es donde se gana o se pierde.** Corregirlo
   (fase 6) y estrecharlo (fases 10, 13) pagó más que muchas
   heurísticas; complicarlo (dirty combinado u128, fase 15) perdió.
5. **Copiar estado gana a deshacer.** Con estados de 162-224 bytes,
   la copia por nodo venció al trail/undo y al DPLL incremental en
   todas las fases en que se compararon.
6. **Medir A/B en la misma sesión o no medir.** Con una deriva de
   máquina del ~10 % entre sesiones, varias «mejoras» aparentes eran
   ruido; el entrelazado con mediana lo separó de las reales, y
   obligó a no dar por cazado a SK_BFORCE2 pese a medianas de
   86.123/s en sesiones rápidas.
7. **La literatura orienta, el benchmark decide.** dom/wdeg y
   last-conflict pagaron; phase saving, actividad sola y probing en
   raíz, respaldados en otros contextos, no. Sin restarts ni
   componentes, parte del arsenal SAT no tiene dónde agarrarse en
   sudoku.
8. **El layout del binario es una variable.** Añadir código
   experimental degradó el camino por defecto en torno a un 1-2 % en
   alguna medición; retirar los descartes formó parte de integrar.
9. **Sin cola pesada no hay restarts que valgan.** Nogoods y
   restarts (fase 16) son sólidos y podan, pero a esta escala
   —máximo <512 conflictos por puzzle en Forum Hardest— el trabajo
   descartado y la aleatorización de una heurística ya buena
   cuestan más que lo que el aprendizaje ahorra; y los nogoods
   cortos sin razones 1-UIP cuestan propagaciones, la misma
   moneda que ya hundió al probing.
10. **El paralelismo se mide contra la máquina, no contra el
    deseo.** La cuota de ~1,5 CPU de la VM (demostrada con un
    quemador puro, cpu/wall 1,48) topaba el sostenido en ~1,5×
    hiciera lo que hiciera el reparto; lo que el reparto dinámico
    sí recuperó fue la cola estática (+12 % del cuarto más lento)
    y la ráfaga de lote único (3,44× con `-j 4`, eficiencia
    86 %). Sin separar sostenido de ráfaga, cualquier cifra de
    escalado es humo.

### 5.5 Trabajo futuro

- El ~1-3 % que falta para SK_BFORCE2 en Top1465 exige bajar guesses
  sin pagar propagación (la vía probing/pairs ya demostró que no
  paga) o una representación nueva; el perfil no muestra una fase
  dominante que abaratar.
- Nogood learning con restarts se exploró en la fase 16 y no pagó
  a esta escala; solo reviviría con razones 1-UIP integradas en la
  propagación o en puzzles mucho más duros, con cola pesada real.
  Impact-Based Search completo (Refalo) sigue sin explorar.
- Categorías no desarrolladas: explicación con técnicas humanas,
  generación de puzzles, variantes (Killer, X, etc.) y rating.
- SIMD entre puzzles para throughput en fáciles, la otra mitad de
  la ruta al 10× en throughput; el paralelismo por lotes ya quedó
  medido como categoría en la fase 17.
- Si algún día hay Intel+clang, repetir la comparativa de tres en
  el terreno de tdoku para cerrar el ranking entre hardwares; y
  medir SK_BFORCE2/JCZSolve/fsss2 solo si aparece licencia clara o
  permiso.

## 6. Reproducibilidad

Código en `src/main.rs`, `src/batch.rs` y `src/spec.rs`,
historial y cifras en `README.md`, investigación de papers en
`RESEARCH.md`, prototipos de la fase 8 en `proto/`, datasets en
`data/data/` (no redistribuidos; ver `bench/fetch_data.sh`)
(`puzzles3_magictour_top1465`, `puzzles6_forum_hardest_1106` con 375
puzzles en el fichero, `puzzles0_kaggle`, `puzzles2_17_clue`).

```sh
export PATH=$HOME/.cargo/bin:$PATH
cargo build --release
# Campeón fase 18 (defecto; --v15 reproduce el de la fase 15), 1 hilo, 40 repeticiones:
./target/release/yttem-sudoku -r 40 < data/data/puzzles3_magictour_top1465
# Campeón fase 30 (antes del sub-régimen fase 31):
./target/release/yttem-sudoku --v30champ -r 40 < data/data/puzzles3_magictour_top1465
# Campeón fase 29 (antes de la selección reponderada fase 30):
./target/release/yttem-sudoku --v29champ -r 40 < data/data/puzzles3_magictour_top1465
# Campeón fase 28 (antes del gate adversarial fase 29):
./target/release/yttem-sudoku --v28champ -r 40 < data/data/puzzles3_magictour_top1465
# Campeones anteriores:
./target/release/yttem-sudoku --v14 -r 40 < data/data/puzzles3_magictour_top1465
./target/release/yttem-sudoku --v13 -r 40 < data/data/puzzles3_magictour_top1465
./target/release/yttem-sudoku --v12 -r 40 < data/data/puzzles3_magictour_top1465
./target/release/yttem-sudoku --v11 -r 40 < data/data/puzzles3_magictour_top1465
./target/release/yttem-sudoku --v10 -r 40 < data/data/puzzles3_magictour_top1465
./target/release/yttem-sudoku --v9  -r 40 < data/data/puzzles3_magictour_top1465
./target/release/yttem-sudoku --v8  -r 40 < data/data/puzzles3_magictour_top1465
./target/release/yttem-sudoku --fase7 -r 40 < data/data/puzzles3_magictour_top1465
# Experimento fase 16 (nogoods+restarts, no integrado):
./target/release/yttem-sudoku --v16 --v16budget 256 --v16stats < data/data/puzzles6_forum_hardest_1106
# Menos guesses y conteo de unicidad:
./target/release/yttem-sudoku --v13logic < data/data/puzzles3_magictour_top1465
./target/release/yttem-sudoku --count < data/data/puzzles3_magictour_top1465
# Soluciones para verificación:
./target/release/yttem-sudoku --print < data/data/puzzles3_magictour_top1465
# Paralelismo por lotes (fase 17; sostenido vs lote único):
./target/release/yttem-sudoku -r 40 -j 2 < data/data/puzzles3_magictour_top1465
./target/release/yttem-sudoku -j 4 --print < data/data/puzzles6_forum_hardest_1106
```

El dataset se lee por stdin, una línea de 81 caracteres por puzzle
(`1`-`9` para givens, `0` o `.` para vacías); las líneas de
comentario se filtran. La salida de benchmark va a stderr con
`puzzles=`, `solved=`, `guesses=`, `rate=` y `guesses_per=`. La build
usa `target-cpu=native`: compilar en la máquina de medición.

## Referencias

Solo se citan fuentes cuyos datos constan en RESEARCH.md; no se han
inventado citas ni DOI.

- Boussemart, F., Hemery, F., Lecoutre, C. & Saïs, L. «Boosting
  systematic search by weighting constraints». ECAI 2004, pp. 146-150.
- Lecoutre, C., Saïs, L., Tabary, S. & Vidal, V. «Reasoning from last
  conflict(s) in constraint programming». Artificial Intelligence 173
  (2009) 1592-1614.
- Lecoutre, C. et al. «Nogood Recording from Restarts». IJCAI 2007.
- Refalo, P. «Impact-Based Search Strategies for Constraint
  Programming». CP 2004, LNCS 3258, pp. 557-571.
- Michel, L. & Van Hentenryck, P. «Activity-Based Search for Black-Box
  Constraint-Programming Solvers». CPAIOR 2012. arXiv:1105.6314.
- Moskewicz, M. W. et al. «Chaff: Engineering an Efficient SAT
  Solver». DAC 2001. (VSIDS.)
- Pipatsrisawat, K. & Darwiche, A. «A Lightweight Component Caching
  Scheme for Satisfiability Solvers». SAT 2007, LNCS 4501,
  pp. 294-299. (Phase saving.)
- Biere, A. Técnicas de inprocessing en Lingeling/CaDiCaL: probing de
  literales fallidos y SCC del grafo de implicaciones binarias.
  SAT Competition 2017 solver descriptions.
- Brélaz, D.; Bessière, C. & Régin, J.-C. Heurísticas dom/deg y
  dom+deg (resumen en Ortiz-Bayliss et al., GECCO 2012).
- Dillon, T. tdoku: solver DPLL con variables auxiliares de tríada,
  estado de caja SIMD de 256 bits y bandas de 6 configuraciones.
  https://t-dillon.github.io/tdoku/ — tabla de referencia con
  SK_BFORCE2 (GPenet, 2018), JCZSolve (Zhouyundong et al.,
  2012-2016) y fsss2 (Dobrichev, 2014-2015).
- emerentius. Solver de sudoku en Rust basado en JCZSolve.
  https://github.com/emerentius/sudoku/

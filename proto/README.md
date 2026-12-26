# Prototipos de la fase 8

Tres arquitecturas prototipadas en paralelo antes de elegir el núcleo
actual (ganó `proto-digit`, bitboards por dígito; ver PAPER.md fase 8):

- `proto-digit/` — bitboards u128 por dígito (el ganador).
- `proto-band/` — tríadas/bandas tipo tdoku (menos guesses, nodo caro).
- `proto-hybrid/` — raíz fuerte + núcleo barato.

Son programas sueltos sin Cargo: se compilan con
`rustc -O -C target-cpu=native main.rs` dentro de cada carpeta y leen
puzzles por stdin como el solver principal. Se conservan como
evidencia del experimento, no se mantienen.

# proto-f32 — réplica Python del campeón fase 31

`replica32.py` extiende la réplica de `proto-f30/` con los regímenes
de la fase 31; su configuración `cfg31()` reproduce guess a guess el
campeón de la fase 31. Lo usa `corpus/extreme_f32.py` para evaluar
candidatos del recocido adversarial de la fase 32.

El binario congelado original no se distribuye: el solver del repo
reproduce ese campeón con `--v31champ` tras `cargo build --release`.
Equivalencia comprobada en guesses totales:

| Dataset | réplica `cfg31()` | `--v31champ` |
|---|---:|---:|
| `corpus/splits/yttem-extreme-f32-train.txt` | 1572 | 1572 |
| `corpus/splits/yttem-extreme-f32-holdout.txt` | 1551 | 1551 |
| `corpus/splits/yttem-extreme.txt` | 957 | 957 |

`tools/certify.py` repite esta comprobación automáticamente.

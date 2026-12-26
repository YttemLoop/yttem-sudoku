# proto-f30 — réplica Python del campeón (fases 29-31)

`replica.py` reproduce guess a guess, sin velocidad, el campeón de la
fase 29 (configuración por defecto) y, con los coeficientes elegibles
de la fase 30 (`Cfg(degw_eligible=1.0, bivw_eligible=2.0,
wcoef_eligible=5.0)`), el campeón de la fase 30. Lo usa
`corpus/extreme_f31.py` para evaluar candidatos del recocido sin
invocar el binario en cada paso.

Los binarios congelados originales (`champ29`, `champ30`) no se
distribuyen: el solver del repo los reproduce con los flags
`--v29champ` y `--v30champ` tras `cargo build --release`.
Equivalencia comprobada en guesses totales:

| Dataset | réplica champ30 | `--v30champ` |
|---|---:|---:|
| `corpus/splits/yttem-extreme-f30-train.txt` | 853 | 853 |
| `corpus/splits/yttem-extreme-f30-holdout.txt` | 945 | 945 |
| `corpus/splits/yttem-extreme.txt` | 1169 | 1169 |

`tools/certify.py` repite esta comprobación automáticamente.

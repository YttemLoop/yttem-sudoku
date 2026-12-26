# Driver de benchmark para Rust Sudoku

Driver mínimo, código propio, que usa solo la API pública documentada
de la librería `sudoku` de Emerentius para medirla como caja negra
(ver `../BENCHMARK.md`).

**Licencia:** la librería es **AGPL-3.0**. Publicar este fuente no
dispara la AGPL, pero el binario compilado que la enlaza es obra
combinada AGPL: distribuirlo o servirlo por red obliga a ofrecer el
fuente completo bajo AGPL. Úsalo solo para medir localmente o en CI
sin subir el binario como artefacto.

```sh
cargo build --release            # configuración estándar
cargo build --release --features unchecked
```

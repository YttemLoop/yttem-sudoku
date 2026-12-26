//! Solver SIMD por lotes: 8 puzzles por vector AVX-512 (fase 22b).
//!
//! Integración en `main.rs`: basta `mod batch;` y despachar tras el
//! parseo a filas planas `[u8; 81]` que ya hace el campeón:
//!
//! ```ignore
//! mod batch;
//! // con --batch (y -j N si se quiere paralelismo entre hilos):
//! let res = if threads > 1 {
//!     batch::solve_batch_parallel(&flat, repeat, print_sol, threads)
//! } else {
//!     batch::solve_batch(&flat, repeat, print_sol)
//! };
//! match res {
//!     Some(r) => { solved = r.solved; total_guesses = r.guesses;
//!                  for sol in &r.solutions { println!("{sol}"); } }
//!     None => { /* sin AVX-512: camino escalar de siempre */ }
//! }
//! ```
//!
//! API pública (mínima, sin flags de experimento):
//! - [`available`]: ¿soporta la CPU AVX-512F/DQ/BW + VPOPCNTDQ + BMI2?
//! - [`solve_batch`]: un hilo, un grupo de 8 lanes con refill.
//! - [`solve_batch_parallel`]: `threads` hilos, cada uno con su grupo
//!   de 8 lanes, repartiéndose las tareas por una cola atómica de
//!   bloques guiados (grandes al principio, de 8 al final).
//!
//! Semántica común: la entrada son filas planas de 81 bytes (`b'1'..=b'9'`
//! = given; cualquier otro byte, `b'0'`/`b'.'` incluidos, = vacío). Se
//! resuelve la lista `repeat` veces; `solved` y `guesses` cuentan todas
//! las pasadas y `solutions` trae solo la primera pasada, en orden de
//! entrada y solo de los puzzles resueltos (como `--print` del campeón;
//! vacía si `print == false`). `guesses` cuenta cada dígito de rama
//! intentado, igual que el campeón. Puzzles inválidos (givens duplicados
//! en una unidad) o sin solución cuentan en el total pero no en
//! `solved`; un tablero completo válido cuenta como resuelto.
//! Devuelven `None` si la CPU no soporta las features (o no es x86_64)
//! para que `main` caiga al solver escalar; con la lista vacía o
//! `repeat == 0` devuelven `Some` con todo a cero sin mirar la CPU.
//!
//! Configuración fija, la mejor medida en la fase 22b (ver
//! `proto-batch-simd/README.md`): matching de banda escalar por lane,
//! hidden singles solo en cajas con un escaneo por paso, cascada naked
//! escalar cuando quedan <= 2 lanes con singles (cola de divergencia),
//! pesos wdeg perezosos (se inicializan en la primera rama del lane) y
//! refill inmediato de lanes terminados. Sin los flags de experimento
//! del prototipo (banda vectorial, hidden-dirty, half-skip, etc.:
//! todos perdieron en medición).
//!
//! Rendimiento orientativo (CPU entrelazado vs campeón, VM compartida;
//! fase 22b: 0,69x/0,64x/1,20x; módulo integrado re-medido: ~0,71x en
//! Top1465, ~0,66x en Forum Hardest y ~1,09x en Kaggle fácil con
//! `-r 20`). Gana en lotes de puzzles fáciles/medios; en duros el
//! techo es el trabajo escalar por lane (banda, asignaciones,
//! selección). La conversión de filas planas a listas de givens se hace
//! dentro de la llamada (una vez por puzzle, amortizada con `repeat`).

/// Resultado de un lote: contadores de todas las pasadas y soluciones
/// de la primera pasada (ver cabecera del módulo).
#[derive(Debug, Default)]
pub struct BatchResult {
    /// Puzzles resueltos contando todas las repeticiones.
    pub solved: usize,
    /// Dígitos de rama intentados, como los cuenta el campeón.
    pub guesses: u64,
    /// Soluciones (81 dígitos) de la primera pasada, en orden de
    /// entrada, solo de los resueltos; vacío si `print == false`.
    pub solutions: Vec<String>,
}

/// ¿Puede ejecutarse el solver batch en esta CPU?
/// Exige AVX-512F/DQ/BW + VPOPCNTDQ + BMI2 (PEXT para la banda).
pub fn available() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        is_x86_feature_detected!("avx512f")
            && is_x86_feature_detected!("avx512dq")
            && is_x86_feature_detected!("avx512bw")
            && is_x86_feature_detected!("avx512vpopcntdq")
            && is_x86_feature_detected!("bmi2")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

/// Resuelve el lote en un hilo (8 lanes AVX-512 con refill).
/// `None` si la CPU no soporta las features: usar el solver escalar.
pub fn solve_batch(puzzles: &[[u8; 81]], repeat: usize, print: bool) -> Option<BatchResult> {
    if puzzles.is_empty() || repeat == 0 {
        return Some(BatchResult::default());
    }
    if !available() {
        return None;
    }
    #[cfg(target_arch = "x86_64")]
    {
        Some(imp::solve_single(puzzles, repeat, print))
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        None
    }
}

/// Como [`solve_batch`] pero con `threads` hilos, cada uno con su
/// propio grupo de 8 lanes y una cola atómica compartida de bloques
/// guiados. Con `threads <= 1` o menos de 64 tareas en total equivale
/// a [`solve_batch`] (crear hilos cuesta más de lo que ahorra, como en
/// el `-j` del campeón). Las soluciones siguen en orden de entrada y
/// los `guesses` por puzzle no dependen del reparto entre hilos.
pub fn solve_batch_parallel(
    puzzles: &[[u8; 81]],
    repeat: usize,
    print: bool,
    threads: usize,
) -> Option<BatchResult> {
    if puzzles.is_empty() || repeat == 0 {
        return Some(BatchResult::default());
    }
    if !available() {
        return None;
    }
    #[cfg(target_arch = "x86_64")]
    {
        Some(imp::solve_parallel(puzzles, repeat, print, threads))
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        None
    }
}

#[cfg(target_arch = "x86_64")]
mod imp {
    //! Implementación (código propio, adaptado de `proto-batch-simd`).
    //!
    //! Estado transpuesto por dígito, un `u64` por lane (puzzle):
    //! `blo[d][lane]`/`bhi[d][lane]` = celdas 0..63 / 64..80 donde el
    //! dígito `d` es candidato o ya está asignado (el bit asignado se
    //! queda en `B[d]` y los peers se limpian de `B[d]`);
    //! `ulo[lane]`/`uhi[lane]` = celdas sin resolver. Los bits obsoletos
    //! de otros dígitos sobre una celda resuelta por naked single son
    //! inofensivos porque todo test enmascara con `U` (once/twice,
    //! hidden `B[d]&U`, e2/e3) y la presencia de tríadas para banda es
    //! un superconjunto, así que las eliminaciones siguen siendo sanas.
    //!
    //! Propagación en orden del campeón (naked -> hidden cajas -> banda)
    //! hasta punto fijo, con un solo escaneo hidden por paso. Búsqueda
    //! lockstep con refill: cada paso propaga todos los lanes vivos y
    //! cada lane hace una acción (registrar solución, retroceder un
    //! marco o ramificar); al terminar, un lane se rellena al instante
    //! con la siguiente tarea de la cola.
    //!
    //! Seguridad: los intrínsecos AVX-512/PEXT solo se alcanzan desde
    //! `Solver::run`, marcado `#[target_feature(...)]`, y las funciones
    //! públicas solo lo llaman tras comprobar `available()`. Las
    //! ayudantes con intrínsecos son privadas y `#[inline(always)]`
    //! para que se compilen dentro de ese contexto de features.

    use super::BatchResult;
    use std::arch::x86_64::*;
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

    const LANES: usize = 8;
    const ALL_LO: u64 = u64::MAX; // cells 0..63
    const ALL_HI: u64 = (1u64 << 17) - 1; // cells 64..80
    /// Finish the naked cascade scalarly when at most this many lanes
    /// still have singles (or are live at all). Fase 22b default.
    const SCALAR_NAKED: usize = 2;

    const fn build_peer() -> ([u64; 81], [u64; 81]) {
        let mut lo = [0u64; 81];
        let mut hi = [0u64; 81];
        let mut c = 0;
        while c < 81 {
            let (r, col) = (c / 9, c % 9);
            let mut p = 0;
            while p < 81 {
                let (pr, pc) = (p / 9, p % 9);
                if p != c && (pr == r || pc == col || (pr / 3 == r / 3 && pc / 3 == col / 3)) {
                    if p < 64 {
                        lo[c] |= 1u64 << p;
                    } else {
                        hi[c] |= 1u64 << (p - 64);
                    }
                }
                p += 1;
            }
            c += 1;
        }
        (lo, hi)
    }
    const PEER_LO: [u64; 81] = build_peer().0;
    const PEER_HI: [u64; 81] = build_peer().1;

    // Box masks (hidden singles scan boxes only).
    const fn build_box_masks() -> ([u64; 9], [u64; 9]) {
        let (mut lo, mut hi) = ([0u64; 9], [0u64; 9]);
        let mut c = 0;
        while c < 81 {
            let bx = (c / 27) * 3 + (c % 9) / 3;
            if c < 64 { lo[bx] |= 1u64 << c; } else { hi[bx] |= 1u64 << (c - 64); }
            c += 1;
        }
        (lo, hi)
    }
    const BOX_LO: [u64; 9] = build_box_masks().0;
    const BOX_HI: [u64; 9] = build_box_masks().1;

    // Band matching tables. For a 3x3 triad-presence matrix (bit i*3+j),
    // MATCH_ALLOWED[mat] = bitmask of triads that belong to at least one
    // perfect matching (permutation) contained in mat; 0 = no matching.
    const fn build_match_allowed() -> [u16; 512] {
        let perms: [[usize; 3]; 6] = [
            [0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0],
        ];
        let mut tab = [0u16; 512];
        let mut mat = 0usize;
        while mat < 512 {
            let mut allowed = 0u16;
            let mut pi = 0;
            while pi < 6 {
                let p = perms[pi];
                if mat >> (0 * 3 + p[0]) & 1 != 0
                    && mat >> (1 * 3 + p[1]) & 1 != 0
                    && mat >> (2 * 3 + p[2]) & 1 != 0
                {
                    allowed |= (1u16 << (0 * 3 + p[0]))
                        | (1u16 << (1 * 3 + p[1]))
                        | (1u16 << (2 * 3 + p[2]));
                }
                pi += 1;
            }
            tab[mat] = allowed;
            mat += 1;
        }
        tab
    }
    const MATCH_ALLOWED: [u16; 512] = build_match_allowed();

    // PEXT masks gathering triad-presence bits into a 9-bit matrix.
    // Horizontal band br: triad (i,j) starts at cell 27*br + 9*i + 3*j.
    // Vertical stack sc: triad (i,j) (box-row i, col offset j) starts at
    // cell 27*i + 3*sc + j in the y = bd|bd>>9|bd>>18 presence board.
    const fn build_band_masks() -> ([u64; 3], [u64; 3], [u64; 3], [u64; 3]) {
        let (mut hlo, mut hhi, mut vlo, mut vhi) = ([0u64; 3], [0u64; 3], [0u64; 3], [0u64; 3]);
        let mut b = 0;
        while b < 3 {
            let mut i = 0;
            while i < 3 {
                let mut j = 0;
                while j < 3 {
                    let sh = 27 * b + 9 * i + 3 * j;
                    if sh < 64 { hlo[b] |= 1u64 << sh; } else { hhi[b] |= 1u64 << (sh - 64); }
                    let sv = 27 * i + 3 * b + j;
                    if sv < 64 { vlo[b] |= 1u64 << sv; } else { vhi[b] |= 1u64 << (sv - 64); }
                    j += 1;
                }
                i += 1;
            }
            b += 1;
        }
        (hlo, hhi, vlo, vhi)
    }
    const BAND_H_LO: [u64; 3] = build_band_masks().0;
    const BAND_H_HI: [u64; 3] = build_band_masks().1;
    const BAND_V_LO: [u64; 3] = build_band_masks().2;

    // Elimination masks per triad: index (band*3+i)*3+j.
    const fn build_triad_elim() -> ([u64; 27], [u64; 27], [u64; 27], [u64; 27]) {
        let (mut hlo, mut hhi, mut vlo, mut vhi) =
            ([0u64; 27], [0u64; 27], [0u64; 27], [0u64; 27]);
        let mut b = 0;
        while b < 3 {
            let mut i = 0;
            while i < 3 {
                let mut j = 0;
                while j < 3 {
                    let idx = (b * 3 + i) * 3 + j;
                    let mut k = 0;
                    while k < 3 {
                        let ch = (3 * b + i) * 9 + 3 * j + k; // horizontal triad cell
                        if ch < 64 { hlo[idx] |= 1u64 << ch; } else { hhi[idx] |= 1u64 << (ch - 64); }
                        let cv = (3 * i + k) * 9 + 3 * b + j; // vertical triad cell
                        if cv < 64 { vlo[idx] |= 1u64 << cv; } else { vhi[idx] |= 1u64 << (cv - 64); }
                        k += 1;
                    }
                    j += 1;
                }
                i += 1;
            }
            b += 1;
        }
        (hlo, hhi, vlo, vhi)
    }
    const TRIAD_H_LO: [u64; 27] = build_triad_elim().0;
    const TRIAD_H_HI: [u64; 27] = build_triad_elim().1;
    const TRIAD_V_LO: [u64; 27] = build_triad_elim().2;
    const TRIAD_V_HI: [u64; 27] = build_triad_elim().3;

    #[derive(Clone, Copy)]
    struct Frame {
        blo: [u64; 9],
        bhi: [u64; 9],
        ulo: u64,
        uhi: u64,
        cell: u8,
        rem: u16, // digit mask still to try at `cell`
        band_dirty: u16,
        band_active: bool,
    }
    impl Frame {
        const EMPTY: Frame = Frame { blo: [0; 9], bhi: [0; 9], ulo: 0, uhi: 0, cell: 0, rem: 0, band_dirty: 0, band_active: false };
    }

    struct Batch {
        blo: [[u64; LANES]; 9],
        bhi: [[u64; LANES]; 9],
        ulo: [u64; LANES],
        uhi: [u64; LANES],
        active: [bool; LANES],
        failed: [bool; LANES],
        task: [usize; LANES],
        depth: [usize; LANES],
        stacks: Box<[[Frame; 96]; LANES]>,
        band_active: [bool; LANES],
        band_dirty: [u16; LANES],
        last_blo: [[u64; LANES]; 9],
        box_lo_vec: [__m512i; 9],
        box_hi_vec: [__m512i; 9],
        last_bhi: [[u64; LANES]; 9],
        w: [[f32; 81]; LANES],
        bump: [f32; LANES],
        w_init: [bool; LANES],
    }

    impl Batch {
        // Only called from Solver::run (target_feature context).
        #[inline(always)]
        fn new() -> Batch {
            let mut b = Batch {
                blo: [[0; LANES]; 9],
                bhi: [[0; LANES]; 9],
                ulo: [0; LANES],
                uhi: [0; LANES],
                active: [false; LANES],
                failed: [false; LANES],
                task: [0; LANES],
                depth: [0; LANES],
                stacks: Box::new([[Frame::EMPTY; 96]; LANES]),
                band_active: [false; LANES],
                band_dirty: [0; LANES],
                last_blo: [[u64::MAX; LANES]; 9],
                box_lo_vec: [unsafe { _mm512_setzero_si512() }; 9],
                box_hi_vec: [unsafe { _mm512_setzero_si512() }; 9],
                last_bhi: [[u64::MAX; LANES]; 9],
                w: [[0.0; 81]; LANES],
                bump: [1.0; LANES],
                w_init: [false; LANES],
            };
            for bx in 0..9 {
                b.box_lo_vec[bx] = unsafe { _mm512_set1_epi64(BOX_LO[bx] as i64) };
                b.box_hi_vec[bx] = unsafe { _mm512_set1_epi64(BOX_HI[bx] as i64) };
            }
            b
        }
    }

    #[inline(always)]
    fn load(a: &[u64; LANES]) -> __m512i {
        unsafe { _mm512_loadu_si512(a.as_ptr() as *const _) }
    }
    #[inline(always)]
    fn store(a: &mut [u64; LANES], v: __m512i) {
        unsafe { _mm512_storeu_si512(a.as_mut_ptr() as *mut _, v) }
    }

    /// Assign digit d at cell c in one lane (hidden/branch assignment: the
    /// cell bit is also removed from every digit board, so a finished board
    /// reads back unambiguously). Returns false on contradiction.
    #[inline(always)]
    fn assign_lane(b: &mut Batch, lane: usize, c: usize, d: usize) -> bool {
        if c < 64 {
            let bit = 1u64 << c;
            if b.ulo[lane] & bit == 0 {
                return b.blo[d][lane] & bit != 0;
            }
            if b.blo[d][lane] & bit == 0 {
                return false;
            }
            b.ulo[lane] &= !bit;
            if b.band_active[lane]
                && (b.blo[d][lane] & unsafe { *PEER_LO.get_unchecked(c) } != 0 || b.bhi[d][lane] & unsafe { *PEER_HI.get_unchecked(c) } != 0)
            {
                b.band_dirty[lane] |= 1u16 << d;
            }
            for dd in 0..9 {
                if b.band_active[lane] && b.blo[dd][lane] & bit != 0 {
                    b.band_dirty[lane] |= 1u16 << dd;
                }
                b.blo[dd][lane] &= !bit;
            }
            b.blo[d][lane] |= bit;
            b.blo[d][lane] &= !unsafe { *PEER_LO.get_unchecked(c) };
            b.bhi[d][lane] &= !unsafe { *PEER_HI.get_unchecked(c) };
        } else {
            let bit = 1u64 << (c - 64);
            if b.uhi[lane] & bit == 0 {
                return b.bhi[d][lane] & bit != 0;
            }
            if b.bhi[d][lane] & bit == 0 {
                return false;
            }
            b.uhi[lane] &= !bit;
            if b.band_active[lane]
                && (b.blo[d][lane] & unsafe { *PEER_LO.get_unchecked(c) } != 0 || b.bhi[d][lane] & unsafe { *PEER_HI.get_unchecked(c) } != 0)
            {
                b.band_dirty[lane] |= 1u16 << d;
            }
            for dd in 0..9 {
                if b.band_active[lane] && b.bhi[dd][lane] & bit != 0 {
                    b.band_dirty[lane] |= 1u16 << dd;
                }
                b.bhi[dd][lane] &= !bit;
            }
            b.bhi[d][lane] |= bit;
            b.blo[d][lane] &= !unsafe { *PEER_LO.get_unchecked(c) };
            b.bhi[d][lane] &= !unsafe { *PEER_HI.get_unchecked(c) };
        }
        true
    }

    /// Assign one lane's batch of naked singles (s_lo/s_hi cell masks).
    /// Peer clearing is deferred: accumulate the peer union per digit in
    /// registers and apply it once. A single that is a peer of an earlier
    /// single of the same digit in this batch is a contradiction -> lane
    /// fails. U bits for the whole batch are cleared once at the end.
    #[inline(always)]
    fn assign_singles_lane(b: &mut Batch, lane: usize, s_lo: u64, s_hi: u64) {
        for d in 0..9 {
            let mut s_lo_d = if s_lo != 0 { s_lo & b.blo[d][lane] } else { 0 };
            let mut s_hi_d = if s_hi != 0 { s_hi & b.bhi[d][lane] } else { 0 };
            if s_lo_d == 0 && s_hi_d == 0 {
                continue;
            }
            let (mut pu_lo, mut pu_hi) = (0u64, 0u64);
            while s_lo_d != 0 {
                let c = s_lo_d.trailing_zeros() as usize;
                s_lo_d &= s_lo_d - 1;
                if pu_lo >> c & 1 != 0 {
                    b.failed[lane] = true;
                    break;
                }
                pu_lo |= unsafe { *PEER_LO.get_unchecked(c) };
                pu_hi |= unsafe { *PEER_HI.get_unchecked(c) };
            }
            if !b.failed[lane] {
                while s_hi_d != 0 {
                    let c = 64 + s_hi_d.trailing_zeros() as usize;
                    s_hi_d &= s_hi_d - 1;
                    if pu_hi >> (c - 64) & 1 != 0 {
                        b.failed[lane] = true;
                        break;
                    }
                    pu_lo |= unsafe { *PEER_LO.get_unchecked(c) };
                    pu_hi |= unsafe { *PEER_HI.get_unchecked(c) };
                }
            }
            if b.band_active[lane]
                && (b.blo[d][lane] & pu_lo != 0 || b.bhi[d][lane] & pu_hi != 0)
            {
                b.band_dirty[lane] |= 1u16 << d;
            }
            b.blo[d][lane] &= !pu_lo;
            b.bhi[d][lane] &= !pu_hi;
            if b.failed[lane] {
                break;
            }
        }
        b.ulo[lane] &= !s_lo;
        b.uhi[lane] &= !s_hi;
    }

    /// Finish one lane's naked-single cascade scalarly, on local copies of
    /// its boards (rounds read stack arrays instead of strided blo[d][lane]
    /// columns; boards are written back once at the end). Used when few
    /// lanes still have singles, so the remaining rounds do not pay full
    /// vector width for one lane (divergence tail, fase 22b). Same
    /// semantics as the vector rounds + assign_singles_lane.
    #[inline(never)]
    fn scalar_cascade_lane(b: &mut Batch, lane: usize) {
        let mut blo = [0u64; 9];
        let mut bhi = [0u64; 9];
        for d in 0..9 {
            blo[d] = b.blo[d][lane];
            bhi[d] = b.bhi[d][lane];
        }
        let (mut ulo, mut uhi) = (b.ulo[lane], b.uhi[lane]);
        let band_active = b.band_active[lane];
        let mut band_dirty_new: u16 = 0;
        let mut failed = false;
        'rounds: loop {
            let (mut o_lo, mut t_lo, mut o_hi, mut t_hi) = (0u64, 0u64, 0u64, 0u64);
            for d in 0..9 {
                let m = blo[d];
                t_lo |= o_lo & m;
                o_lo |= m;
                let m = bhi[d];
                t_hi |= o_hi & m;
                o_hi |= m;
            }
            if (ulo & !o_lo) | (uhi & !o_hi) != 0 {
                failed = true;
                break;
            }
            let s_lo = ulo & o_lo & !t_lo;
            let s_hi = uhi & o_hi & !t_hi;
            if s_lo == 0 && s_hi == 0 {
                break;
            }
            for d in 0..9 {
                let mut s_lo_d = s_lo & blo[d];
                let mut s_hi_d = s_hi & bhi[d];
                if s_lo_d == 0 && s_hi_d == 0 {
                    continue;
                }
                let (mut pu_lo, mut pu_hi) = (0u64, 0u64);
                while s_lo_d != 0 {
                    let c = s_lo_d.trailing_zeros() as usize;
                    s_lo_d &= s_lo_d - 1;
                    if pu_lo >> c & 1 != 0 {
                        failed = true;
                        break;
                    }
                    pu_lo |= unsafe { *PEER_LO.get_unchecked(c) };
                    pu_hi |= unsafe { *PEER_HI.get_unchecked(c) };
                }
                if !failed {
                    while s_hi_d != 0 {
                        let c = 64 + s_hi_d.trailing_zeros() as usize;
                        s_hi_d &= s_hi_d - 1;
                        if pu_hi >> (c - 64) & 1 != 0 {
                            failed = true;
                            break;
                        }
                        pu_lo |= unsafe { *PEER_LO.get_unchecked(c) };
                        pu_hi |= unsafe { *PEER_HI.get_unchecked(c) };
                    }
                }
                if band_active && (blo[d] & pu_lo != 0 || bhi[d] & pu_hi != 0) {
                    band_dirty_new |= 1u16 << d;
                }
                blo[d] &= !pu_lo;
                bhi[d] &= !pu_hi;
                if failed {
                    break;
                }
            }
            ulo &= !s_lo;
            uhi &= !s_hi;
            if failed {
                break 'rounds;
            }
        }
        for d in 0..9 {
            b.blo[d][lane] = blo[d];
            b.bhi[d][lane] = bhi[d];
        }
        b.ulo[lane] = ulo;
        b.uhi[lane] = uhi;
        b.band_dirty[lane] |= band_dirty_new;
        if failed {
            b.failed[lane] = true;
        }
    }

    /// Vector naked-single rounds until no live lane has a single.
    /// Updates b.failed for lanes with a dead cell (U & !once). When
    /// only a few lanes still have singles (divergence tail), those
    /// lanes finish their cascades scalarly instead of paying
    /// synchronous vector rounds for the slowest lane.
    #[inline(always)]
    fn naked_fixpoint(b: &mut Batch) {
        loop {
            let mut live: u32 = 0;
            for lane in 0..LANES {
                if b.active[lane] && !b.failed[lane] {
                    live |= 1u32 << lane;
                }
            }
            if live == 0 {
                return;
            }
            // If few lanes are live at all, scalar cascades beat vector
            // rounds (tail of the queue, or most lanes waiting to branch).
            if (live.count_ones() as usize) <= SCALAR_NAKED {
                for lane in 0..LANES {
                    if live & (1u32 << lane) != 0 {
                        scalar_cascade_lane(b, lane);
                    }
                }
                return;
            }
            let (mut s_lo, mut s_hi) = ([0u64; LANES], [0u64; LANES]);
            let mut any: u32 = 0;
            let (o_lo, t_lo, o_hi, t_hi);
            unsafe {
                let (mut o, mut t) = (_mm512_setzero_si512(), _mm512_setzero_si512());
                for d in 0..9 {
                    let m = load(&b.blo[d]);
                    t = _mm512_ternarylogic_epi64(o, m, t, 0xEA); // t |= o & m
                    o = _mm512_or_si512(o, m);
                }
                o_lo = o;
                t_lo = t;
                let (mut o, mut t) = (_mm512_setzero_si512(), _mm512_setzero_si512());
                for d in 0..9 {
                    let m = load(&b.bhi[d]);
                    t = _mm512_ternarylogic_epi64(o, m, t, 0xEA);
                    o = _mm512_or_si512(o, m);
                }
                o_hi = o;
                t_hi = t;
            }
            let ulo_v = load(&b.ulo);
            let uhi_v = load(&b.uhi);
            let (singles_lo, singles_hi, dead_mask);
            unsafe {
                let dead_lo = _mm512_andnot_si512(o_lo, ulo_v);
                let dead_hi = _mm512_andnot_si512(o_hi, uhi_v);
                let zero = _mm512_setzero_si512();
                dead_mask = _mm512_cmpneq_epi64_mask(dead_lo, zero)
                    | _mm512_cmpneq_epi64_mask(dead_hi, zero);
                singles_lo = _mm512_ternarylogic_epi64(ulo_v, o_lo, t_lo, 0x40); // u&o&!t
                singles_hi = _mm512_ternarylogic_epi64(uhi_v, o_hi, t_hi, 0x40);
            }
            let live8 = live as u8;
            let newly_dead = dead_mask & live8;
            if newly_dead != 0 {
                for i in 0..8 {
                    if newly_dead & (1 << i) != 0 {
                        b.failed[i] = true;
                    }
                }
            }
            let live8 = live8 & !newly_dead;
            if live8 != 0 {
                unsafe {
                    // Singles of dead/inactive lanes are stored too but
                    // never assigned: `any` only marks live lanes.
                    let zero = _mm512_setzero_si512();
                    let m = (_mm512_cmpneq_epi64_mask(singles_lo, zero)
                        | _mm512_cmpneq_epi64_mask(singles_hi, zero))
                        & live8;
                    if m != 0 {
                        any = m as u32;
                        store(&mut s_lo, singles_lo);
                        store(&mut s_hi, singles_hi);
                    }
                }
            }
            if any == 0 {
                return;
            }
            if (any.count_ones() as usize) <= SCALAR_NAKED {
                for lane in 0..LANES {
                    if any & (1u32 << lane) != 0 && !b.failed[lane] {
                        scalar_cascade_lane(b, lane);
                    }
                }
                return;
            }
            for lane in 0..LANES {
                if any & (1u32 << lane) == 0 || b.failed[lane] {
                    continue;
                }
                assign_singles_lane(b, lane, s_lo[lane], s_hi[lane]);
            }
        }
    }

    /// One vector hidden-single scan over (digit, box): candidate count
    /// per lane is VPOPCNTDQ over B[d]&U&BOX, compared == 1. Assigns
    /// every hidden single found (scalar per lane, with validation;
    /// conflicts inside the batch kill the lane). Returns true if at
    /// least one assignment was made. A digit with no candidate in a
    /// box is left for band matching to catch as a contradiction.
    #[inline(always)]
    fn hidden_scan(b: &mut Batch) -> bool {
        let mut live: u8 = 0;
        for lane in 0..LANES {
            if b.active[lane] && !b.failed[lane] && (b.ulo[lane] != 0 || b.uhi[lane] != 0) {
                live |= 1u8 << lane;
            }
        }
        if live == 0 {
            return false;
        }
        // (lane, digit, cell); at most 9*9*8 = 648 can be found.
        let mut found = [std::mem::MaybeUninit::<(u8, u8, u8)>::uninit(); 1024];
        let mut nf = 0usize;
        unsafe {
            let zero = _mm512_setzero_si512();
            let one = _mm512_set1_epi64(1);
            let ulo_v = load(&b.ulo);
            let uhi_v = load(&b.uhi);
            for d in 0..9 {
                let bdu_lo = _mm512_and_si512(load(&b.blo[d]), ulo_v);
                let bdu_hi = _mm512_and_si512(load(&b.bhi[d]), uhi_v);
                for bx in 0..9 {
                    let m_lo = _mm512_and_si512(bdu_lo, b.box_lo_vec[bx]);
                    // Boxes 0..5 lie entirely in cells 0..53 (lo board).
                    let lo_only = bx < 6;
                    let m_hi = if lo_only {
                        zero
                    } else {
                        _mm512_and_si512(bdu_hi, b.box_hi_vec[bx])
                    };
                    let cnt = if lo_only {
                        _mm512_popcnt_epi64(m_lo)
                    } else {
                        _mm512_add_epi64(
                            _mm512_popcnt_epi64(m_lo),
                            _mm512_popcnt_epi64(m_hi),
                        )
                    };
                    let single_mask = _mm512_cmpeq_epi64_mask(cnt, one) & live;
                    if single_mask != 0 && nf < found.len() {
                        let (mut a_lo, mut a_hi) = ([0u64; 8], [0u64; 8]);
                        _mm512_storeu_si512(a_lo.as_mut_ptr() as *mut _, m_lo);
                        _mm512_storeu_si512(a_hi.as_mut_ptr() as *mut _, m_hi);
                        let mut mm = single_mask;
                        while mm != 0 && nf < found.len() {
                            let i = mm.trailing_zeros() as usize;
                            mm &= mm - 1;
                            let c = if a_lo[i] != 0 {
                                a_lo[i].trailing_zeros() as usize
                            } else {
                                64 + a_hi[i].trailing_zeros() as usize
                            };
                            found[nf].write((i as u8, d as u8, c as u8));
                            nf += 1;
                        }
                    }
                }
            }
        }
        let mut assigned = false;
        for j in 0..nf {
            let (lane, d, c) = unsafe { found[j].assume_init() };
            let (lane, d, c) = (lane as usize, d as usize, c as usize);
            if !b.active[lane] || b.failed[lane] {
                continue;
            }
            let was_unresolved = if c < 64 {
                b.ulo[lane] >> c & 1 != 0
            } else {
                b.uhi[lane] >> (c - 64) & 1 != 0
            };
            if assign_lane(b, lane, c, d) {
                if was_unresolved {
                    assigned = true;
                }
            } else {
                b.failed[lane] = true;
            }
        }
        assigned
    }

    /// Scalar band matching for one lane over its dirty digits.
    /// Returns true if any candidate was eliminated. Marks lane failed
    /// if some (band, digit) presence matrix has no perfect matching.
    #[inline(always)]
    fn band_lane(b: &mut Batch, lane: usize) -> bool {
        let mut dirty = b.band_dirty[lane] & 0x1ff;
        b.band_dirty[lane] = 0;
        let mut changed = false;
        while dirty != 0 {
            let d = dirty.trailing_zeros() as usize;
            dirty &= dirty - 1;
            let (bd_lo, bd_hi) = (b.blo[d][lane], b.bhi[d][lane]);
            // If bd equals a board that a previous application (any
            // lane/puzzle) found already band-closed (no eliminations, no
            // contradiction), reapplying changes nothing. Boards that did
            // eliminate are not cached: H eliminations can make new V
            // triads unsupported and vice versa, so they must re-run.
            if bd_lo == b.last_blo[d][lane] && bd_hi == b.last_bhi[d][lane] {
                continue;
            }
            let (mut new_lo, mut new_hi) = (bd_lo, bd_hi);
            // Horizontal triad presence at triad-start bits.
            let x_lo = bd_lo | (bd_lo >> 1) | (bd_lo >> 2)
                | ((bd_hi & 1) << 63) | ((bd_hi & 3) << 62);
            let x_hi = bd_hi | (bd_hi >> 1) | (bd_hi >> 2);
            // Vertical triad presence at triad-start bits.
            let y_lo = bd_lo | (bd_lo >> 9) | (bd_lo >> 18)
                | (bd_hi << 55) | (bd_hi << 46);
            // y_hi is never needed: vertical triad starts are all < 64.
            for band in 0..3 {
                // Only horizontal band 2 has triad starts >= 64.
                let mat_h = unsafe {
                    if band < 2 {
                        _pext_u64(x_lo, *BAND_H_LO.get_unchecked(band))
                    } else {
                        _pext_u64(x_lo, *BAND_H_LO.get_unchecked(band))
                            | (_pext_u64(x_hi, *BAND_H_HI.get_unchecked(band))
                                << (*BAND_H_LO.get_unchecked(band)).count_ones())
                    }
                } as usize;
                let allowed = unsafe { *MATCH_ALLOWED.get_unchecked(mat_h) };
                if allowed == 0 {
                    b.failed[lane] = true;
                    return changed;
                }
                let mut unsup = (mat_h as u16) & !allowed;
                while unsup != 0 {
                    let t = unsup.trailing_zeros() as usize;
                    unsup &= unsup - 1;
                    let idx = band * 9 + t;
                    new_lo &= !unsafe { *TRIAD_H_LO.get_unchecked(idx) };
                    new_hi &= !unsafe { *TRIAD_H_HI.get_unchecked(idx) };
                }
                let mat_v = unsafe { _pext_u64(y_lo, *BAND_V_LO.get_unchecked(band)) } as usize;
                let allowed = unsafe { *MATCH_ALLOWED.get_unchecked(mat_v) };
                if allowed == 0 {
                    b.failed[lane] = true;
                    return changed;
                }
                let mut unsup = (mat_v as u16) & !allowed;
                while unsup != 0 {
                    let t = unsup.trailing_zeros() as usize;
                    unsup &= unsup - 1;
                    let idx = band * 9 + t;
                    new_lo &= !unsafe { *TRIAD_V_LO.get_unchecked(idx) };
                    new_hi &= !unsafe { *TRIAD_V_HI.get_unchecked(idx) };
                }
            }
            if new_lo == bd_lo && new_hi == bd_hi {
                b.last_blo[d][lane] = bd_lo;
                b.last_bhi[d][lane] = bd_hi;
            } else {
                b.last_blo[d][lane] = u64::MAX;
                b.last_bhi[d][lane] = u64::MAX;
            }
            if new_lo != bd_lo || new_hi != bd_hi {
                b.blo[d][lane] = new_lo;
                b.bhi[d][lane] = new_hi;
                b.band_dirty[lane] |= 1u16 << d;
                changed = true;
            }
        }
        changed
    }

    // ---- Vector band matching (fase 22b, experiment --band-vec K) ----
    // Boolean board-parallel matching: for triad-presence board xm (bits

    /// Propagate all live lanes to a fixpoint: naked singles, then one
    /// hidden-box scan per step, then scalar band matching per lane,
    /// restarting from naked whenever a phase changes something. The
    /// hidden scan is a fixed vector cost per group, so repeating it
    /// to fixpoint does not pay in batch mode even though it cuts
    /// guesses (hidden-once, fase 22b).
    #[inline(always)]
    fn propagate(b: &mut Batch) {
        let mut hidden_done = false;
        loop {
            naked_fixpoint(b);
            let stuck = (0..LANES).any(|lane| {
                b.active[lane] && !b.failed[lane] && (b.ulo[lane] != 0 || b.uhi[lane] != 0)
            });
            if !stuck {
                return;
            }
            if !hidden_done {
                hidden_done = true;
                if hidden_scan(b) {
                    continue;
                }
            }
            let mut changed = false;
            for lane in 0..LANES {
                if b.active[lane] && !b.failed[lane]
                    && (b.ulo[lane] != 0 || b.uhi[lane] != 0)
                {
                    if !b.band_active[lane] {
                        // First band use for this lane state: every digit
                        // is dirty (marking was lazy until now; in easy
                        // puzzles band matching rarely runs at all).
                        b.band_active[lane] = true;
                        b.band_dirty[lane] = 0x1ff;
                    }
                    changed |= band_lane(b, lane);
                }
            }
            if !changed {
                return;
            }
        }
    }

    /// e2/e3 masks per lane (cells with exactly 2 / 3 candidates),
    /// computed vectorially. Returns (e2lo, e2hi, e3lo, e3hi).
    #[inline(always)]
    fn e23_masks(b: &Batch) -> ([u64; LANES], [u64; LANES], [u64; LANES], [u64; LANES]) {
        let (mut e2lo, mut e2hi, mut e3lo, mut e3hi) =
            ([0; LANES], [0; LANES], [0; LANES], [0; LANES]);
        unsafe {
            for half in 0..2 {
                let (mut o, mut t, mut th, mut f) = (
                    _mm512_setzero_si512(),
                    _mm512_setzero_si512(),
                    _mm512_setzero_si512(),
                    _mm512_setzero_si512(),
                );
                for d in 0..9 {
                    let m = if half == 0 { load(&b.blo[d]) } else { load(&b.bhi[d]) };
                    f = _mm512_ternarylogic_epi64(th, m, f, 0xEA);
                    th = _mm512_ternarylogic_epi64(t, m, th, 0xEA);
                    t = _mm512_ternarylogic_epi64(o, m, t, 0xEA);
                    o = _mm512_or_si512(o, m);
                }
                let u = if half == 0 { load(&b.ulo) } else { load(&b.uhi) };
                let e2 = _mm512_ternarylogic_epi64(u, t, th, 0x40);
                let e3 = _mm512_ternarylogic_epi64(u, th, f, 0x40);
                if half == 0 {
                    store(&mut e2lo, e2);
                    store(&mut e3lo, e3);
                } else {
                    store(&mut e2hi, e2);
                    store(&mut e3hi, e3);
                }
            }
        }
        (e2lo, e2hi, e3lo, e3hi)
    }

    /// A puzzle as its list of givens (cell, digit 0..8), converted once
    /// from the flat row so lane refill only iterates givens.
    #[derive(Clone, Copy)]
    struct Puzzle {
        givens: [(u8, u8); 81],
        n: u8,
    }

    fn convert(puzzles: &[[u8; 81]]) -> Vec<Puzzle> {
        puzzles
            .iter()
            .map(|row| {
                let mut p = Puzzle { givens: [(0, 0); 81], n: 0 };
                for (c, &ch) in row.iter().enumerate() {
                    if (b'1'..=b'9').contains(&ch) {
                        p.givens[p.n as usize] = (c as u8, ch - b'1');
                        p.n += 1;
                    }
                }
                p
            })
            .collect()
    }

    /// Build initial digit boards from givens; None if givens conflict.
    fn initial_boards(p: &Puzzle) -> Option<([u64; 9], [u64; 9], u64, u64)> {
        let mut given_lo = [0u64; 9];
        let mut given_hi = [0u64; 9];
        let mut peer_lo = [0u64; 9];
        let mut peer_hi = [0u64; 9];
        let (mut solved_lo, mut solved_hi) = (0u64, 0u64);
        for &(c, d) in &p.givens[..p.n as usize] {
            let (c, d) = (c as usize, d as usize);
            if c < 64 {
                let bit = 1u64 << c;
                if solved_lo & bit != 0 || peer_lo[d] & bit != 0 {
                    return None;
                }
                given_lo[d] |= bit;
                solved_lo |= bit;
            } else {
                let bit = 1u64 << (c - 64);
                if solved_hi & bit != 0 || peer_hi[d] & bit != 0 {
                    return None;
                }
                given_hi[d] |= bit;
                solved_hi |= bit;
            }
            peer_lo[d] |= unsafe { *PEER_LO.get_unchecked(c) };
            peer_hi[d] |= unsafe { *PEER_HI.get_unchecked(c) };
        }
        let (mut blo, mut bhi) = ([0u64; 9], [0u64; 9]);
        for d in 0..9 {
            blo[d] = (ALL_LO & !peer_lo[d] & !solved_lo) | given_lo[d];
            bhi[d] = (ALL_HI & !peer_hi[d] & !solved_hi) | given_hi[d];
        }
        Some((blo, bhi, ALL_LO & !solved_lo, ALL_HI & !solved_hi))
    }

    /// Task queue for one worker. A task is an index in
    /// `0..puzzles.len() * repeat`; task `t` solves puzzle `t % n` and
    /// the first pass is `t < n`. The shared variant grabs guided
    /// blocks from an atomic counter (large first, 8 at the tail), so
    /// lanes refill seamlessly across block boundaries and the tail
    /// imbalance is at most one small block per worker.
    enum Queue<'a> {
        Local { next: usize, end: usize },
        Shared {
            counter: &'a AtomicUsize,
            total: usize,
            threads: usize,
            next: usize,
            end: usize,
        },
    }

    struct Solver<'a> {
        puzzles: &'a [Puzzle],
        print: bool,
        solved: usize,
        guesses: u64,
        /// (task, solution) for solved first-pass tasks, unsorted.
        solutions: Vec<(usize, [u8; 81])>,
        queue: Queue<'a>,
    }

    impl<'a> Solver<'a> {
        fn next_task(&mut self) -> Option<usize> {
            match &mut self.queue {
                Queue::Local { next, end } => {
                    if *next >= *end {
                        None
                    } else {
                        let t = *next;
                        *next += 1;
                        Some(t)
                    }
                }
                Queue::Shared { counter, total, threads, next, end } => {
                    if *next >= *end {
                        let rem = total.saturating_sub(counter.load(Relaxed));
                        if rem == 0 {
                            return None;
                        }
                        let chunk = (rem / (*threads * 32)).clamp(8, 256);
                        let start = counter.fetch_add(chunk, Relaxed);
                        if start >= *total {
                            return None;
                        }
                        *next = start;
                        *end = (start + chunk).min(*total);
                    }
                    let t = *next;
                    *next += 1;
                    Some(t)
                }
            }
        }

        /// Load the next task into `lane`, skipping (and counting)
        /// invalid or already-complete puzzles. Leaves the lane
        /// inactive if the queue is empty.
        fn fill_lane(&mut self, b: &mut Batch, lane: usize) {
            b.active[lane] = false;
            b.failed[lane] = false;
            b.depth[lane] = 0;
            // Boards/U are not cleared: a valid puzzle overwrites them
            // below, and an inactive lane's stale boards are masked out
            // of every vector operation by the live-lane masks.
            while let Some(task) = self.next_task() {
                let p = &self.puzzles[task % self.puzzles.len()];
                let (blo, bhi, ulo, uhi) = match initial_boards(p) {
                    Some(x) => x,
                    None => continue, // invalid: counts, never solved
                };
                for d in 0..9 {
                    b.blo[d][lane] = blo[d];
                    b.bhi[d][lane] = bhi[d];
                }
                b.ulo[lane] = ulo;
                b.uhi[lane] = uhi;
                b.task[lane] = task;
                b.band_active[lane] = false;
                b.band_dirty[lane] = 0;
                // Lazy wdeg weights: they only matter once the lane
                // branches; most easy puzzles never do. Zeroed on
                // first branch (fase 22b).
                b.w_init[lane] = false;
                b.bump[lane] = 1.0;
                if ulo == 0 && uhi == 0 {
                    // Complete valid grid.
                    self.record_solution(b, lane);
                    continue;
                }
                b.active[lane] = true;
                return;
            }
        }

        fn record_solution(&mut self, b: &Batch, lane: usize) {
            if !self.print {
                // U == 0 with peer elimination maintained implies a
                // valid complete grid; no need to extract it.
                self.solved += 1;
                return;
            }
            let mut sol = [0u8; 81];
            let mut filled = 0usize;
            for d in 0..9 {
                let mut m = b.blo[d][lane];
                while m != 0 {
                    let c = m.trailing_zeros() as usize;
                    m &= m - 1;
                    if sol[c] == 0 {
                        filled += 1;
                    }
                    sol[c] = b'1' + d as u8;
                }
                let mut m = b.bhi[d][lane];
                while m != 0 {
                    let c = 64 + m.trailing_zeros() as usize;
                    m &= m - 1;
                    if c < 81 {
                        if sol[c] == 0 {
                            filled += 1;
                        }
                        sol[c] = b'1' + d as u8;
                    }
                }
            }
            if filled == 81 {
                self.solved += 1;
                if b.task[lane] < self.puzzles.len() {
                    self.solutions.push((b.task[lane], sol));
                }
            }
        }

        /// Backtrack one lane to its next untried branch digit, or
        /// refill it with the next task when the stack is empty.
        fn backtrack(&mut self, b: &mut Batch, lane: usize) {
            loop {
                if b.depth[lane] == 0 {
                    self.fill_lane(b, lane);
                    return;
                }
                b.depth[lane] -= 1;
                let idx = b.depth[lane];
                let (cell, rem, frame_dirty, frame_active) = {
                    let f = &b.stacks[lane][idx];
                    (f.cell, f.rem, f.band_dirty, f.band_active)
                };
                for d in 0..9 {
                    b.blo[d][lane] = b.stacks[lane][idx].blo[d];
                    b.bhi[d][lane] = b.stacks[lane][idx].bhi[d];
                }
                b.band_dirty[lane] = frame_dirty;
                b.band_active[lane] = frame_active;
                b.ulo[lane] = b.stacks[lane][idx].ulo;
                b.uhi[lane] = b.stacks[lane][idx].uhi;
                let d = rem.trailing_zeros() as usize;
                let rem2 = rem & !(1u16 << d);
                if rem2 != 0 {
                    b.stacks[lane][idx].rem = rem2;
                    b.depth[lane] += 1;
                }
                self.guesses += 1;
                b.w[lane][cell as usize] += b.bump[lane];
                b.bump[lane] *= 1.015;
                b.failed[lane] = false;
                if assign_lane(b, lane, cell as usize, d) {
                    return;
                }
                // Digit was a candidate in the frame state, so this
                // should not happen; loop defensively to the next
                // alternative.
            }
        }

        /// Branch one lane: bivalue cells first (then trivalue, then
        /// any unresolved), score degree*7 + bivalue peers + 5*wdeg,
        /// digits ascending. Pushes a frame with the untried digits
        /// and assigns the first (one guess).
        fn branch(
            &mut self,
            b: &mut Batch,
            lane: usize,
            e2lo: &[u64; LANES],
            e2hi: &[u64; LANES],
            e3lo: &[u64; LANES],
            e3hi: &[u64; LANES],
        ) {
            if !b.w_init[lane] {
                b.w[lane] = [0.0; 81];
                b.w_init[lane] = true;
            }
            let (mut cand_lo, mut cand_hi) = (e2lo[lane], e2hi[lane]);
            if cand_lo == 0 && cand_hi == 0 {
                cand_lo = e3lo[lane];
                cand_hi = e3hi[lane];
            }
            if cand_lo == 0 && cand_hi == 0 {
                cand_lo = b.ulo[lane];
                cand_hi = b.uhi[lane];
            }
            let mut cell = usize::MAX;
            let mut best = i32::MIN;
            let mut m = cand_lo;
            while m != 0 {
                let c = m.trailing_zeros() as usize;
                m &= m - 1;
                let degree = (unsafe { *PEER_LO.get_unchecked(c) } & b.ulo[lane]).count_ones()
                    + (unsafe { *PEER_HI.get_unchecked(c) } & b.uhi[lane]).count_ones();
                let score = degree as i32 * 7
                    + ((unsafe { *PEER_LO.get_unchecked(c) } & e2lo[lane]).count_ones()
                        + (unsafe { *PEER_HI.get_unchecked(c) } & e2hi[lane]).count_ones())
                        as i32
                    + (5.0 * b.w[lane][c]) as i32;
                if score > best {
                    best = score;
                    cell = c;
                }
            }
            let mut m = cand_hi;
            while m != 0 {
                let c = 64 + m.trailing_zeros() as usize;
                m &= m - 1;
                let degree = (unsafe { *PEER_LO.get_unchecked(c) } & b.ulo[lane]).count_ones()
                    + (unsafe { *PEER_HI.get_unchecked(c) } & b.uhi[lane]).count_ones();
                let score = degree as i32 * 7
                    + ((unsafe { *PEER_LO.get_unchecked(c) } & e2lo[lane]).count_ones()
                        + (unsafe { *PEER_HI.get_unchecked(c) } & e2hi[lane]).count_ones())
                        as i32
                    + (5.0 * b.w[lane][c]) as i32;
                if score > best {
                    best = score;
                    cell = c;
                }
            }
            // Candidate digits at cell, ascending.
            let mut digs = [0usize; 9];
            let mut nd = 0usize;
            for d in 0..9 {
                let present = if cell < 64 {
                    b.blo[d][lane] >> cell & 1 != 0
                } else {
                    b.bhi[d][lane] >> (cell - 64) & 1 != 0
                };
                if present {
                    digs[nd] = d;
                    nd += 1;
                }
            }
            if nd == 0 {
                b.failed[lane] = true;
                return;
            }
            if nd == 1 {
                // Should have been a naked single; assign, no guess.
                if !assign_lane(b, lane, cell, digs[0]) {
                    b.failed[lane] = true;
                }
                return;
            }
            let mut rem: u16 = 0;
            for &d in &digs[1..nd] {
                rem |= 1u16 << d;
            }
            let mut frame = Frame::EMPTY;
            for d in 0..9 {
                frame.blo[d] = b.blo[d][lane];
                frame.bhi[d] = b.bhi[d][lane];
            }
            frame.band_dirty = b.band_dirty[lane];
            frame.band_active = b.band_active[lane];
            frame.ulo = b.ulo[lane];
            frame.uhi = b.uhi[lane];
            frame.cell = cell as u8;
            frame.rem = rem;
            debug_assert!(b.depth[lane] < 96);
            b.stacks[lane][b.depth[lane]] = frame;
            b.depth[lane] += 1;
            self.guesses += 1;
            if !assign_lane(b, lane, cell, digs[0]) {
                b.failed[lane] = true;
            }
        }

        /// Lockstep search with refill until the queue is drained.
        /// Safety: caller must have checked `super::available()`.
        #[target_feature(
            enable = "avx512f,avx512dq,avx512bw,avx512vpopcntdq,bmi2"
        )]
        unsafe fn run(&mut self) {
            let mut b = Batch::new();
            for lane in 0..LANES {
                self.fill_lane(&mut b, lane);
            }
            loop {
                if !b.active.iter().any(|&a| a) {
                    break;
                }
                propagate(&mut b);
                // Snapshot lane actions before processing (refilled
                // lanes wait for the next step).
                #[derive(Clone, Copy, PartialEq)]
                enum Act {
                    Idle,
                    Solved,
                    Failed,
                    Branch,
                }
                let mut act = [Act::Idle; LANES];
                let mut need_branch = false;
                for lane in 0..LANES {
                    if !b.active[lane] {
                        act[lane] = Act::Idle;
                    } else if b.failed[lane] {
                        act[lane] = Act::Failed;
                    } else if b.ulo[lane] == 0 && b.uhi[lane] == 0 {
                        act[lane] = Act::Solved;
                    } else {
                        act[lane] = Act::Branch;
                        need_branch = true;
                    }
                }
                let (e2lo, e2hi, e3lo, e3hi) = if need_branch {
                    e23_masks(&b)
                } else {
                    ([0; LANES], [0; LANES], [0; LANES], [0; LANES])
                };
                for lane in 0..LANES {
                    match act[lane] {
                        Act::Idle => {}
                        Act::Solved => {
                            self.record_solution(&b, lane);
                            self.fill_lane(&mut b, lane);
                        }
                        Act::Failed => self.backtrack(&mut b, lane),
                        Act::Branch => {
                            self.branch(&mut b, lane, &e2lo, &e2hi, &e3lo, &e3hi)
                        }
                    }
                }
            }
        }
    }

    fn finish(mut solvers: Vec<Solver>) -> BatchResult {
        let mut result = BatchResult::default();
        let mut sols: Vec<(usize, [u8; 81])> = Vec::new();
        for s in solvers.iter_mut() {
            result.solved += s.solved;
            result.guesses += s.guesses;
            sols.append(&mut s.solutions);
        }
        sols.sort_unstable_by_key(|(task, _)| *task);
        result.solutions = sols
            .iter()
            .map(|(_, sol)| String::from_utf8_lossy(sol).into_owned())
            .collect();
        result
    }

    /// Caller (public API) has checked `available()`.
    pub(super) fn solve_single(
        puzzles: &[[u8; 81]],
        repeat: usize,
        print: bool,
    ) -> BatchResult {
        let puzzles = convert(puzzles);
        let total = puzzles.len() * repeat;
        let mut solver = Solver {
            puzzles: &puzzles,
            print,
            solved: 0,
            guesses: 0,
            solutions: Vec::new(),
            queue: Queue::Local { next: 0, end: total },
        };
        // SAFETY: available() checked by the public entry point.
        unsafe { solver.run() };
        finish(vec![solver])
    }

    /// Caller (public API) has checked `available()`.
    pub(super) fn solve_parallel(
        puzzles: &[[u8; 81]],
        repeat: usize,
        print: bool,
        threads: usize,
    ) -> BatchResult {
        let total = puzzles.len() * repeat;
        if threads <= 1 || total < 64 {
            return solve_single(puzzles, repeat, print);
        }
        // Fase 28 (auditoria): clamp como en main (-j) y spec.
        let threads = threads.min(total).min(256);
        let puzzles = convert(puzzles);
        let counter = AtomicUsize::new(0);
        let puzzles_ref = &puzzles;
        let counter_ref = &counter;
        let worker = move || {
            let mut solver = Solver {
                puzzles: puzzles_ref,
                print,
                solved: 0,
                guesses: 0,
                solutions: Vec::new(),
                queue: Queue::Shared {
                    counter: counter_ref,
                    total,
                    threads,
                    next: 0,
                    end: 0,
                },
            };
            // SAFETY: available() checked by the public entry point;
            // CPU features are process-wide, so workers inherit them.
            unsafe { solver.run() };
            solver
        };
        let worker = &worker;
        let solvers: Vec<Solver> = std::thread::scope(|s| {
            let handles: Vec<_> =
                (1..threads).map(|_| s.spawn(move || worker())).collect();
            let mut out = vec![worker()];
            for h in handles {
                out.push(h.join().unwrap());
            }
            out
        });
        finish(solvers)
    }
}

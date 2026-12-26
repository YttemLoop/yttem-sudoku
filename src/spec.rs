//! Solver especulativo de UN puzzle con varios hilos (fase 25b).
//!
//! Objetivo: latencia de un puzzle duro suelto, no throughput de lote.
//! Para lotes sostenidos sigue mandando el paralelismo entre puzzles
//! (`-j N`, fase 17) o `--batch` en fáciles (fase 24): en esta VM la
//! cuota sostenida de ~1,5 CPU hace que especular por puzzle pierda en
//! flujo continuo de puzzles duros (medido en `proto-spec/`, fase 22c,
//! y re-medido con este módulo; ver cifras al final de esta cabecera).
//! La especulación gana latencia cuando hay núcleos/crédito de ráfaga.
//!
//! Integración en `main.rs`: basta `mod spec;` y despachar tras el
//! parseo a filas planas `[u8; 81]` que ya hace el campeón:
//!
//! ```ignore
//! mod spec;
//! // con --spec N (N = hilos totales, incluido el llamante):
//! let mut pool = spec::SpecPool::new(spec_threads);
//! for p in &flat {
//!     match pool.solve(p) {
//!         Some(sol) => { solved += 1;
//!                        if print_sol { println!("{}", String::from_utf8_lossy(&sol)); } }
//!         None => {}
//!     }
//! }
//! total_guesses = pool.stats().guesses;
//! ```
//!
//! API pública:
//! - [`SpecPool::new`]: pool persistente con la configuración por
//!   defecto (work-stealing, escalación a los 25 guesses, spin 5 µs).
//! - [`SpecPool::with_config`]: idem con [`SpecConfig`] explícita.
//! - [`SpecPool::solve`]: resuelve un puzzle; `Some([u8; 81])` con
//!   dígitos `b'1'..=b'9'`, o `None` si es inválido (givens duplicados
//!   en una unidad) o no tiene solución. La entrada usa la convención
//!   de filas planas del campeón: `b'1'..=b'9'` = given, cualquier
//!   otro byte (`b'0'`/`b'.'` incluidos) = vacío. La solución no tiene
//!   por qué coincidir con la del campeón secuencial (el orden de
//!   búsqueda cambia al especular), pero es válida y respeta givens.
//! - [`SpecPool::solve_batch`]: lista de puzzles, uno a uno con el
//!   pool (latencia por puzzle; NO es la vía de throughput).
//! - [`SpecPool::stats`]: contadores acumulados (sincroniza antes con
//!   los helpers si había ack diferido pendiente).
//! - [`solve_seq`]: el campeón secuencial de este módulo, sin pool.
//!
//! Estrategias ([`SpecStrategy`]):
//! - `WorkStealing` (defecto): el hilo principal sigue el camino del
//!   campeón y dona los subárboles alternativos (hermanos, incluido el
//!   último hijo) a una cola compartida FIFO mientras la cola esté por
//!   debajo de `ws_cap`; los helpers tiran de la cola y donan a su
//!   vez. En el proto fue la mejor en mediana/p90/p99 de Forum y la
//!   que menos trabajo desperdicia (+24 % guesses frente a +48 %).
//! - `Portfolio`: cada hilo resuelve el puzzle completo con un orden
//!   de valores distinto (campeón, descendente, frecuencia ascendente,
//!   frecuencia descendente; con más de 4 hilos, rotaciones); gana el
//!   primero y los demás abortan en el siguiente nodo. Más simple y
//!   con mejor media con stalls en el proto entrelazado, peor cola.
//!
//! Escalación tardía: el llamante resuelve primero SOLO con el campeón
//! secuencial exacto. Si termina antes del umbral, los helpers ni se
//! despiertan: cero sincronización y cero cuota quemada (un puzzle
//! fácil cuesta lo mismo que `solve_seq` más el chequeo del umbral
//! por nodo). Si cruza el umbral (`escalate_after_guesses` y/o
//! `escalate_after_us`, lo que antes ocurra; 0 = desactivado), se
//! aborta la pasada en solitario, se despacha a los helpers y todos
//! (llamante incluido) reinician en modo especulativo desde la raíz.
//! El coste es rehacer como mucho el trabajo hasta el umbral; a cambio
//! el camino no escalado es el campeón bit a bit. Con ambos umbrales a
//! 0 se despacha de inmediato (máxima ganancia en duros conocidos,
//! pérdida en fáciles: despertar helpers aparcados cuesta ~27 µs
//! medianos medidos en el proto). El umbral por guesses es
//! determinista e inmune al throttling; en el proto el temporal salió
//! peor, por eso el defecto es 25 guesses y `escalate_after_us = 0`.
//! Ojo: la escalación protege en fáciles y mezclas, pero un flujo
//! sostenido de puzzles duros escala siempre y sigue perdiendo contra
//! el secuencial en esta VM por la cuota; no usar `--spec` como vía
//! de throughput.
//!
//! Helpers: hilos persistentes del pool (se crean en `new`, se unen
//! en `Drop`; sin hilos residuales). Tras cada trabajo giran
//! `spin_us` µs esperando el siguiente despacho y luego se aparcan
//! (`park`/`unpark`). Spin corto (defecto 5 µs) solo paga si el
//! siguiente despacho llega dentro de la ventana; girar más quema la
//! cuota y throttlea a todos (medido en el proto: spin 20-200 µs peor
//! que aparcar). Con `defer_ack` (defecto) `solve` devuelve en cuanto
//! conoce la solución y la espera de ack de los helpers se difiere al
//! siguiente `solve`/`stats`/`Drop`: la latencia devuelta es «hasta
//! solución» y la limpieza la absorbe cualquier hueco ocioso (o el
//! siguiente puzzle si van espalda con espalda, donde queda contada).
//! Los guesses de `stats` solo son completos tras esa sincronización.
//!
//! Núcleo: copia reducida y autocontenida de nuestro campeón fase 23
//! (`solve20` modo 16384 + `propagate15` con hidden `dirty_digits`/
//! narrow de la fase 22, singles onefast/batch + banda con marcado
//! diferido y selección con reúso de agregados de la fase 23, init
//! SWAR de la fase 21), actualizada desde la base fase 20 del proto.
//! Sin código de tdoku ni de otros solvers. `solve_seq` reproduce los
//! guesses del campeón (10,9 Top1465, 105,4 Forum) y sus soluciones.
//! La primera creación de un pool calibra `rdtsc` (~5 ms, una vez por
//! proceso) para el spin y el umbral temporal.
//!
//! Rendimiento orientativo (esta VM compartida con otros agentes,
//! bloques entrelazados, mediana por puzzle entre 11 rondas; detalle
//! y crudos en `spec-test/`): Forum secuencial mediana ~61 µs;
//! work-stealing 4 hilos con escalación a 25 guesses ~52-58 µs
//! (p90 ~77-85 frente a ~125), despacho inmediato ~42-47 µs y
//! portfolio inmediato ~44-47 µs; en la sesión con más crédito de
//! ráfaga el inmediato bajó a 29 µs (2,3x en media de medianas),
//! en línea con el proto en sesión limpia (30 µs, 2,49x con la base
//! fase 20). En Top1465 la escalación deja la mediana intacta
//! (9,3 frente a 9,1 µs; solo escala el 9,7 %) y el despacho
//! inmediato la destruye (~23 µs). En sostenido mono-configuración
//! pierde contra el secuencial por la cuota de ~1,5 CPU (Forum
//! ~6,3-7,1k frente a ~10,2k puzzles/s en la misma sesión).

#![allow(dead_code)]

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// Estrategia especulativa del pool.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SpecStrategy {
    /// Donación de subárboles alternativos a cola FIFO compartida.
    WorkStealing,
    /// Un orden de valores por hilo; gana el primero que termina.
    Portfolio,
}

/// Configuración de [`SpecPool`]. `threads` cuenta el hilo llamante:
/// `threads = 1` es el campeón secuencial sin helpers.
#[derive(Clone, Copy, Debug)]
pub struct SpecConfig {
    pub threads: usize,
    pub strategy: SpecStrategy,
    /// Despachar helpers si el principal no ha resuelto tras estos
    /// guesses en solitario. 0 = sin umbral por guesses.
    pub escalate_after_guesses: u64,
    /// Despachar helpers si el principal no ha resuelto tras estos
    /// µs en solitario. 0 = sin umbral temporal. Con ambos a 0 el
    /// despacho es inmediato.
    pub escalate_after_us: u64,
    /// Ventana de spin de los helpers antes de aparcarse, en µs.
    pub spin_us: u64,
    /// Cap de la cola de donaciones work-stealing.
    pub ws_cap: usize,
    /// Devolver la solución sin esperar el ack de los helpers
    /// (la espera se difiere al siguiente `solve`/`stats`/`Drop`).
    pub defer_ack: bool,
}

impl SpecConfig {
    /// Defecto recomendado para latencia de puzzle duro sin saber su
    /// dureza: work-stealing, escalación a los 25 guesses, spin 5 µs.
    pub fn new(threads: usize) -> Self {
        SpecConfig {
            threads,
            strategy: SpecStrategy::WorkStealing,
            escalate_after_guesses: 25,
            escalate_after_us: 0,
            spin_us: 5,
            ws_cap: 3,
            defer_ack: true,
        }
    }
}

/// Contadores acumulados del pool (ver [`SpecPool::stats`]).
#[derive(Clone, Copy, Default, Debug)]
pub struct SpecStats {
    /// Puzzles pasados a `solve`/`solve_batch`.
    pub solves: u64,
    /// Puzzles que cruzaron el umbral y despacharon helpers.
    pub escalated: u64,
    /// Guesses totales, incluido el trabajo especulativo desperdiciado
    /// y la pasada en solitario abortada al escalar.
    pub guesses: u64,
}

// ---------- tablas del núcleo campeón (copia fase 23) ----------
const ALL: u128 = (1u128 << 81) - 1;

const fn build_units() -> ([u128; 9], [u128; 81], [u128; 81]) {
    let mut row = [0u128; 9];
    let mut col = [0u128; 9];
    let mut bx = [0u128; 9];
    let mut c = 0usize;
    while c < 81 {
        let bit = 1u128 << c;
        row[c / 9] |= bit;
        col[c % 9] |= bit;
        bx[(c / 27) * 3 + (c % 9) / 3] |= bit;
        c += 1;
    }
    let mut peer = [0u128; 81];
    let mut c = 0usize;
    while c < 81 {
        peer[c] = (row[c / 9] | col[c % 9] | bx[(c / 27) * 3 + (c % 9) / 3]) & !(1u128 << c);
        c += 1;
    }
    (bx, peer, {
        let mut b = [0u128; 81];
        let mut c = 0usize;
        while c < 81 {
            b[c] = 1u128 << c;
            c += 1;
        }
        b
    })
}
const BOX: [u128; 9] = build_units().0;
const PEER: [u128; 81] = build_units().1;
const BIT: [u128; 81] = build_units().2;

const fn build_peer_lohi() -> ([u64; 81], [u64; 81]) {
    let mut lo = [0u64; 81];
    let mut hi = [0u64; 81];
    let mut c = 0;
    while c < 81 {
        lo[c] = PEER[c] as u64;
        hi[c] = (PEER[c] >> 64) as u64;
        c += 1;
    }
    (lo, hi)
}
const PEER_LO: [u64; 81] = build_peer_lohi().0;
const PEER_HI: [u64; 81] = build_peer_lohi().1;

const fn build_box_bits9() -> ([u32; 81], [u32; 81]) {
    let mut bb = [0u32; 81];
    let mut ab = [0u32; 81];
    let mut c = 0usize;
    while c < 81 {
        let b = (c / 27) * 3 + (c % 9) / 3;
        bb[c] = 1u32 << b;
        let mut m = bb[c];
        let mut p = 0usize;
        while p < 81 {
            if PEER[c] & (1u128 << p) != 0 {
                m |= 1u32 << ((p / 27) * 3 + (p % 9) / 3);
            }
            p += 1;
        }
        ab[c] = m;
        c += 1;
    }
    (bb, ab)
}
const BOX_BIT9: [u32; 81] = build_box_bits9().0;
const AFFECTED_BOX9: [u32; 81] = build_box_bits9().1;
// Fase 23a: máscara de cajas afectadas (bajo) + bit de caja propia
// (alto) empaquetados, una carga en vez de dos en singles.
const fn build_affbox() -> [u32; 81] {
    let mut t = [0u32; 81];
    let mut c = 0usize;
    while c < 81 {
        t[c] = AFFECTED_BOX9[c] | (BOX_BIT9[c] << 16);
        c += 1;
    }
    t
}
const AFFBOX: [u32; 81] = build_affbox();

const fn build_triads() -> ([u128; 27], [u128; 27]) {
    let mut th = [0u128; 27];
    let mut tv = [0u128; 27];
    let mut h = 0usize;
    while h < 3 {
        let mut dr = 0usize;
        while dr < 3 {
            let mut bc = 0usize;
            while bc < 3 {
                let mut m = 0u128;
                let mut dc = 0usize;
                while dc < 3 {
                    m |= 1u128 << ((h * 3 + dr) * 9 + bc * 3 + dc);
                    dc += 1;
                }
                th[(h * 3 + dr) * 3 + bc] = m;
                bc += 1;
            }
            dr += 1;
        }
        h += 1;
    }
    let mut s = 0usize;
    while s < 3 {
        let mut br = 0usize;
        while br < 3 {
            let mut dc = 0usize;
            while dc < 3 {
                let mut m = 0u128;
                let mut dr = 0usize;
                while dr < 3 {
                    m |= 1u128 << ((br * 3 + dr) * 9 + s * 3 + dc);
                    dr += 1;
                }
                tv[(s * 3 + br) * 3 + dc] = m;
                dc += 1;
            }
            br += 1;
        }
        s += 1;
    }
    (th, tv)
}
const TRIAD_H: [u128; 27] = build_triads().0;
const TRIAD_V: [u128; 27] = build_triads().1;

const PERMS: [[usize; 3]; 6] = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];
const fn build_match_unsup() -> [u16; 512] {
    let mut t = [0u16; 512];
    let mut mask = 0usize;
    while mask < 512 {
        let mut sup = 0u16;
        let mut pi = 0;
        while pi < 6 {
            let p = PERMS[pi];
            let bits = (1u16 << p[0]) | (1u16 << (3 + p[1])) | (1u16 << (6 + p[2]));
            if mask as u16 & bits == bits {
                sup |= bits;
            }
            pi += 1;
        }
        t[mask] = if sup == 0 { 0x8000 } else { mask as u16 & !sup };
        mask += 1;
    }
    t
}
const MATCH_UNSUP: [u16; 512] = build_match_unsup();

const fn build_triad_all() -> ([[u128; 9]; 6], [[u16; 9]; 6]) {
    let mut tri = [[0u128; 9]; 6];
    let mut bx = [[0u16; 9]; 6];
    let mut h = 0;
    while h < 3 {
        let mut t = 0;
        while t < 9 {
            tri[h][t] = TRIAD_H[h * 9 + t];
            bx[h][t] = 1u16 << (h * 3 + t % 3);
            tri[3 + h][t] = TRIAD_V[h * 9 + t];
            bx[3 + h][t] = 1u16 << ((t / 3) * 3 + h);
            t += 1;
        }
        h += 1;
    }
    (tri, bx)
}
const TRIAD_ALL: [[u128; 9]; 6] = build_triad_all().0;
const TRIAD_BOXBIT: [[u16; 9]; 6] = build_triad_all().1;

#[inline(always)]
fn pext64(x: u64, mask: u64) -> u64 {
    #[cfg(all(target_arch = "x86_64", target_feature = "bmi2"))]
    unsafe {
        std::arch::x86_64::_pext_u64(x, mask)
    }
    #[cfg(not(all(target_arch = "x86_64", target_feature = "bmi2")))]
    {
        let mut m = mask;
        let mut r = 0u64;
        let mut bit = 1u64;
        while m != 0 {
            let low = m & m.wrapping_neg();
            if x & low != 0 {
                r |= bit;
            }
            bit <<= 1;
            m &= m - 1;
        }
        r
    }
}

#[inline(always)]
fn band_mats14(bd: u128) -> [u16; 6] {
    let lo = bd as u64;
    let hi = (bd >> 64) as u64;
    let xl = lo | (lo >> 1) | (lo >> 2) | (hi << 63) | (hi << 62);
    let xh = hi | (hi >> 1) | (hi >> 2);
    let yl = lo | (lo >> 9) | (lo >> 18) | (hi << 55) | (hi << 46);
    let h = pext64(xl, 0x9249_2492_4924_9249) | (pext64(xh, 0x0000_0000_0000_4924) << 22);
    let v = pext64(yl, 0x7FC0_000F_F800_01FF);
    [
        (h & 0x1ff) as u16,
        ((h >> 9) & 0x1ff) as u16,
        ((h >> 18) & 0x1ff) as u16,
        ((v & 7) | ((v >> 6) & 0x38) | ((v >> 12) & 0x1c0)) as u16,
        (((v >> 3) & 7) | ((v >> 9) & 0x38) | ((v >> 15) & 0x1c0)) as u16,
        (((v >> 6) & 7) | ((v >> 12) & 0x38) | ((v >> 18) & 0x1c0)) as u16,
    ]
}

// ---------- núcleo campeón fase 23 (copia reducida) ----------
#[derive(Clone, Copy)]
struct State15 {
    b: [u128; 9],
    u: u128,
    dirty: [u16; 9],
    dirty_all: u16,
    dirty_digits: u16,
    solved_box: [u16; 9],
    band_dirty: u16,
}

#[inline(always)]
fn assign_naked15(st: &mut State15, c: usize, d: usize) -> bool {
    let bit = unsafe { *BIT.get_unchecked(c) };
    if st.u & bit == 0 || st.b[d] & bit == 0 {
        return false;
    }
    st.u &= !bit;
    st.band_dirty |= 1u16 << d;
    st.b[d] &= !unsafe { *PEER.get_unchecked(c) };
    st.solved_box[d] |= unsafe { *BOX_BIT9.get_unchecked(c) as u16 };
    st.dirty[d] |= unsafe { *AFFECTED_BOX9.get_unchecked(c) as u16 };
    st.dirty_digits |= 1u16 << d;
    true
}

#[inline(always)]
fn assign_hidden15(st: &mut State15, c: usize, d: usize) -> bool {
    let bit = unsafe { *BIT.get_unchecked(c) };
    if st.u & bit == 0 {
        return st.b[d] & bit != 0;
    }
    if st.b[d] & bit == 0 {
        return false;
    }
    st.u &= !bit;
    let nbit = !bit;
    let mut present = 0u16;
    for dd in 0..9 {
        present |= (((st.b[dd] & bit) != 0) as u16) << dd;
        st.b[dd] &= nbit;
    }
    st.band_dirty |= present;
    st.b[d] |= bit;
    st.b[d] &= !unsafe { *PEER.get_unchecked(c) };
    let bb = unsafe { *BOX_BIT9.get_unchecked(c) as u16 };
    st.solved_box[d] |= bb;
    // Fase 22: marcado estrecho sin ramas (dirty_all forzaba iterar
    // los 9 dígitos en el siguiente escaneo hidden).
    for dd in 0..9 {
        st.dirty[dd] |= bb & ((present >> dd) & 1).wrapping_neg();
    }
    st.dirty_digits |= present;
    st.dirty[d] |= unsafe { *AFFECTED_BOX9.get_unchecked(c) as u16 };
    true
}

#[inline(always)]
fn assign_branch15(st: &mut State15, c: usize, d: usize, other: usize) -> bool {
    let bit = unsafe { *BIT.get_unchecked(c) };
    if st.u & bit == 0 || st.b[d] & bit == 0 {
        return false;
    }
    st.u &= !bit;
    let nbit = !bit;
    st.b[d] &= nbit;
    st.b[other] &= nbit;
    st.band_dirty |= (1u16 << d) | (1u16 << other);
    st.b[d] |= bit;
    st.b[d] &= !unsafe { *PEER.get_unchecked(c) };
    let bb = unsafe { *BOX_BIT9.get_unchecked(c) as u16 };
    st.solved_box[d] |= bb;
    st.dirty[d] |= bb | unsafe { *AFFECTED_BOX9.get_unchecked(c) as u16 };
    st.dirty[other] |= bb;
    st.dirty_digits |= (1u16 << d) | (1u16 << other);
    true
}

#[inline(always)]
fn assign_branch15_wide(st: &mut State15, c: usize, d: usize) -> bool {
    let bit = unsafe { *BIT.get_unchecked(c) };
    if st.u & bit == 0 {
        return st.b[d] & bit != 0;
    }
    if st.b[d] & bit == 0 {
        return false;
    }
    st.u &= !bit;
    let nbit = !bit;
    let mut present = 0u16;
    for dd in 0..9 {
        present |= (((st.b[dd] & bit) != 0) as u16) << dd;
        st.b[dd] &= nbit;
    }
    st.band_dirty |= present;
    st.b[d] |= bit;
    st.b[d] &= !unsafe { *PEER.get_unchecked(c) };
    let bb = unsafe { *BOX_BIT9.get_unchecked(c) as u16 };
    st.solved_box[d] |= bb;
    let mut pm = present;
    while pm != 0 {
        let dd = pm.trailing_zeros() as usize;
        pm &= pm - 1;
        st.dirty[dd] |= bb;
    }
    st.dirty[d] |= unsafe { *AFFECTED_BOX9.get_unchecked(c) as u16 };
    st.dirty_digits |= present;
    true
}

// Fase 23a: marcado dirty diferido a un solo flush por dígito de
// banda. changed <=> dirty_acc != 0. En None el llamante descarta el
// estado, así que perder el marcado acumulado es inobservable.
#[inline(always)]
fn band_digit15(st: &mut State15, d: usize) -> Option<bool> {
    let mut bd = st.b[d];
    let mats = band_mats14(bd);
    let mut dirty_acc = 0u16;
    for k in 0..6 {
        let unsup0 = unsafe { *MATCH_UNSUP.get_unchecked(mats[k] as usize) };
        if unsup0 & 0x8000 != 0 {
            return None;
        }
        let mut unsup = unsup0;
        while unsup != 0 {
            let t = unsup.trailing_zeros() as usize;
            unsup &= unsup - 1;
            let elim = bd & st.u & unsafe { *TRIAD_ALL.get_unchecked(k).get_unchecked(t) };
            if elim != 0 {
                bd &= !elim;
                dirty_acc |= unsafe { *TRIAD_BOXBIT.get_unchecked(k).get_unchecked(t) };
            }
        }
    }
    st.b[d] = bd;
    if dirty_acc != 0 {
        st.dirty[d] |= dirty_acc;
        st.dirty_digits |= 1u16 << d;
        st.band_dirty |= 1u16 << d;
        Some(true)
    } else {
        Some(false)
    }
}

// Fase 23a: máscara de dígitos presentes de un lote de singles.
#[cfg(all(target_arch = "x86_64", target_feature = "avx512f", target_feature = "bmi2"))]
#[inline(always)]
fn present_mask15(st: &State15, singles: u128) -> u16 {
    use std::arch::x86_64::*;
    unsafe {
        let sx = _mm_set_epi64x((singles >> 64) as i64, singles as i64);
        let sz = _mm512_broadcast_i32x4(sx);
        let zero = _mm512_setzero_si512();
        let b0 = _mm512_loadu_si512(st.b.as_ptr() as *const __m512i);
        let b1 = _mm512_loadu_si512(st.b.as_ptr().add(4) as *const __m512i);
        let m0 = _mm512_cmpeq_epi64_mask(_mm512_and_si512(b0, sz), zero) as u32;
        let m1 = _mm512_cmpeq_epi64_mask(_mm512_and_si512(b1, sz), zero) as u32;
        let nz0 = !m0;
        let nz1 = !m1;
        let p0 = _pext_u32(nz0 | (nz0 >> 1), 0x55);
        let p1 = _pext_u32(nz1 | (nz1 >> 1), 0x55);
        let p8 = ((singles & st.b[8]) != 0) as u32;
        (p0 | (p1 << 4) | (p8 << 8)) as u16
    }
}
#[cfg(not(all(target_arch = "x86_64", target_feature = "avx512f", target_feature = "bmi2")))]
#[inline(always)]
fn present_mask15(st: &State15, singles: u128) -> u16 {
    let mut present = 0u16;
    for d in 0..9 {
        present |= (((singles & st.b[d]) != 0) as u16) << d;
    }
    present
}

// Fase 23a: un único naked single, dígito vía uniones de grupo.
#[inline(always)]
fn assign_one_single15(st: &mut State15, singles: u128, o1: u128, o2: u128) {
    let bit = singles;
    let c = singles.trailing_zeros() as usize;
    let base = if bit & o1 != 0 {
        0
    } else if bit & o2 != 0 {
        3
    } else {
        6
    };
    let d = if st.b[base] & bit != 0 {
        base
    } else if st.b[base + 1] & bit != 0 {
        base + 1
    } else {
        base + 2
    };
    st.u &= !bit;
    let mark = 1u16 << d;
    st.band_dirty |= mark;
    st.dirty_digits |= mark;
    st.b[d] &= !unsafe { *PEER.get_unchecked(c) };
    let ab = unsafe { *AFFBOX.get_unchecked(c) };
    st.solved_box[d] |= (ab >> 16) as u16;
    st.dirty[d] |= ab as u16;
}

// Fase 23a: lote de singles, solo dígitos presentes, marcado diferido.
#[inline(always)]
fn assign_singles15(st: &mut State15, singles: u128) -> bool {
    let mut assigned = 0u128;
    let mut mark = 0u16;
    let mut present = present_mask15(st, singles);
    while present != 0 {
        let d = present.trailing_zeros() as usize;
        present &= present - 1;
        mark |= 1u16 << d;
        let mut s = singles & st.b[d];
        while s != 0 {
            let bit = s & s.wrapping_neg();
            let c = s.trailing_zeros() as usize;
            s &= s - 1;
            if st.b[d] & bit == 0 {
                return false;
            }
            assigned |= bit;
            st.b[d] &= !unsafe { *PEER.get_unchecked(c) };
            let ab = unsafe { *AFFBOX.get_unchecked(c) };
            st.solved_box[d] |= (ab >> 16) as u16;
            st.dirty[d] |= ab as u16;
        }
    }
    st.u &= !assigned;
    st.band_dirty |= mark;
    st.dirty_digits |= mark;
    true
}

// Fase 23b: agregados de grupo de la última iteración de propagación,
// reutilizados por la selección (fórmulas atleast).
#[derive(Clone, Copy, Default)]
struct Agg15 {
    o: [u128; 3],
    t: [u128; 3],
    twice: u128,
}

// Con AGG, agg debe ser no nulo; se escribe una vez, solo en el
// retorno de punto fijo. En contradicción o u == 0 no se escribe.
fn propagate15_impl<const AGG: bool>(st: &mut State15, agg: *mut Agg15) -> bool {
    loop {
        let (mut o1, mut t1, mut o2, mut t2, mut o3, mut t3) =
            (0u128, 0u128, 0u128, 0u128, 0u128, 0u128);
        for d in 0..3 {
            let m = st.b[d];
            t1 |= o1 & m;
            o1 |= m;
        }
        for d in 3..6 {
            let m = st.b[d];
            t2 |= o2 & m;
            o2 |= m;
        }
        for d in 6..9 {
            let m = st.b[d];
            t3 |= o3 & m;
            o3 |= m;
        }
        let once = o1 | o2 | o3;
        let twice = t1 | t2 | t3 | (o1 & o2) | (o1 & o3) | (o2 & o3);
        if st.u & !once != 0 {
            return false;
        }
        let singles = st.u & once & !twice;
        if singles != 0 {
            if singles & (singles - 1) == 0 {
                assign_one_single15(st, singles, o1, o2);
            } else if !assign_singles15(st, singles) {
                return false;
            }
            continue;
        }
        if st.u == 0 {
            return true;
        }
        {
            let mut found = [std::mem::MaybeUninit::<u16>::uninit(); 81];
            let mut nf = 0usize;
            // Fase 22: iterar solo dígitos con cajas dirty.
            let mut dm = st.dirty_digits;
            st.dirty_digits = 0;
            st.dirty_all = 0;
            while dm != 0 {
                let d = dm.trailing_zeros() as usize;
                dm &= dm - 1;
                let mut mask = st.dirty[d] & !st.solved_box[d];
                st.dirty[d] = 0;
                if mask == 0 {
                    continue;
                }
                let bd = st.b[d];
                let bdu = bd & st.u;
                while mask != 0 {
                    let bx = mask.trailing_zeros() as usize;
                    mask &= mask - 1;
                    let boxm = unsafe { *BOX.get_unchecked(bx) };
                    let m = bdu & boxm;
                    if m == 0 {
                        if bd & boxm == 0 {
                            return false;
                        }
                    } else if m & (m - 1) == 0 {
                        found[nf].write((m.trailing_zeros() as u16) | ((d as u16) << 8));
                        nf += 1;
                    }
                }
            }
            if nf > 0 {
                for j in 0..nf {
                    let cd = unsafe { found[j].assume_init() };
                    if !assign_hidden15(st, (cd & 0xff) as usize, (cd >> 8) as usize) {
                        return false;
                    }
                }
                continue;
            }
        }
        {
            let mut changed = false;
            let mut dm = st.band_dirty & 0x1ff;
            st.band_dirty = 0;
            while dm != 0 {
                let d = dm.trailing_zeros() as usize;
                dm &= dm - 1;
                if st.solved_box[d] == 0x1ff {
                    continue;
                }
                match band_digit15(st, d) {
                    None => return false,
                    Some(ch) => changed |= ch,
                }
            }
            if changed {
                continue;
            }
        }
        if AGG {
            unsafe {
                *agg = Agg15 { o: [o1, o2, o3], t: [t1, t2, t3], twice };
            }
        }
        return true;
    }
}

struct Ctx {
    w: [f32; 81],
    bump: f32,
    touched: [u8; 81],
    ntouched: usize,
}
impl Ctx {
    fn new() -> Self {
        Ctx { w: [0.0; 81], bump: 1.0, touched: [0; 81], ntouched: 0 }
    }
    #[inline]
    fn on_fail(&mut self, cell: usize) {
        if self.w[cell] == 0.0 && self.ntouched < 81 {
            self.touched[self.ntouched] = cell as u8;
            self.ntouched += 1;
        }
        self.w[cell] += self.bump;
        self.bump *= 1.010;
    }
    fn reset(&mut self) {
        for i in 0..self.ntouched {
            self.w[self.touched[i] as usize] = 0.0;
        }
        self.ntouched = 0;
        self.bump = 1.0;
    }
    fn clone_ctx(&self) -> Ctx {
        Ctx { w: self.w, bump: self.bump, touched: self.touched, ntouched: self.ntouched }
    }
}

// Fase 23b: e2/e3 desde los agregados de propagación (atleast).
#[inline(always)]
fn atleast15(st: &State15, agg: &Agg15) -> (u128, u128, u32) {
    let (o, t) = (agg.o, agg.t);
    let g3 = [
        st.b[0] & st.b[1] & st.b[2],
        st.b[3] & st.b[4] & st.b[5],
        st.b[6] & st.b[7] & st.b[8],
    ];
    let a3 = g3[0] | g3[1] | g3[2]
        | (t[0] & o[1]) | (t[0] & o[2]) | (t[1] & o[0])
        | (t[1] & o[2]) | (t[2] & o[0]) | (t[2] & o[1])
        | (o[0] & o[1] & o[2]);
    let a4 = (g3[0] & o[1]) | (g3[0] & o[2]) | (g3[1] & o[0])
        | (g3[1] & o[2]) | (g3[2] & o[0]) | (g3[2] & o[1])
        | (t[0] & t[1]) | (t[0] & t[2]) | (t[1] & t[2])
        | (t[0] & o[1] & o[2]) | (t[1] & o[0] & o[2]) | (t[2] & o[0] & o[1]);
    let e2 = st.u & agg.twice & !a3;
    let e3 = st.u & a3 & !a4;
    (e2, e3, e2.count_ones())
}

// Selección del campeón (fase 20/23): score = degree*7 + 5*w
// - pen(e3) + 0.75*bivp, cand = e2 (+e3 con pen 40 si ne2<=2);
// si ne2==0 cand=e3 o u. La variante solo cambia el orden de valores:
// 0 campeón | 1 descendente | 2 frecuencia asc | 3 frecuencia desc |
// >=11 rotación (portfolio con más de 4 hilos).
#[inline]
fn select_var(st: &State15, ctx: &Ctx, agg: &Agg15, variant: u8) -> (usize, [u8; 9], usize) {
    let (e2, e3, ne2) = atleast15(st, agg);
    let (cand, pen) = if ne2 == 0 {
        if e3 != 0 { (e3, 0.0f32) } else { (st.u, 0.0) }
    } else if ne2 <= 2 {
        (e2 | e3, 40.0f32)
    } else {
        (e2, 0.0)
    };
    let mut cell = usize::MAX;
    let mut best_score = f32::NEG_INFINITY;
    let mut m = cand;
    while m != 0 {
        let c = m.trailing_zeros() as usize;
        m &= m - 1;
        let degree = (unsafe { *PEER_LO.get_unchecked(c) } & st.u as u64).count_ones()
            + (unsafe { *PEER_HI.get_unchecked(c) } & (st.u >> 64) as u64).count_ones();
        let base = degree as f32 * 7.0 + 5.0 * ctx.w[c]
            - if pen != 0.0 && e2 & unsafe { *BIT.get_unchecked(c) } == 0 { pen } else { 0.0 };
        let bivp = (unsafe { *PEER_LO.get_unchecked(c) } & e2 as u64).count_ones()
            + (unsafe { *PEER_HI.get_unchecked(c) } & (e2 >> 64) as u64).count_ones();
        let score = base + bivp as f32 * 0.75;
        if score > best_score {
            best_score = score;
            cell = c;
        }
    }
    let bit = unsafe { *BIT.get_unchecked(cell) };
    let mut digs = [0u8; 9];
    let mut nd = 0usize;
    for d in 0..9 {
        if st.b[d] & bit != 0 {
            digs[nd] = d as u8;
            nd += 1;
        }
    }
    match variant {
        1 => digs[..nd].reverse(),
        2 | 3 => {
            for i in 1..nd {
                let mut j = i;
                while j > 0 {
                    let a = st.b[digs[j - 1] as usize].count_ones();
                    let b = st.b[digs[j] as usize].count_ones();
                    let swap = if variant == 2 { b < a } else { b > a };
                    if !swap {
                        break;
                    }
                    digs.swap(j - 1, j);
                    j -= 1;
                }
            }
        }
        v if v >= 11 => {
            let r = ((v - 11) as usize) % nd.max(1);
            digs[..nd].rotate_left(r);
        }
        _ => {}
    }
    (cell, digs, nd)
}

#[inline(always)]
fn assign_child(st: &State15, cell: usize, digs: &[u8; 9], nd: usize, i: usize) -> Option<State15> {
    let d = digs[i] as usize;
    let mut child = *st;
    let ok = if nd == 2 {
        assign_branch15(&mut child, cell, d, digs[1 - i] as usize)
    } else {
        assign_branch15_wide(&mut child, cell, d)
    };
    if ok {
        Some(child)
    } else {
        None
    }
}

// Campeón recursivo (solve20 modo 16384, último hijo en cola).
// CHECK=true chequea abort/cb por nodo (portfolio y escalación);
// con CHECK=false es el camino secuencial puro. cb devuelve true
// para abortar (umbral de escalación cruzado).
fn solve_rec<const CHECK: bool, F: FnMut(u64) -> bool>(
    mut st: State15,
    guesses: &mut u64,
    out: &mut Option<State15>,
    ctx: &mut Ctx,
    variant: u8,
    abort: &AtomicBool,
    cb: &mut F,
) {
    let mut pending = [0u8; 96];
    let mut npend = 0usize;
    let mut agg = Agg15::default();
    'tail: loop {
        if CHECK && (abort.load(Ordering::Acquire) || cb(*guesses)) {
            return;
        }
        if !propagate15_impl::<true>(&mut st, &mut agg) {
            for k in (0..npend).rev() {
                ctx.on_fail(pending[k] as usize);
            }
            return;
        }
        if st.u == 0 {
            *out = Some(st);
            return;
        }
        let (cell, digs, nd) = select_var(&st, ctx, &agg, variant);
        for i in 0..nd {
            *guesses += 1;
            if i + 1 == nd {
                let d = digs[i] as usize;
                let ok = if nd == 2 {
                    assign_branch15(&mut st, cell, d, digs[0] as usize)
                } else {
                    assign_branch15_wide(&mut st, cell, d)
                };
                if !ok {
                    ctx.on_fail(cell);
                    for k in (0..npend).rev() {
                        ctx.on_fail(pending[k] as usize);
                    }
                    return;
                }
                pending[npend] = cell as u8;
                npend += 1;
                continue 'tail;
            }
            if let Some(child) = assign_child(&st, cell, &digs, nd, i) {
                let mut sub_out = None;
                solve_rec::<CHECK, F>(child, guesses, &mut sub_out, ctx, variant, abort, cb);
                if sub_out.is_some() {
                    *out = sub_out;
                    return;
                }
                if CHECK && abort.load(Ordering::Relaxed) {
                    return;
                }
            }
            ctx.on_fail(cell);
        }
        return;
    }
}

// Fase 21: escaneo SWAR de givens (detección exacta '1'..'9').
#[inline(always)]
fn scan_givens_swar<F: FnMut(usize, usize)>(p: &[u8; 81], mut f: F) {
    let mut base = 0usize;
    while base + 8 <= 81 {
        let x = unsafe { std::ptr::read_unaligned(p.as_ptr().add(base) as *const u64) };
        let hi = x & 0xf0f0_f0f0_f0f0_f0f0u64;
        let lo = x & 0x0f0f_0f0f_0f0f_0f0fu64;
        let t = hi ^ 0x3030_3030_3030_3030u64;
        let hi3 = t.wrapping_sub(0x0101_0101_0101_0101) & !t & 0x8080_8080_8080_8080;
        let lo_ge1 = lo.wrapping_add(0x7f7f_7f7f_7f7f_7f7f) & 0x8080_8080_8080_8080;
        let lo_le9 = !(lo.wrapping_add(0x7676_7676_7676_7676)) & 0x8080_8080_8080_8080;
        let mut m = hi3 & lo_ge1 & lo_le9;
        while m != 0 {
            let byte = (m.trailing_zeros() / 8) as usize;
            m &= !(1u64 << (byte * 8 + 7));
            let c = base + byte;
            f(c, (p[c] - b'1') as usize);
        }
        base += 8;
    }
    if base < 81 {
        let v = p[base];
        if v >= b'1' && v <= b'9' {
            f(base, (v - b'1') as usize);
        }
    }
}

fn init_state(p: &[u8; 81]) -> Option<State15> {
    let mut given = [0u128; 9];
    let mut peer_union = [0u128; 9];
    let mut solved_box = [0u16; 9];
    let mut solved = 0u128;
    let mut ok = true;
    scan_givens_swar(p, |c, d| {
        let bit = unsafe { *BIT.get_unchecked(c) };
        if solved & bit != 0 || peer_union[d] & bit != 0 {
            ok = false;
        }
        given[d] |= bit;
        peer_union[d] |= PEER[c];
        solved |= bit;
        solved_box[d] |= unsafe { *BOX_BIT9.get_unchecked(c) as u16 };
    });
    if !ok {
        return None;
    }
    let mut b = [0u128; 9];
    for d in 0..9 {
        b[d] = (ALL & !peer_union[d] & !solved) | given[d];
    }
    Some(State15 {
        b,
        u: ALL & !solved,
        dirty: [0x1ff; 9],
        dirty_all: 0x1ff,
        dirty_digits: 0x1ff,
        solved_box,
        band_dirty: 0x1ff,
    })
}

fn sol_bytes(st: &State15) -> [u8; 81] {
    let mut s = [b'0'; 81];
    for c in 0..81 {
        let bit = 1u128 << c;
        for d in 0..9 {
            if st.b[d] & bit != 0 {
                s[c] = b'1' + d as u8;
                break;
            }
        }
    }
    s
}

/// Campeón secuencial de este módulo (fase 23), sin pool ni hilos.
pub fn solve_seq(puzzle: &[u8; 81]) -> Option<[u8; 81]> {
    let mut ctx = Ctx::new();
    let mut g = 0u64;
    let mut out = None;
    let never = AtomicBool::new(false);
    if let Some(st) = init_state(puzzle) {
        solve_rec::<false, _>(st, &mut g, &mut out, &mut ctx, 0, &never, &mut |_| false);
    }
    out.map(|st| sol_bytes(&st))
}

// ---------- reloj (rdtsc calibrado; fallback Instant) ----------
#[inline(always)]
fn ticks() -> u64 {
    #[cfg(target_arch = "x86_64")]
    unsafe {
        core::arch::x86_64::_rdtsc()
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        use std::sync::OnceLock;
        static EPOCH: OnceLock<std::time::Instant> = OnceLock::new();
        EPOCH.get_or_init(std::time::Instant::now).elapsed().as_nanos() as u64
    }
}

fn cycles_per_us() -> u64 {
    use std::sync::OnceLock;
    static CPU: OnceLock<u64> = OnceLock::new();
    *CPU.get_or_init(|| {
        #[cfg(not(target_arch = "x86_64"))]
        {
            1000 // ticks() son nanosegundos
        }
        #[cfg(target_arch = "x86_64")]
        {
            let t0 = std::time::Instant::now();
            let c0 = ticks();
            while t0.elapsed().as_micros() < 5_000 {
                std::hint::spin_loop();
            }
            let us = t0.elapsed().as_micros() as u64;
            (ticks().wrapping_sub(c0) / us.max(1)).max(1)
        }
    })
}

// ---------- pool especulativo ----------
struct Task {
    st: State15,
    ctx: Ctx,
}

struct Shared {
    gen: AtomicU64,
    shutdown: AtomicBool,
    done: AtomicBool,
    solution: Mutex<Option<State15>>,
    queue: Mutex<VecDeque<Task>>,
    qlen: AtomicUsize,
    active: AtomicUsize,
    ack: AtomicUsize,
    waiters: AtomicUsize,
    threads: Mutex<Vec<std::thread::Thread>>,
    // descriptor del trabajo (escrito antes del bump de gen)
    job_puzzle: Mutex<[u8; 81]>,
    job_strategy: AtomicUsize, // 0 work-stealing, 1 portfolio
    total_guesses: AtomicU64,
    spin_cycles: AtomicU64,
    cap: AtomicUsize,
}

impl Shared {
    fn new(spin_cycles: u64, cap: usize) -> Self {
        Shared {
            gen: AtomicU64::new(0),
            shutdown: AtomicBool::new(false),
            done: AtomicBool::new(false),
            solution: Mutex::new(None),
            queue: Mutex::new(VecDeque::new()),
            qlen: AtomicUsize::new(0),
            active: AtomicUsize::new(0),
            ack: AtomicUsize::new(0),
            waiters: AtomicUsize::new(0),
            threads: Mutex::new(Vec::new()),
            job_puzzle: Mutex::new([b'.'; 81]),
            job_strategy: AtomicUsize::new(0),
            total_guesses: AtomicU64::new(0),
            spin_cycles: AtomicU64::new(spin_cycles),
            cap: AtomicUsize::new(cap),
        }
    }
    fn unpark_all(&self) {
        for t in self.threads.lock().unwrap().iter() {
            t.unpark();
        }
    }
    fn set_solution(&self, st: State15) {
        {
            let mut s = self.solution.lock().unwrap();
            if s.is_none() {
                *s = Some(st);
            }
        }
        self.done.store(true, Ordering::Release);
        self.unpark_all();
    }
    // Terminación WS: cola vacía y nadie trabajando. Bajo el lock de
    // la cola; pop+active++ también bajo lock, sin carrera.
    fn maybe_done(&self) {
        let q = self.queue.lock().unwrap();
        if q.is_empty() && self.active.load(Ordering::Relaxed) == 0 {
            drop(q);
            self.done.store(true, Ordering::Release);
            self.unpark_all();
        }
    }
}

// Variantes portfolio por índice de trabajador (0 = llamante).
// Elegidas por cribado solo + oráculo en el proto (fase 22c).
fn port_variant(idx: usize) -> u8 {
    match idx {
        0 => 0,
        1 => 1,
        2 => 2,
        3 => 3,
        _ => 11 + (idx as u8 % 8),
    }
}

// Solver work-stealing: en cada rama los hijos alternativos (i>=1,
// incluido el último) se donan a la cola compartida ANTES de explorar
// el hijo 0 en local, mientras la cola esté bajo el cap; si no, se
// exploran en local en orden del campeón tras el hijo 0. El fallo de
// una tarea donada no realimenta on_fail al donante (los pesos
// divergen: parte del trabajo extra medido).
fn solve_ws(
    mut st: State15,
    guesses: &mut u64,
    out: &mut Option<State15>,
    ctx: &mut Ctx,
    sh: &Arc<Shared>,
) {
    if sh.done.load(Ordering::Relaxed) {
        return;
    }
    let mut agg = Agg15::default();
    if !propagate15_impl::<true>(&mut st, &mut agg) {
        return;
    }
    if st.u == 0 {
        *out = Some(st);
        return;
    }
    let (cell, digs, nd) = select_var(&st, ctx, &agg, 0);
    let cap = sh.cap.load(Ordering::Relaxed);
    let mut local: [Option<State15>; 8] = [None; 8];
    let mut nlocal = 0usize;
    for i in 1..nd {
        *guesses += 1;
        let child = match assign_child(&st, cell, &digs, nd, i) {
            Some(c) => c,
            None => {
                ctx.on_fail(cell);
                continue;
            }
        };
        if sh.qlen.load(Ordering::Relaxed) < cap {
            {
                let mut q = sh.queue.lock().unwrap();
                q.push_back(Task { st: child, ctx: ctx.clone_ctx() });
                sh.qlen.store(q.len(), Ordering::Relaxed);
            }
            if sh.waiters.load(Ordering::SeqCst) > 0 {
                sh.unpark_all();
            }
        } else {
            local[nlocal] = Some(child);
            nlocal += 1;
        }
    }
    // Hijo 0 en local (camino del campeón).
    *guesses += 1;
    if let Some(child) = assign_child(&st, cell, &digs, nd, 0) {
        let mut sub_out = None;
        solve_ws(child, guesses, &mut sub_out, ctx, sh);
        if sub_out.is_some() {
            *out = sub_out;
            return;
        }
        if sh.done.load(Ordering::Relaxed) {
            return;
        }
    }
    ctx.on_fail(cell);
    for k in 0..nlocal {
        if sh.done.load(Ordering::Relaxed) {
            return;
        }
        let child = local[k].take().unwrap();
        let mut sub_out = None;
        solve_ws(child, guesses, &mut sub_out, ctx, sh);
        if sub_out.is_some() {
            *out = sub_out;
            return;
        }
        ctx.on_fail(cell);
    }
}

// Bucle de trabajador WS (helpers y llamante tras su tarea inicial):
// tira tareas FIFO de la cola hasta solución o terminación.
fn worker_loop_ws(sh: &Arc<Shared>, guesses: &mut u64) {
    loop {
        if sh.done.load(Ordering::Relaxed) {
            return;
        }
        let task = {
            let mut q = sh.queue.lock().unwrap();
            let t = q.pop_front();
            if t.is_some() {
                sh.qlen.store(q.len(), Ordering::Relaxed);
                sh.active.fetch_add(1, Ordering::Relaxed);
            }
            t
        };
        match task {
            Some(t) => {
                let mut ctx = t.ctx;
                let mut out = None;
                solve_ws(t.st, guesses, &mut out, &mut ctx, sh);
                // Publicar la solución ANTES de soltar `active`: si no,
                // otro hilo puede declarar terminación (cola vacía,
                // active=0) y el llamante leería None con la solución
                // aún sin publicar.
                if let Some(st) = out {
                    sh.set_solution(st);
                }
                sh.active.fetch_sub(1, Ordering::Relaxed);
                if out.is_some() {
                    return;
                }
                sh.maybe_done();
            }
            None => {
                sh.maybe_done();
                if sh.done.load(Ordering::Relaxed) {
                    return;
                }
                // Spin corto esperando donaciones, luego park breve.
                let spin = sh.spin_cycles.load(Ordering::Relaxed);
                let t0 = ticks();
                let mut got = false;
                while ticks().wrapping_sub(t0) < spin {
                    if sh.done.load(Ordering::Relaxed) || sh.qlen.load(Ordering::Relaxed) > 0 {
                        got = true;
                        break;
                    }
                    std::hint::spin_loop();
                }
                if !got && !sh.done.load(Ordering::Relaxed) && sh.qlen.load(Ordering::Relaxed) == 0 {
                    sh.waiters.fetch_add(1, Ordering::SeqCst);
                    if !sh.done.load(Ordering::Relaxed) && sh.qlen.load(Ordering::SeqCst) == 0 {
                        std::thread::park_timeout(std::time::Duration::from_micros(200));
                    }
                    sh.waiters.fetch_sub(1, Ordering::SeqCst);
                }
            }
        }
    }
}

fn helper_main(sh: Arc<Shared>, idx: usize) {
    let mut seen_gen = 0u64;
    loop {
        // Esperar la siguiente generación: spin corto, luego park.
        let spin = sh.spin_cycles.load(Ordering::Relaxed);
        let t0 = ticks();
        loop {
            if sh.shutdown.load(Ordering::Acquire) {
                return;
            }
            let g = sh.gen.load(Ordering::Acquire);
            if g != seen_gen {
                seen_gen = g;
                break;
            }
            if ticks().wrapping_sub(t0) < spin {
                std::hint::spin_loop();
            } else {
                std::thread::park();
            }
        }
        if sh.shutdown.load(Ordering::Acquire) {
            return;
        }
        let mut guesses = 0u64;
        match sh.job_strategy.load(Ordering::Relaxed) {
            1 => {
                // Portfolio: mi variante desde la raíz.
                let p = *sh.job_puzzle.lock().unwrap();
                let mut ctx = Ctx::new();
                let mut out = None;
                if let Some(st) = init_state(&p) {
                    solve_rec::<true, _>(
                        st,
                        &mut guesses,
                        &mut out,
                        &mut ctx,
                        port_variant(idx),
                        &sh.done,
                        &mut |_| false,
                    );
                }
                if let Some(st) = out {
                    sh.set_solution(st);
                }
            }
            _ => worker_loop_ws(&sh, &mut guesses),
        }
        sh.total_guesses.fetch_add(guesses, Ordering::Relaxed);
        sh.ack.fetch_add(1, Ordering::Release);
    }
}

/// Pool persistente de helpers especulativos. Crear una vez y reusar
/// entre puzzles; al `Drop` se unen todos los hilos.
pub struct SpecPool {
    cfg: SpecConfig,
    sh: Option<Arc<Shared>>,
    handles: Vec<std::thread::JoinHandle<()>>,
    nhelpers: usize,
    pending_ack: Option<usize>, // base de ack diferida (solo llamante)
    ctx: Ctx,                    // contexto reutilizado en solitario
    stats: SpecStats,
}

impl SpecPool {
    /// Pool con la configuración por defecto (ver [`SpecConfig::new`]).
    pub fn new(threads: usize) -> Self {
        Self::with_config(SpecConfig::new(threads))
    }

    pub fn with_config(mut cfg: SpecConfig) -> Self {
        cfg.threads = cfg.threads.clamp(1, 32);
        let nhelpers = cfg.threads - 1;
        let sh = if nhelpers > 0 {
            let spin_cycles = cfg.spin_us.saturating_mul(cycles_per_us());
            Some(Arc::new(Shared::new(spin_cycles, cfg.ws_cap.max(1))))
        } else {
            None
        };
        let mut handles = Vec::new();
        if let Some(sh) = &sh {
            for idx in 1..=nhelpers {
                let sh2 = sh.clone();
                let h = std::thread::spawn(move || helper_main(sh2, idx));
                sh.threads.lock().unwrap().push(h.thread().clone());
                handles.push(h);
            }
        }
        SpecPool {
            cfg,
            sh,
            handles,
            nhelpers,
            pending_ack: None,
            ctx: Ctx::new(),
            stats: SpecStats::default(),
        }
    }

    /// Hilos totales del pool, incluido el llamante.
    pub fn threads(&self) -> usize {
        self.cfg.threads
    }

    fn wait_pending_ack(&mut self) {
        if let (Some(base), Some(sh)) = (self.pending_ack.take(), &self.sh) {
            let mut spins = 0u32;
            while sh.ack.load(Ordering::Acquire) < base + self.nhelpers {
                // Fase 28 (auditoria): si un helper murio (panic con
                // unwind; en release panic=abort mata el proceso),
                // su ack nunca llegara: no girar para siempre en
                // stats/Drop. Un helper solo termina por shutdown
                // (aun no senalado aqui) o por panic.
                if self.handles.iter().any(|h| h.is_finished()) {
                    break;
                }
                if spins < 2000 {
                    std::hint::spin_loop();
                    spins += 1;
                } else {
                    std::thread::yield_now();
                }
            }
            self.stats.guesses += sh.total_guesses.swap(0, Ordering::Relaxed);
        }
    }

    /// Contadores acumulados; sincroniza antes con los helpers si
    /// había ack diferido, para que `guesses` sea completo.
    pub fn stats(&mut self) -> SpecStats {
        self.wait_pending_ack();
        self.stats
    }

    /// Resuelve un puzzle (ver cabecera del módulo).
    pub fn solve(&mut self, puzzle: &[u8; 81]) -> Option<[u8; 81]> {
        self.stats.solves += 1;
        let st = match init_state(puzzle) {
            Some(st) => st,
            None => return None,
        };
        let immediate = self.cfg.escalate_after_guesses == 0 && self.cfg.escalate_after_us == 0;
        if self.sh.is_none() || !immediate {
            // Pasada en solitario: campeón exacto hasta el umbral.
            self.ctx.reset();
            let mut guesses = 0u64;
            let mut out = None;
            let never = AtomicBool::new(false);
            if self.sh.is_none() {
                solve_rec::<false, _>(
                    st,
                    &mut guesses,
                    &mut out,
                    &mut self.ctx,
                    0,
                    &never,
                    &mut |_| false,
                );
                self.stats.guesses += guesses;
                return out.map(|s| sol_bytes(&s));
            }
            let guess_limit = self.cfg.escalate_after_guesses;
            let start = ticks();
            let tick_limit = self.cfg.escalate_after_us.saturating_mul(cycles_per_us());
            let mut escalated = false;
            solve_rec::<true, _>(
                st,
                &mut guesses,
                &mut out,
                &mut self.ctx,
                0,
                &never,
                &mut |g| {
                    let due = (guess_limit > 0 && g >= guess_limit)
                        || (tick_limit > 0 && ticks().wrapping_sub(start) >= tick_limit);
                    if due {
                        escalated = true;
                    }
                    due
                },
            );
            self.stats.guesses += guesses;
            if !escalated {
                return out.map(|s| sol_bytes(&s));
            }
            // Umbral cruzado: especular desde la raíz (abajo).
        }
        self.solve_speculative(puzzle, st)
    }

    fn solve_speculative(&mut self, puzzle: &[u8; 81], st: State15) -> Option<[u8; 81]> {
        self.stats.escalated += 1;
        self.wait_pending_ack();
        let sh = self.sh.as_ref().expect("pool con helpers");
        sh.done.store(false, Ordering::Relaxed);
        *sh.solution.lock().unwrap() = None;
        {
            let mut q = sh.queue.lock().unwrap();
            q.clear();
        }
        sh.qlen.store(0, Ordering::Relaxed);
        sh.active.store(1, Ordering::Relaxed); // tarea inicial del llamante
        sh.total_guesses.store(0, Ordering::Relaxed);
        *sh.job_puzzle.lock().unwrap() = *puzzle;
        sh.job_strategy.store(
            match self.cfg.strategy {
                SpecStrategy::WorkStealing => 0,
                SpecStrategy::Portfolio => 1,
            },
            Ordering::Relaxed,
        );
        let ack_base = sh.ack.load(Ordering::Acquire);
        // Despacho: bump de generación + unpark (los que giran lo ven
        // en el spin; los aparcados despiertan).
        sh.gen.fetch_add(1, Ordering::Release);
        sh.unpark_all();

        let mut main_guesses = 0u64;
        let mut out = None;
        match self.cfg.strategy {
            SpecStrategy::Portfolio => {
                let mut ctx = Ctx::new();
                solve_rec::<true, _>(
                    st,
                    &mut main_guesses,
                    &mut out,
                    &mut ctx,
                    port_variant(0),
                    &sh.done,
                    &mut |_| false,
                );
                sh.active.fetch_sub(1, Ordering::Relaxed);
                if let Some(s) = out {
                    sh.set_solution(s);
                } else {
                    // Sin solución propia: o la tiene un helper o el
                    // puzzle no tiene solución; en ambos casos hay que
                    // esperar a que todos terminen (done solo se pone
                    // al encontrar solución en portfolio).
                    sh.done.store(true, Ordering::Release);
                    sh.unpark_all();
                }
            }
            SpecStrategy::WorkStealing => {
                let mut ctx = Ctx::new();
                solve_ws(st, &mut main_guesses, &mut out, &mut ctx, sh);
                if let Some(s) = out {
                    sh.set_solution(s);
                }
                sh.active.fetch_sub(1, Ordering::Relaxed);
                if out.is_none() && !sh.done.load(Ordering::Relaxed) {
                    // Queda trabajo donado: el llamante también tira.
                    worker_loop_ws(sh, &mut main_guesses);
                }
            }
        }
        self.stats.guesses += main_guesses;
        let sol = *sh.solution.lock().unwrap();
        if self.cfg.defer_ack && sol.is_some() {
            // Latencia hasta solución; ack diferido (ver cabecera).
            self.pending_ack = Some(ack_base);
            return sol.map(|s| sol_bytes(&s));
        }
        self.pending_ack = Some(ack_base);
        let sh = sh.clone();
        self.wait_pending_ack();
        // Re-leer tras el ack: un helper pudo publicar la solución
        // justo después de la primera lectura.
        let sol = *sh.solution.lock().unwrap();
        sol.map(|s| sol_bytes(&s))
    }

    /// Resuelve una lista uno a uno con el pool, en orden de entrada.
    /// Es la vía de latencia por puzzle, no de throughput de lote.
    pub fn solve_batch(&mut self, puzzles: &[[u8; 81]]) -> Vec<Option<[u8; 81]>> {
        puzzles.iter().map(|p| self.solve(p)).collect()
    }
}

impl Drop for SpecPool {
    fn drop(&mut self) {
        // Sin hilos residuales: sincronizar ack diferido, señalar
        // shutdown, despertar a todos y unirlos.
        self.wait_pending_ack();
        if let Some(sh) = &self.sh {
            sh.shutdown.store(true, Ordering::Release);
            sh.gen.fetch_add(1, Ordering::Release);
            sh.unpark_all();
        }
        for h in self.handles.drain(..) {
            let _ = h.join();
        }
    }
}

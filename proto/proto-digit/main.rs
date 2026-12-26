// Prototipo A (fase 8): nucleo de nodos baratos con bitboards por digito.
//
// Estado: B[d] : u128 con los 81 bits de celda (celda = fila*9+col).
//   - bit puesto en B[d] y en U  => d es candidato en esa celda sin resolver
//   - bit puesto en B[d] y no en U => celda resuelta con digito d
//     (asignar elimina d de los peers, asi que en cada unidad B[d] tiene
//      como mucho un bit resuelto y ningun candidato si ya esta colocado)
// U : u128 mascara de celdas sin resolver.
// dirty[d] : u32, bits de las 27 unidades donde B[d] cambio desde el ultimo
//   escaneo hidden; permite escanear solo pares (unidad,digito) sucios en
//   hidden singles y en locked candidates (un check locked (d,unidad) solo
//   puede cambiar si B[d] cambio dentro de esa unidad).
// dirty_all: unidades sucias para todos los digitos; solved_units[d]:
// unidades donde d ya esta colocado (se saltan en los escaneos);
// pairs_dirty: unidades donde cambio la matriz de candidatos.
// La solucion se lee de B al final, sin trail ni array que deshacer.
//
// Propagacion por operaciones de conjuntos:
//   - naked singles: once/twice sobre los 9 tableros (B[d]&U)
//   - hidden singles + digito ausente en unidad: solo pares sucios
//   - locked candidates con AND de u128, solo sucios. Por defecto solo
//     pointing (caja -> linea) y solo hasta profundidad 1: es lo que paga
//     en tasa; claiming y locked mas profundo bajan guesses pero no tasa.
//   - pairs en raiz, por defecto solo naked (via lista exactly-2); hidden
//     pairs tambien implementados (mascaras de posiciones por unidad).
// Ramificacion: celda bivaluada (exactly-2 via once/twice/thrice), si no
// exactly-3, si no menor cardinalidad; desempate por grado (peers sin
// resolver), que es la palanca de guesses mas barata.
//
// Uso: lee puzzles de stdin (lineas de 81 chars, digitos/./0, # ignoradas)
//   -r N        repeticiones
//   --print     imprime soluciones
//   Ablaciones: --hidden=0|1 --locked=N --lockedkind=1|2|3 --pairs=N
//     --pairskind=1|2|3 --pairsiters=N --branch=0..7 --dorder=0..4
//     --dirty=0|1
//     (N = profundidad maxima, -1 = nunca; lockedkind: 1 pointing,
//      2 claiming, 3 ambos; pairskind: 1 naked, 2 hidden, 3 ambos;
//      branch: 0 primera, 1 ultima, 2 max grado, 3 max suma peers-digito,
//      4 min suma, 5 grado*32+suma, 6 grado+desempate suma, 7 grado ultimo;
//      dorder: 0 natural, 1/2 mas/menos eliminaciones en peers primero,
//      3/4 mas/menos candidatos totales primero)
// Estadisticas a stderr como el solver principal.

use std::io::{self, BufWriter, Read, Write};
use std::time::Instant;

const ALL: u128 = (1u128 << 81) - 1;
const ALL_UNITS: u32 = (1u32 << 27) - 1;

const fn build_units() -> ([u128; 9], [u128; 9], [u128; 9], [u128; 27], [u128; 81]) {
    let mut row = [0u128; 9];
    let mut col = [0u128; 9];
    let mut bx = [0u128; 9];
    let mut c = 0usize;
    while c < 81 {
        let r = c / 9;
        let k = c % 9;
        let b = (r / 3) * 3 + k / 3;
        let bit = 1u128 << c;
        row[r] |= bit;
        col[k] |= bit;
        bx[b] |= bit;
        c += 1;
    }
    let mut unit = [0u128; 27];
    let mut i = 0;
    while i < 9 {
        unit[i] = row[i];
        unit[9 + i] = col[i];
        unit[18 + i] = bx[i];
        i += 1;
    }
    let mut peer = [0u128; 81];
    let mut c = 0usize;
    while c < 81 {
        let r = c / 9;
        let k = c % 9;
        let b = (r / 3) * 3 + k / 3;
        peer[c] = (row[r] | col[k] | bx[b]) & !(1u128 << c);
        c += 1;
    }
    (row, col, bx, unit, peer)
}
const ROW: [u128; 9] = build_units().0;
const COL: [u128; 9] = build_units().1;
const BOX: [u128; 9] = build_units().2;
const UNIT: [u128; 27] = build_units().3;
const PEER: [u128; 81] = build_units().4;

const fn build_rcb() -> ([u8; 81], [u8; 81], [u8; 81]) {
    let mut r = [0u8; 81];
    let mut k = [0u8; 81];
    let mut b = [0u8; 81];
    let mut c = 0usize;
    while c < 81 {
        r[c] = (c / 9) as u8;
        k[c] = (c % 9) as u8;
        b[c] = ((c / 27) * 3 + (c % 9) / 3) as u8;
        c += 1;
    }
    (r, k, b)
}
const ROW_OF: [u8; 81] = build_rcb().0;
const COL_OF: [u8; 81] = build_rcb().1;
const BOX_OF: [u8; 81] = build_rcb().2;

/// UNITS_OF[c]: bits de fila/columna/caja de c.
/// AFFECTED[c]: unidades que contienen algun peer de c o la propia c
/// (donde puede cambiar B[d] al asignar c=d).
const fn build_dirty_masks() -> ([u32; 81], [u32; 81]) {
    let mut units_of = [0u32; 81];
    let mut affected = [0u32; 81];
    let mut c = 0usize;
    while c < 81 {
        let r = c / 9;
        let k = c % 9;
        let b = (r / 3) * 3 + k / 3;
        units_of[c] = (1u32 << r) | (1u32 << (9 + k)) | (1u32 << (18 + b));
        let mut m = units_of[c];
        let mut p = 0usize;
        while p < 81 {
            if PEER[c] & (1u128 << p) != 0 {
                let pr = p / 9;
                let pk = p % 9;
                let pb = (pr / 3) * 3 + pk / 3;
                m |= (1u32 << pr) | (1u32 << (9 + pk)) | (1u32 << (18 + pb));
            }
            p += 1;
        }
        affected[c] = m;
        c += 1;
    }
    (units_of, affected)
}
const UNITS_OF: [u32; 81] = build_dirty_masks().0;
const AFFECTED: [u32; 81] = build_dirty_masks().1;

const fn build_not() -> ([u128; 9], [u128; 9], [u128; 9]) {
    let mut nr = [0u128; 9];
    let mut nc = [0u128; 9];
    let mut nb = [0u128; 9];
    let mut i = 0;
    while i < 9 {
        nr[i] = !ROW[i];
        nc[i] = !COL[i];
        nb[i] = !BOX[i];
        i += 1;
    }
    (nr, nc, nb)
}
const NOT_ROW: [u128; 9] = build_not().0;
const NOT_COL: [u128; 9] = build_not().1;
const NOT_BOX: [u128; 9] = build_not().2;

/// Mascaras de eliminacion locked: CLAIM_ROW[r*9+bx] = BOX[bx] sin ROW[r], etc.
const fn build_elim() -> ([u128; 81], [u128; 81], [u128; 81], [u128; 81]) {
    let mut cr = [0u128; 81];
    let mut cc = [0u128; 81];
    let mut pr = [0u128; 81];
    let mut pc = [0u128; 81];
    let mut i = 0usize;
    while i < 9 {
        let mut j = 0usize;
        while j < 9 {
            cr[i * 9 + j] = BOX[j] & !ROW[i];
            cc[i * 9 + j] = BOX[j] & !COL[i];
            pr[i * 9 + j] = ROW[j] & !BOX[i];
            pc[i * 9 + j] = COL[j] & !BOX[i];
            j += 1;
        }
        i += 1;
    }
    (cr, cc, pr, pc)
}
const CLAIM_ROW: [u128; 81] = build_elim().0;
const CLAIM_COL: [u128; 81] = build_elim().1;
const POINT_ROW: [u128; 81] = build_elim().2;
const POINT_COL: [u128; 81] = build_elim().3;

/// UNIT_CELLS[i][k] = k-esima celda de la unidad i.
const fn build_unit_cells() -> [[u8; 9]; 27] {
    let mut cells = [[0u8; 9]; 27];
    let mut i = 0usize;
    while i < 27 {
        let mut k = 0usize;
        let mut c = 0usize;
        while c < 81 {
            if UNIT[i] & (1u128 << c) != 0 {
                cells[i][k] = c as u8;
                k += 1;
            }
            c += 1;
        }
        i += 1;
    }
    cells
}
const UNIT_CELLS: [[u8; 9]; 27] = build_unit_cells();
const fn build_box_pos() -> [u8; 81] {
    let mut p = [0u8; 81];
    let mut c = 0usize;
    while c < 81 {
        p[c] = (((c / 9) % 3) * 3 + (c % 9) % 3) as u8;
        c += 1;
    }
    p
}
const BOX_POS: [u8; 81] = build_box_pos();

#[derive(Clone, Copy)]
struct State {
    b: [u128; 9],
    u: u128,
    dirty: [u32; 9],
    dirty_all: u32, // unidades sucias para todos los digitos
    solved_units: [u32; 9], // unidades donde cada digito ya esta colocado
    pairs_dirty: u32, // unidades donde cambio la matriz de candidatos (pairs)
}

#[derive(Clone, Copy)]
struct Cfg {
    hidden: bool,
    locked_depth: i32,
    locked_kind: u8,
    pairs_depth: i32,
    pairs_kind: u8,
    pairs_iters: u32,
    branch: u8,
    dorder: u8,
    dirty: bool,
}

/// Marca sucias las unidades que intersectan `cells` para el digito d.
#[inline(always)]
fn mark_cells(st: &mut State, locked_dirty: &mut [u32; 9], d: usize, mut cells: u128) {
    let mut m = 0u32;
    while cells != 0 {
        let c = cells.trailing_zeros() as usize;
        cells &= cells - 1;
        m |= UNITS_OF[c];
    }
    st.dirty[d] |= m;
    locked_dirty[d] |= m;
    st.pairs_dirty |= m;
}

#[inline(always)]
fn assign(
    st: &mut State,
    c: usize,
    d: usize,
    cfg: &Cfg,
    locked_dirty: &mut [u32; 9],
    locked_all: &mut u32,
    depth: i32,
) -> bool {
    let bit = 1u128 << c;
    if st.u & bit == 0 {
        return st.b[d] & bit != 0; // ya resuelta: ok solo si mismo digito
    }
    if st.b[d] & bit == 0 {
        return false;
    }
    st.u &= !bit;
    let nbit = !bit;
    for dd in 0..9 {
        st.b[dd] &= nbit;
    }
    st.b[d] |= bit; // bit resuelto se queda en B[d]
    st.b[d] &= !PEER[c];
    st.solved_units[d] |= UNITS_OF[c];
    if cfg.dirty {
        // B[d] cambia en peers+c (AFFECTED); B[d2!=d] solo en c (UNITS_OF),
        // que se marca para todos via dirty_all / locked_all.
        st.dirty_all |= UNITS_OF[c];
        st.dirty[d] |= AFFECTED[c];
        if depth <= cfg.locked_depth {
            *locked_all |= UNITS_OF[c];
            locked_dirty[d] |= AFFECTED[c];
        }
        if depth <= cfg.pairs_depth {
            st.pairs_dirty |= AFFECTED[c];
        }
    }
    true
}

/// Locked candidates: pointing (caja -> linea) y claiming (linea -> caja),
/// solo sobre unidades sucias para cada digito. true si elimino algo.
#[inline]
fn locked(st: &mut State, cfg: &Cfg, locked_dirty: &mut [u32; 9], locked_all: &mut u32) -> bool {
    let mut changed = false;
    let u = st.u;
    let all = *locked_all;
    *locked_all = 0;
    for d in 0..9 {
        let mut mask = if cfg.dirty {
            let m = all | locked_dirty[d];
            locked_dirty[d] = 0;
            m
        } else {
            ALL_UNITS
        } & !st.solved_units[d]
            & match cfg.locked_kind {
                1 => 0x7fc0000,
                2 => 0x3ffff,
                _ => ALL_UNITS,
            };
        let mut bd = st.b[d];
        let mut bdu = bd & u;
        while mask != 0 {
            let i = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            if i < 9 {
                // Claiming fila -> caja
                let r = i;
                let m = bdu & UNIT[r];
                if m == 0 || m.count_ones() > 3 {
                    continue;
                }
                let bx = BOX_OF[m.trailing_zeros() as usize] as usize;
                if m & NOT_BOX[bx] == 0 {
                    let elim = CLAIM_ROW[r * 9 + bx] & u & bd;
                    if elim != 0 {
                        bd &= !elim;
                        bdu = bd & u;
                        changed = true;
                        if cfg.dirty {
                            st.b[d] = bd;
                            mark_cells(st, locked_dirty, d, elim);
                        }
                    }
                }
            } else if i < 18 {
                // Claiming columna -> caja
                let k = i - 9;
                let m = bdu & UNIT[9 + k];
                if m == 0 || m.count_ones() > 3 {
                    continue;
                }
                let bx = BOX_OF[m.trailing_zeros() as usize] as usize;
                if m & NOT_BOX[bx] == 0 {
                    let elim = CLAIM_COL[k * 9 + bx] & u & bd;
                    if elim != 0 {
                        bd &= !elim;
                        bdu = bd & u;
                        changed = true;
                        if cfg.dirty {
                            st.b[d] = bd;
                            mark_cells(st, locked_dirty, d, elim);
                        }
                    }
                }
            } else {
                // Pointing caja -> fila/columna
                let bx = i - 18;
                let m = bdu & UNIT[18 + bx];
                if m == 0 || m.count_ones() > 3 {
                    continue;
                }
                let c = m.trailing_zeros() as usize;
                let r = ROW_OF[c] as usize;
                if m & NOT_ROW[r] == 0 {
                    let elim = POINT_ROW[bx * 9 + r] & u & bd;
                    if elim != 0 {
                        bd &= !elim;
                        bdu = bd & u;
                        changed = true;
                        if cfg.dirty {
                            st.b[d] = bd;
                            mark_cells(st, locked_dirty, d, elim);
                        }
                    }
                }
                let k = COL_OF[c] as usize;
                if m & NOT_COL[k] == 0 {
                    let elim = POINT_COL[bx * 9 + k] & u & bd;
                    if elim != 0 {
                        bd &= !elim;
                        bdu = bd & u;
                        changed = true;
                        if cfg.dirty {
                            st.b[d] = bd;
                            mark_cells(st, locked_dirty, d, elim);
                        }
                    }
                }
            }
        }
        st.b[d] = bd;
    }
    changed
}

/// Naked pairs (via lista de celdas exactly-2) + hidden pairs
/// (via tableros por pareja de digitos).
#[inline]
fn pairs(st: &mut State, cfg: &Cfg, locked_dirty: &mut [u32; 9]) -> bool {
    let mut changed = false;
    let u = st.u;
    let unit_mask = if cfg.dirty {
        let m = st.pairs_dirty;
        st.pairs_dirty = 0;
        m
    } else {
        ALL_UNITS
    };
    if unit_mask == 0 {
        return false;
    }
    let mut unit_u = [0u128; 27];
    let mut mm = unit_mask;
    while mm != 0 {
        let i = mm.trailing_zeros() as usize;
        mm &= mm - 1;
        unit_u[i] = UNIT[i] & u;
    }
    if cfg.pairs_kind & 1 != 0 {
        let (mut once, mut twice, mut thrice) = (0u128, 0u128, 0u128);
        for d in 0..9 {
            let m = st.b[d] & u;
            thrice |= twice & m;
            twice |= once & m;
            once |= m;
        }
        let mut e2 = twice & !thrice;
        let mut cells = [(0u8, 0u16); 81];
        let mut nc = 0usize;
        while e2 != 0 {
            let c = e2.trailing_zeros() as usize;
            e2 &= e2 - 1;
            let bit = 1u128 << c;
            let mut mask = 0u16;
            for d in 0..9 {
                if st.b[d] & bit != 0 {
                    mask |= 1u16 << d;
                }
            }
            cells[nc] = (c as u8, mask);
            nc += 1;
        }
        for i in 0..nc {
            for j in (i + 1)..nc {
                if cells[i].1 != cells[j].1 {
                    continue;
                }
                let (ci, cj) = (cells[i].0 as usize, cells[j].0 as usize);
                let mut shared = UNITS_OF[ci] & UNITS_OF[cj] & unit_mask;
                if shared == 0 {
                    continue;
                }
                let pair_bits = (1u128 << ci) | (1u128 << cj);
                while shared != 0 {
                    let unit = shared.trailing_zeros() as usize;
                    shared &= shared - 1;
                    let elim_mask = unit_u[unit] & !pair_bits;
                    let mut dm = cells[i].1;
                    while dm != 0 {
                        let d = dm.trailing_zeros() as usize;
                        dm &= dm - 1;
                        let elim = st.b[d] & elim_mask;
                        if elim != 0 {
                            st.b[d] &= !elim;
                            changed = true;
                            if cfg.dirty {
                                mark_cells(st, locked_dirty, d, elim);
                            }
                        }
                    }
                }
            }
        }
    }
    if cfg.pairs_kind & 2 != 0 {
        // pos[unidad][digito]: mascara de 9 bits con posiciones candidatas.
        // Se construye iterando los candidatos de cada digito una vez y
        // marcando sus 3 unidades.
        let mut pos = [[0u16; 9]; 27];
        for d in 0..9 {
            let mut m = st.b[d] & u;
            while m != 0 {
                let c = m.trailing_zeros() as usize;
                m &= m - 1;
                pos[ROW_OF[c] as usize][d] |= 1u16 << COL_OF[c];
                pos[9 + COL_OF[c] as usize][d] |= 1u16 << ROW_OF[c];
                pos[18 + BOX_OF[c] as usize][d] |= 1u16 << BOX_POS[c];
            }
        }
        let mut units = unit_mask;
        while units != 0 {
            let i = units.trailing_zeros() as usize;
            units &= units - 1;
            // Solo digitos con 1-2 posiciones pueden formar hidden pair
            let mut cand = [0usize; 9];
            let mut ncd = 0usize;
            for d in 0..9 {
                let p = pos[i][d];
                if p != 0 && p.count_ones() <= 2 {
                    cand[ncd] = d;
                    ncd += 1;
                }
            }
            for a in 0..ncd {
                for b in (a + 1)..ncd {
                    let (d1, d2) = (cand[a], cand[b]);
                    let uni = pos[i][d1] | pos[i][d2];
                    if uni.count_ones() != 2 {
                        continue;
                    }
                    let mut pair_bits = 0u128;
                    let mut uu = uni;
                    while uu != 0 {
                        let k = uu.trailing_zeros() as usize;
                        uu &= uu - 1;
                        pair_bits |= 1u128 << UNIT_CELLS[i][k];
                    }
                    for d3 in 0..9 {
                        if d3 != d1 && d3 != d2 {
                            let elim = st.b[d3] & pair_bits;
                            if elim != 0 {
                                st.b[d3] &= !elim;
                                changed = true;
                                if cfg.dirty {
                                    mark_cells(st, locked_dirty, d3, elim);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    changed
}

/// Propaga hasta punto fijo. false = contradiccion.
#[inline]
fn propagate(st: &mut State, cfg: &Cfg, depth: i32) -> bool {
    // Unidades donde B[d] cambio desde el ultimo escaneo locked; al entrar
    // coincide con st.dirty (el padre dejo ambos a cero y la asignacion de
    // rama marco st.dirty).
    let mut locked_dirty = st.dirty;
    let mut locked_all = st.dirty_all;
    let mut pairs_scans = 0u32;
    loop {
        // Naked singles + celda vacia
        let (mut once, mut twice) = (0u128, 0u128);
        for d in 0..9 {
            let m = st.b[d] & st.u;
            twice |= once & m;
            once |= m;
        }
        if st.u & !once != 0 {
            return false;
        }
        let singles = st.u & once & !twice;
        if singles != 0 {
            // Por digito: singles & B[d] son las celdas a asignar con d.
            // Si una asignacion anterior del lote elimino el candidato,
            // assign devuelve false (contradiccion), salvo que la celda ya
            // este resuelta con el mismo digito.
            for d in 0..9 {
                let mut s = singles & st.b[d];
                while s != 0 {
                    let c = s.trailing_zeros() as usize;
                    s &= s - 1;
                    if !assign(st, c, d, cfg, &mut locked_dirty, &mut locked_all, depth) {
                        return false;
                    }
                }
            }
            continue;
        }
        if st.u == 0 {
            return true;
        }
        // Hidden singles + digito sin sitio en una unidad (solo sucios)
        if cfg.hidden {
            let mut found = [(0u8, 0u8); 81];
            let mut nf = 0usize;
            let all = st.dirty_all;
            st.dirty_all = 0;
            for d in 0..9 {
                let mut mask = if cfg.dirty {
                    let m = all | st.dirty[d];
                    st.dirty[d] = 0;
                    m
                } else {
                    ALL_UNITS
                } & !st.solved_units[d];
                let bd = st.b[d];
                let bdu = bd & st.u;
                while mask != 0 {
                    let i = mask.trailing_zeros() as usize;
                    mask &= mask - 1;
                    let m = bdu & UNIT[i];
                    if m == 0 {
                        if bd & UNIT[i] == 0 {
                            return false; // digito imposible en la unidad
                        }
                    } else if m & (m - 1) == 0 {
                        found[nf] = (m.trailing_zeros() as u8, d as u8);
                        nf += 1;
                    }
                }
            }
            if nf > 0 {
                for j in 0..nf {
                    let (c, d) = found[j];
                    if !assign(st, c as usize, d as usize, cfg, &mut locked_dirty, &mut locked_all, depth) {
                        return false;
                    }
                }
                continue;
            }
        }
        // Locked candidates
        if depth <= cfg.locked_depth && locked(st, cfg, &mut locked_dirty, &mut locked_all) {
            continue;
        }
        if !cfg.hidden {
            st.dirty = [0; 9];
            st.dirty_all = 0;
        }
        // Pairs
        if depth <= cfg.pairs_depth && pairs_scans < cfg.pairs_iters {
            pairs_scans += 1;
            if pairs(st, cfg, &mut locked_dirty) {
                continue;
            }
        }
        return true;
    }
}

fn solve(mut st: State, cfg: &Cfg, depth: i32, guesses: &mut u64) -> Option<State> {
    if !propagate(&mut st, cfg, depth) {
        return None;
    }
    if st.u == 0 {
        return Some(st);
    }
    // Eleccion de celda: exactly-2, si no exactly-3, si no menor cardinalidad
    let (mut once, mut twice, mut thrice, mut four) = (0u128, 0u128, 0u128, 0u128);
    for d in 0..9 {
        let m = st.b[d] & st.u;
        four |= thrice & m;
        thrice |= twice & m;
        twice |= once & m;
        once |= m;
    }
    let e2 = st.u & twice & !thrice;
    let e3 = st.u & thrice & !four;
    let cand = if e2 != 0 {
        e2
    } else if e3 != 0 {
        e3
    } else {
        st.u
    };
    let cell: usize = match cfg.branch {
        1 => 127 - cand.leading_zeros() as usize,
        6 => {
            // Max grado; desempate por suma de candidatos en peers
            let mut best_deg = -1i64;
            let mut ties = [0usize; 81];
            let mut nt = 0usize;
            let mut m = cand;
            while m != 0 {
                let c = m.trailing_zeros() as usize;
                m &= m - 1;
                let deg = (PEER[c] & st.u).count_ones() as i64;
                if deg > best_deg {
                    best_deg = deg;
                    ties[0] = c;
                    nt = 1;
                } else if deg == best_deg {
                    ties[nt] = c;
                    nt += 1;
                }
            }
            let mut best = ties[0];
            let mut best_s = -1i64;
            for t in 0..nt {
                let c = ties[t];
                let bit = 1u128 << c;
                let mut sum = 0i64;
                for d in 0..9 {
                    if st.b[d] & bit != 0 {
                        sum += (st.b[d] & PEER[c] & st.u).count_ones() as i64;
                    }
                }
                if sum > best_s {
                    best_s = sum;
                    best = c;
                }
            }
            best
        }
        2 | 3 | 4 | 5 | 7 => {
            let mut best = usize::MAX;
            let mut best_score: i64 = if cfg.branch == 4 { i64::MAX } else { -1 };
            let mut m = cand;
            while m != 0 {
                let c = m.trailing_zeros() as usize;
                m &= m - 1;
                let degree = (PEER[c] & st.u).count_ones() as i64;
                let score: i64 = if cfg.branch == 2 || cfg.branch == 7 {
                    degree
                } else {
                    let bit = 1u128 << c;
                    let mut s = 0i64;
                    for d in 0..9 {
                        if st.b[d] & bit != 0 {
                            s += (st.b[d] & PEER[c] & st.u).count_ones() as i64;
                        }
                    }
                    if cfg.branch == 5 {
                        degree * 32 + s
                    } else {
                        s
                    }
                };
                let better = if cfg.branch == 4 {
                    score < best_score
                } else if cfg.branch == 7 {
                    score >= best_score
                } else {
                    score > best_score
                };
                if better {
                    best_score = score;
                    best = c;
                }
            }
            best
        }
        _ => {
            if e2 == 0 && e3 == 0 {
                let mut best = usize::MAX;
                let mut best_n = 10u32;
                let mut m = st.u;
                while m != 0 {
                    let c = m.trailing_zeros() as usize;
                    m &= m - 1;
                    let bit = 1u128 << c;
                    let mut n = 0u32;
                    for d in 0..9 {
                        if st.b[d] & bit != 0 {
                            n += 1;
                        }
                    }
                    if n < best_n {
                        best_n = n;
                        best = c;
                    }
                }
                best
            } else {
                cand.trailing_zeros() as usize
            }
        }
    };
    let bit = 1u128 << cell;
    let mut digits = [0usize; 9];
    let mut nd = 0usize;
    for d in 0..9 {
        if st.b[d] & bit != 0 {
            digits[nd] = d;
            nd += 1;
        }
    }
    if cfg.dorder != 0 && nd > 1 {
        let mut score = [0u32; 9];
        for i in 0..nd {
            score[i] = if cfg.dorder >= 3 {
                (st.b[digits[i]] & st.u).count_ones()
            } else {
                (st.b[digits[i]] & PEER[cell] & st.u).count_ones()
            };
        }
        for i in 1..nd {
            let (mut j, dv, sv) = (i, digits[i], score[i]);
            while j > 0
                && (((cfg.dorder == 1 || cfg.dorder == 3) && score[j - 1] < sv)
                    || ((cfg.dorder == 2 || cfg.dorder == 4) && score[j - 1] > sv))
            {
                digits[j] = digits[j - 1];
                score[j] = score[j - 1];
                j -= 1;
            }
            digits[j] = dv;
            score[j] = sv;
        }
    }
    for i in 0..nd {
        *guesses += 1;
        let mut child = st;
        let mut dummy = [0u32; 9];
        let mut dummy_all = 0u32;
        if assign(&mut child, cell, digits[i], cfg, &mut dummy, &mut dummy_all, depth + 1) {
            if let Some(sol) = solve(child, cfg, depth + 1, guesses) {
                return Some(sol);
            }
        }
    }
    None
}

fn solve_puzzle(p: &[u8; 81], cfg: &Cfg, guesses: &mut u64) -> Option<State> {
    let mut st = State {
        b: [ALL; 9],
        u: ALL,
        dirty: [ALL_UNITS; 9],
        dirty_all: ALL_UNITS,
        solved_units: [0; 9],
        pairs_dirty: ALL_UNITS,
    };
    let mut dummy = [0u32; 9];
    let mut dummy_all = 0u32;
    for c in 0..81 {
        let v = p[c];
        if v >= b'1' && v <= b'9' {
            if !assign(&mut st, c, (v - b'1') as usize, cfg, &mut dummy, &mut dummy_all, 0) {
                return None;
            }
        }
    }
    solve(st, cfg, 0, guesses)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut reps: u64 = 1;
    let mut print = false;
    let mut cfg = Cfg {
        hidden: true,
        locked_depth: 1,
        locked_kind: 1,
        pairs_depth: 0,
        pairs_kind: 1,
        pairs_iters: 999,
        branch: 2,
        dorder: 0,
        dirty: true,
    };
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "-r" {
            i += 1;
            reps = args.get(i).and_then(|s| s.parse().ok()).unwrap_or(1);
        } else if let Some(v) = a.strip_prefix("-r") {
            reps = v.parse().unwrap_or(1);
        } else if a == "--print" {
            print = true;
        } else if let Some(v) = a.strip_prefix("--hidden=") {
            cfg.hidden = v != "0";
        } else if let Some(v) = a.strip_prefix("--locked=") {
            cfg.locked_depth = v.parse().unwrap_or(999);
        } else if let Some(v) = a.strip_prefix("--lockedkind=") {
            cfg.locked_kind = v.parse().unwrap_or(3);
        } else if let Some(v) = a.strip_prefix("--pairs=") {
            cfg.pairs_depth = v.parse().unwrap_or(0);
        } else if let Some(v) = a.strip_prefix("--pairskind=") {
            cfg.pairs_kind = v.parse().unwrap_or(3);
        } else if let Some(v) = a.strip_prefix("--pairsiters=") {
            cfg.pairs_iters = v.parse().unwrap_or(999);
        } else if let Some(v) = a.strip_prefix("--branch=") {
            cfg.branch = v.parse().unwrap_or(2);
        } else if let Some(v) = a.strip_prefix("--dorder=") {
            cfg.dorder = v.parse().unwrap_or(0);
        } else if let Some(v) = a.strip_prefix("--dirty=") {
            cfg.dirty = v != "0";
        }
        i += 1;
    }

    let mut input = String::new();
    io::stdin().read_to_string(&mut input).unwrap();
    let mut puzzles: Vec<[u8; 81]> = Vec::new();
    for line in input.lines() {
        let line = line.trim();
        if line.len() < 81 || line.starts_with('#') {
            continue;
        }
        let bytes = line.as_bytes();
        let mut p = [b'.'; 81];
        p.copy_from_slice(&bytes[..81]);
        puzzles.push(p);
    }

    let stdout = io::stdout();
    let mut out = BufWriter::new(stdout.lock());
    let t0 = Instant::now();
    let mut solved: u64 = 0;
    let mut guesses: u64 = 0;
    for _ in 0..reps {
        for p in &puzzles {
            if let Some(sol) = solve_puzzle(p, &cfg, &mut guesses) {
                solved += 1;
                if print {
                    let mut s = [b'0'; 81];
                    for c in 0..81 {
                        let bit = 1u128 << c;
                        for d in 0..9 {
                            if sol.b[d] & bit != 0 {
                                s[c] = b'1' + d as u8;
                                break;
                            }
                        }
                    }
                    out.write_all(&s).unwrap();
                    out.write_all(b"\n").unwrap();
                }
            } else if print {
                out.write_all(b"NO SOLUTION\n").unwrap();
            }
        }
    }
    out.flush().unwrap();
    let secs = t0.elapsed().as_secs_f64();
    let total = puzzles.len() as u64 * reps;
    eprintln!(
        "puzzles={} solved={} guesses={} time={:.3}s rate={:.0}/s us_per={:.2} guesses_per={:.1}",
        total,
        solved,
        guesses,
        secs,
        total as f64 / secs,
        secs * 1e6 / total as f64,
        guesses as f64 / total as f64
    );
}

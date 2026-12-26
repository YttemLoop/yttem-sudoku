// Prototipo C (fase 8): hibrido inferencia fuerte barata en raiz + nucleo
// de busqueda reescrito para nodos baratos.
//
// Raiz por defecto: locked candidates (pointing+claiming por OR de
// segmentos) + hidden pairs, derivados en lote desde una foto de cand
// con pos local por unidad solo para digitos con 2/3 casas, aplicados
// en lote y propagados con el nucleo; rondas siguientes solo miran
// unidades donde alguna mascara cambio. Presets --root
// none|locked|hpair|triples|xwing y toggles --no-*/--ntriple/--htriple
// para A/B (naked pairs/triples y X-wing no pagan por defecto).
// Nucleo: cand [u16;81] + mascara de celdas bivaluadas [u64;2] +
// unidades sucias u32; cola de singles sin inicializar (MaybeUninit),
// sin atomicos en el camino caliente, hidden singles sucios integrados
// en la misma cola, MRV/grado exacto de peers bivaluados por popcount
// de interseccion con mascara de peers SIN cota de profundidad ni de
// resueltas (la cota del campeon era por el coste del escaneo de
// contadores; con popcount el grado es barato y baja mucho los
// guesses), bonus dom/wdeg y last-conflict como el campeon fase 7.
// Experimentos tras flag: --strong-depth N --strong-dirty (inferencia
// fuerte en nodos someros solo en unidades cambiadas), --value mcv,
// --deg-nobiv, --nobiv, --wsum-cache, puertas --strong-min-*.
// Diagnostico: --bench-root (solo parse+raiz), --bench-solve (solo
// busqueda desde raices preparseadas).
use std::io::Read;
use std::mem::MaybeUninit;
use std::time::Instant;

const FULL: u16 = 0x1FF;

const fn build_peers() -> [[u8; 20]; 81] {
    let mut peers = [[0u8; 20]; 81];
    let mut i = 0;
    while i < 81 {
        let r = i / 9; let c = i % 9;
        let mut n = 0; let mut j = 0;
        while j < 81 {
            if j != i {
                let r2 = j / 9; let c2 = j % 9;
                if r == r2 || c == c2 || (r / 3 == r2 / 3 && c / 3 == c2 / 3) {
                    peers[i][n] = j as u8; n += 1;
                }
            }
            j += 1;
        }
        i += 1;
    }
    peers
}
const PEERS: [[u8; 20]; 81] = build_peers();

// Mascara de peers por celda (81 bits): grado bivaluado exacto =
// popcount(biv & PEER_MASK[celda]), sin contadores por unidad.
const fn build_peer_mask() -> [[u64; 2]; 81] {
    let peers = build_peers();
    let mut m = [[0u64; 2]; 81];
    let mut i = 0;
    while i < 81 {
        let mut k = 0;
        while k < 20 {
            let p = peers[i][k] as usize;
            m[i][p >> 6] |= 1u64 << (p & 63);
            k += 1;
        }
        i += 1;
    }
    m
}
const PEER_MASK: [[u64; 2]; 81] = build_peer_mask();

const fn build_units() -> [[u8; 9]; 27] {
    let mut u = [[0u8; 9]; 27];
    let mut k = 0;
    while k < 9 {
        let mut j = 0; while j < 9 { u[k][j] = (k * 9 + j) as u8; j += 1; }
        k += 1;
    }
    while k < 18 {
        let c = k - 9; let mut j = 0;
        while j < 9 { u[k][j] = (j * 9 + c) as u8; j += 1; }
        k += 1;
    }
    while k < 27 {
        let b = k - 18; let br = (b / 3) * 3; let bc = (b % 3) * 3;
        let mut j = 0;
        while j < 9 { u[k][j] = ((br + j / 3) * 9 + bc + j % 3) as u8; j += 1; }
        k += 1;
    }
    u
}
const UNITS: [[u8; 9]; 27] = build_units();

const fn build_cell_units() -> [[u8; 3]; 81] {
    let mut u = [[0u8; 3]; 81];
    let mut i = 0;
    while i < 81 { u[i] = [(i / 9) as u8, (9 + i % 9) as u8, (18 + (i / 27) * 3 + (i % 9) / 3) as u8]; i += 1; }
    u
}
const CELL_UNITS: [[u8; 3]; 81] = build_cell_units();


const fn build_cell_unit_mask() -> [u32; 81] {
    let mut m = [0u32; 81];
    let mut i = 0;
    while i < 81 {
        let r = i / 9; let c = i % 9;
        m[i] = (1u32 << r) | (1u32 << (9 + c)) | (1u32 << (18 + (r / 3) * 3 + c / 3));
        i += 1;
    }
    m
}
const CELL_UNIT_MASK: [u32; 81] = build_cell_unit_mask();

// Mascara de unidades de cada peer, en el mismo orden que PEERS:
// lectura secuencial en el bucle de peers en vez de gather por celda.
const fn build_peer_umask() -> [[u32; 20]; 81] {
    let peers = build_peers();
    let masks = build_cell_unit_mask();
    let mut m = [[0u32; 20]; 81];
    let mut i = 0;
    while i < 81 {
        let mut k = 0;
        while k < 20 {
            m[i][k] = masks[peers[i][k] as usize];
            k += 1;
        }
        i += 1;
    }
    m
}
const PEER_UMASK: [[u32; 20]; 81] = build_peer_umask();

// r | c<<5 | box<<10 | row_triad<<15 | col_triad<<20  (todo < 32)
const fn build_cell_pack() -> [u32; 81] {
    let mut m = [0u32; 81];
    let mut i = 0;
    while i < 81 {
        let r = i / 9; let c = i % 9;
        let b = (r / 3) * 3 + c / 3;
        let rt = r * 3 + c / 3;
        let ct = c * 3 + r / 3;
        m[i] = (r | c << 5 | b << 10 | rt << 15 | ct << 20) as u32;
        i += 1;
    }
    m
}
const CELL_PACK: [u32; 81] = build_cell_pack();

#[derive(Clone, Copy)]
struct Cfg {
    root_level: u8,    // preset: 0 none, 1 locked+npair, 2 +hpair, 3 +triples, 4 +xwing
    root_rounds: u32,  // 0 = hasta punto fijo
    locked: bool,
    point: bool,
    claim: bool,
    root_stop_elim: u32,
    bump_factor: f32,
    npair: bool,
    hpair: bool,
    ntriple: bool,
    htriple: bool,
    xwing: bool,
    strong_min_solved: u32,
    strong_min_biv: u32,
    strong_depth: i32,
    strong_rounds: u32,
    strong_dirty: bool,
    strong_max_solved: u32, // aplicar inferencia fuerte en hijos con depth<=esto (-1: solo raiz)
    deg_depth: u32,
    deg_solved: u32,
    deg: bool,
    lc: bool,
    wdeg: bool,
    wcoef: f32,
    value: u8, // 0 asc, 1 desc, 2 mcv, 3 lcv
    biv_mrv: bool,
    deg_nobiv: bool,
    wsum_cache: bool,
    lc_bonus: f32,
}
impl Default for Cfg {
    fn default() -> Self {
        Cfg { root_level: 2, root_rounds: 0, locked: true, point: true, claim: true, root_stop_elim: 0, bump_factor: 1.0526316, npair: false, hpair: true, ntriple: false, htriple: false,
              xwing: false, strong_min_solved: 0, strong_min_biv: 0, deg_nobiv: false, wsum_cache: false, lc_bonus: 0.0, strong_depth: -1, strong_rounds: 0, strong_dirty: false, strong_max_solved: 81, deg_depth: 99, deg_solved: 81,
              deg: true, lc: true, wdeg: true, wcoef: 0.006, value: 0, biv_mrv: true }
    }
}

struct Ctx { wunit: [f32; 27], wsum: [f32; 81], lc: i32, bump: f32 }
impl Ctx {
    fn new(cfg: &Cfg) -> Self {
        Ctx { wunit: [1.0; 27], wsum: [cfg.wcoef * 3.0; 81], lc: -1, bump: 1.0 }
    }
    #[inline]
    fn conflict(&mut self, cell: usize, cfg: &Cfg) {
        if cfg.wdeg {
            let u = CELL_UNITS[cell];
            self.wunit[u[0] as usize] += self.bump;
            self.wunit[u[1] as usize] += self.bump;
            self.wunit[u[2] as usize] += self.bump;
            if cfg.wsum_cache {
                let add = cfg.wcoef * self.bump;
                for k in 0..3 {
                    for &c in UNITS[u[k] as usize].iter() {
                        self.wsum[c as usize] += add;
                    }
                }
            }
            self.bump *= cfg.bump_factor;
            if self.bump > 1e30 {
                for w in self.wunit.iter_mut() { *w *= 1e-30; }
                for w in self.wsum.iter_mut() { *w *= 1e-30; }
                self.bump *= 1e-30;
            }
        }
        if cfg.lc { self.lc = cell as i32; }
    }
}

#[derive(Clone, Copy)]
struct State {
    cand: [u16; 81],
    biv: [u64; 2],
    touched: u32,
    solved: u8,
}

type Queue = [MaybeUninit<u8>; 81];
#[inline(always)]
fn qpush(q: &mut Queue, tail: &mut usize, cell: usize) {
    unsafe { *q.get_unchecked_mut(*tail) = MaybeUninit::new(cell as u8); }
    *tail += 1;
}
#[inline(always)]
fn qpop(q: &Queue, head: &mut usize) -> usize {
    let c = unsafe { q.get_unchecked(*head).assume_init() } as usize;
    *head += 1;
    c
}

impl State {
    fn new() -> Self { State { cand: [FULL; 81], biv: [0; 2], touched: 0, solved: 0 } }

    #[inline(always)]
    fn biv_set(&mut self, cell: usize) {
        unsafe { *self.biv.as_mut_ptr().add(cell >> 6) |= 1u64 << (cell & 63); }
    }
    #[inline(always)]
    fn biv_clear(&mut self, cell: usize) {
        unsafe { *self.biv.as_mut_ptr().add(cell >> 6) &= !(1u64 << (cell & 63)); }
    }

    // Nucleo: procesa cola de singles (naked) + hidden singles en unidades
    // sucias, en un solo bucle. Invariante de entrada: las celdas de la cola
    // ya son single en cand y estan contadas en solved; touched marca las
    // unidades donde alguna mascara cambio desde el ultimo escaneo hidden.
    #[inline]
    fn prop_queue<const TRACK: bool>(&mut self, q: &mut Queue, head: &mut usize, tail: &mut usize,
                                     changed_cells: &mut [u64; 2], changed_digits: &mut u16) -> bool {
        let cand = self.cand.as_mut_ptr();
        loop {
            while *head < *tail {
                let c = qpop(q, head);
                let b = unsafe { *cand.add(c) };
                for k in 0..20 {
                    let p = unsafe { *PEERS.get_unchecked(c).get_unchecked(k) } as usize;
                    let m = unsafe { *cand.add(p) };
                    if m & b != 0 {
                        if m == b { return false; }
                        let nm = m & !b;
                        unsafe { *cand.add(p) = nm; }
                        self.touched |= unsafe { *PEER_UMASK.get_unchecked(c).get_unchecked(k) };
                        if TRACK {
                            changed_cells[p >> 6] |= 1u64 << (p & 63);
                            *changed_digits |= b;
                        }
                        let t = nm & (nm - 1);
                        if t == 0 {
                            self.solved += 1;
                            self.biv_clear(p);
                            qpush(q, tail, p);
                        } else if t & (t - 1) == 0 {
                            self.biv_set(p);
                        }
                    }
                }
            }
            if self.touched == 0 { return true; }
            while self.touched != 0 {
                let u = self.touched.trailing_zeros() as usize;
                self.touched &= self.touched - 1;
                let unit = unsafe { UNITS.get_unchecked(u) };
                let mut once: u16 = 0;
                let mut twice: u16 = 0;
                for k in 0..9 {
                    let m = unsafe { *cand.add(*unit.get_unchecked(k) as usize) };
                    twice |= once & m;
                    once |= m;
                }
                if once != FULL { return false; }
                let hidden = once & !twice;
                if hidden != 0 {
                    for k in 0..9 {
                        let c = unsafe { *unit.get_unchecked(k) } as usize;
                        let m = unsafe { *cand.add(c) };
                        let h = m & hidden;
                        if h != 0 && m != h {
                            if h & (h - 1) != 0 { return false; }
                            unsafe { *cand.add(c) = h; }
                            if TRACK {
                                changed_cells[c >> 6] |= 1u64 << (c & 63);
                                *changed_digits |= m & !h;
                            }
                            self.solved += 1;
                            self.biv_clear(c);
                            self.touched |= unsafe { *CELL_UNIT_MASK.get_unchecked(c) };
                            qpush(q, tail, c);
                        }
                    }
                }
            }
        }
    }

    // Asigna celda (no single) a bit y propaga singles. false = contradiccion.
    #[inline]
    fn assign_prop_tracked(&mut self, cell: usize, bit: u16,
                           changed_cells: &mut [u64; 2], changed_digits: &mut u16) -> bool {
        if self.cand[cell] & bit == 0 { return false; }
        changed_cells[cell >> 6] |= 1u64 << (cell & 63);
        *changed_digits |= self.cand[cell] & !bit;
        self.cand[cell] = bit;
        self.solved += 1;
        self.biv_clear(cell);
        self.touched |= CELL_UNIT_MASK[cell];
        let mut q: Queue = [MaybeUninit::uninit(); 81];
        let (mut head, mut tail) = (0usize, 0usize);
        qpush(&mut q, &mut tail, cell);
        self.prop_queue::<true>(&mut q, &mut head, &mut tail, changed_cells, changed_digits)
    }
    #[inline]
    fn assign_prop(&mut self, cell: usize, bit: u16) -> bool {
        if self.cand[cell] & bit == 0 { return false; }
        self.cand[cell] = bit;
        self.solved += 1;
        self.biv_clear(cell);
        self.touched |= CELL_UNIT_MASK[cell];
        let mut q: Queue = [MaybeUninit::uninit(); 81];
        let (mut head, mut tail) = (0usize, 0usize);
        qpush(&mut q, &mut tail, cell);
        let (mut cc, mut cd) = ([0u64; 2], 0u16);
        self.prop_queue::<false>(&mut q, &mut head, &mut tail, &mut cc, &mut cd)
    }
}

// ---------------- Inferencia fuerte en lote ----------------
// Cada ronda deriva TODAS las eliminaciones desde una foto de cand
// (locked por OR de segmentos, naked/hidden pairs y triples con pos
// local por unidad, X-wing con pos de filas/columnas), las acumula en
// una lista, las aplica en lote y propaga singles con el nucleo.
// Las reglas son solidas respecto a cualquier superconjunto de los
// candidatos reales, asi que derivar desde la foto es correcto.
// La siguiente ronda solo mira unidades donde alguna mascara cambio.

static mut STAT_ROUNDS: u64 = 0;
static mut STAT_ELIM_CELLS: u64 = 0;
static mut STAT_DIRTY_UNITS: u64 = 0;

struct Elim {
    mask: [u16; 81],
    cells: [u8; 81],
    n: usize,
}
impl Elim {
    #[inline(always)]
    fn add(&mut self, cell: usize, m: u16) {
        if self.mask[cell] == 0 {
            self.cells[self.n] = cell as u8;
            self.n += 1;
        }
        self.mask[cell] |= m;
    }
    #[inline(always)]
    fn add_checked(&mut self, cand: &[u16; 81], cell: usize, m: u16) {
        if cand[cell] & m != 0 { self.add(cell, m); }
    }
    #[inline(always)]
    fn add_targets(&mut self, unit: &[u8; 9], mut targets: u16, m: u16) {
        while targets != 0 {
            let tb = targets & targets.wrapping_neg();
            targets &= targets - 1;
            self.add(unit[tb.trailing_zeros() as usize] as usize, m);
        }
    }
}

fn strong_propagate(st: &mut State, cfg: &Cfg) -> bool {
    strong_propagate_init(st, cfg, (1 << 27) - 1, FULL, cfg.root_rounds)
}
fn strong_propagate_init(st: &mut State, cfg: &Cfg, init_dirty: u32,
                         init_digit_dirty: u16, rounds_limit: u32) -> bool {
    let level = cfg.root_level;
    if level == 0 || st.solved == 81 || (st.solved as u32) < cfg.strong_min_solved
        || st.biv[0].count_ones() + st.biv[1].count_ones() < cfg.strong_min_biv { return true; }
    let mut rowpos = [[0u16; 9]; 9];
    let mut colpos = [[0u16; 9]; 9];
    let mut dirty: u32 = init_dirty;
    let mut digit_dirty: u16 = init_digit_dirty;
    let mut round = 0u32;
    loop {
        round += 1;
        unsafe { STAT_ROUNDS += 1; STAT_DIRTY_UNITS += dirty.count_ones() as u64; }
        let cand = st.cand;
        let mut elim = Elim { mask: [0; 81], cells: [0; 81], n: 0 };
        // --- Locked candidates por OR de segmentos ---
        // confined[s] = digitos presentes en el segmento s y en ningun
        // otro segmento de la unidad: su casa esta confinada al segmento.
        if cfg.locked {
            // Caja -> linea
            let mut boxes = if cfg.point { (dirty >> 18) & 0x1FF } else { 0 };
            while boxes != 0 {
                let bb = boxes & boxes.wrapping_neg();
                boxes &= boxes - 1;
                let b = bb.trailing_zeros() as usize;
                let br = (b / 3) * 3;
                let bc = (b % 3) * 3;
                let base = br * 9 + bc;
                let seg = [
                    cand[base] | cand[base + 1] | cand[base + 2],
                    cand[base + 9] | cand[base + 10] | cand[base + 11],
                    cand[base + 18] | cand[base + 19] | cand[base + 20],
                ];
                let confined = [
                    seg[0] & !seg[1] & !seg[2],
                    seg[1] & !seg[0] & !seg[2],
                    seg[2] & !seg[0] & !seg[1],
                ];
                for s in 0..3 {
                    if confined[s] != 0 {
                        let r = br + s;
                        for c in 0..9 {
                            if c < bc || c >= bc + 3 {
                                elim.add_checked(&cand, r * 9 + c, confined[s]);
                            }
                        }
                    }
                }
                let segc = [
                    cand[base] | cand[base + 9] | cand[base + 18],
                    cand[base + 1] | cand[base + 10] | cand[base + 19],
                    cand[base + 2] | cand[base + 11] | cand[base + 20],
                ];
                let confinedc = [
                    segc[0] & !segc[1] & !segc[2],
                    segc[1] & !segc[0] & !segc[2],
                    segc[2] & !segc[0] & !segc[1],
                ];
                for t in 0..3 {
                    if confinedc[t] != 0 {
                        let c = bc + t;
                        for r in 0..9 {
                            if r < br || r >= br + 3 {
                                elim.add_checked(&cand, r * 9 + c, confinedc[t]);
                            }
                        }
                    }
                }
            }
            // Fila -> caja
            let mut rows_d = if cfg.claim { dirty & 0x1FF } else { 0 };
            while rows_d != 0 {
                let rb = rows_d & rows_d.wrapping_neg();
                rows_d &= rows_d - 1;
                let r = rb.trailing_zeros() as usize;
                let base = r * 9;
                let seg = [
                    cand[base] | cand[base + 1] | cand[base + 2],
                    cand[base + 3] | cand[base + 4] | cand[base + 5],
                    cand[base + 6] | cand[base + 7] | cand[base + 8],
                ];
                let confined = [
                    seg[0] & !seg[1] & !seg[2],
                    seg[1] & !seg[0] & !seg[2],
                    seg[2] & !seg[0] & !seg[1],
                ];
                let br = (r / 3) * 3;
                for s in 0..3 {
                    if confined[s] != 0 {
                        let bc = s * 3;
                        for rr in br..br + 3 {
                            if rr != r {
                                elim.add_checked(&cand, rr * 9 + bc, confined[s]);
                                elim.add_checked(&cand, rr * 9 + bc + 1, confined[s]);
                                elim.add_checked(&cand, rr * 9 + bc + 2, confined[s]);
                            }
                        }
                    }
                }
            }
            // Columna -> caja
            let mut cols_d = if cfg.claim { (dirty >> 9) & 0x1FF } else { 0 };
            while cols_d != 0 {
                let cb = cols_d & cols_d.wrapping_neg();
                cols_d &= cols_d - 1;
                let c = cb.trailing_zeros() as usize;
                let seg = [
                    cand[c] | cand[c + 9] | cand[c + 18],
                    cand[c + 27] | cand[c + 36] | cand[c + 45],
                    cand[c + 54] | cand[c + 63] | cand[c + 72],
                ];
                let confined = [
                    seg[0] & !seg[1] & !seg[2],
                    seg[1] & !seg[0] & !seg[2],
                    seg[2] & !seg[0] & !seg[1],
                ];
                let bc = (c / 3) * 3;
                for s in 0..3 {
                    if confined[s] != 0 {
                        let br = s * 3;
                        for cc in bc..bc + 3 {
                            if cc != c {
                                elim.add_checked(&cand, br * 9 + cc, confined[s]);
                                elim.add_checked(&cand, (br + 1) * 9 + cc, confined[s]);
                                elim.add_checked(&cand, (br + 2) * 9 + cc, confined[s]);
                            }
                        }
                    }
                }
            }
        }
        // --- Naked/hidden pairs y triples por unidad sucia ---
        let max_pc: u32 = if cfg.ntriple || cfg.htriple { 3 } else { 2 };
        let mut units_d = dirty;
        while units_d != 0 {
            let ub = units_d & units_d.wrapping_neg();
            units_d &= units_d - 1;
            let u = ub.trailing_zeros() as usize;
            let unit = UNITS[u];
            let mut cells_m = [0u16; 9];
            let mut cmask = [0u16; 9];
            let mut cpos = [0u8; 9];
            let mut nk = 0usize;
            // once/twice/thrice/four: digitos con 1/2/3/>=4 casas
            let (mut once, mut twice, mut thrice, mut four) = (0u16, 0u16, 0u16, 0u16);
            for i in 0..9 {
                let m = cand[unit[i] as usize];
                cells_m[i] = m;
                if cfg.npair || cfg.ntriple {
                    let pc = m.count_ones();
                    if pc >= 2 && pc <= max_pc {
                        cmask[nk] = m; cpos[nk] = i as u8; nk += 1;
                    }
                }
                four |= thrice & m;
                thrice |= twice & m;
                twice |= once & m;
                once |= m;
            }
            // Naked pairs/triples: objetivos por escaneo de la unidad
            if cfg.npair || cfg.ntriple {
                for i in 0..nk {
                    for j in (i + 1)..nk {
                        let pair_union = cmask[i] | cmask[j];
                        if cfg.npair && cmask[i] == cmask[j] && cmask[i].count_ones() == 2 {
                            for t in 0..9 {
                                if t as u8 != cpos[i] && t as u8 != cpos[j]
                                    && cells_m[t] & cmask[i] != 0 {
                                    elim.add(unit[t] as usize, cmask[i]);
                                }
                            }
                        }
                        if cfg.ntriple && pair_union.count_ones() <= 3 {
                            for k in (j + 1)..nk {
                                let union = pair_union | cmask[k];
                                if union.count_ones() == 3 {
                                    for t in 0..9 {
                                        if t as u8 != cpos[i] && t as u8 != cpos[j]
                                            && t as u8 != cpos[k]
                                            && cells_m[t] & union != 0 {
                                            elim.add(unit[t] as usize, union);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            // Hidden pairs/triples: pos solo para digitos con 2/3 casas
            if cfg.hpair || cfg.htriple || cfg.xwing {
                let exact2 = twice & !thrice;
                let exact3 = thrice & !four;
                let rel = if cfg.xwing && u < 18 {
                    FULL
                } else {
                    (if cfg.hpair { exact2 } else { 0 })
                        | (if cfg.htriple { exact3 } else { 0 })
                };
                if rel.count_ones() >= 2 {
                    let mut pos = [0u16; 9];
                    for i in 0..9 {
                        let mut mm = cells_m[i] & rel;
                        while mm != 0 {
                            let bit = mm & mm.wrapping_neg();
                            mm &= mm - 1;
                            pos[bit.trailing_zeros() as usize] |= 1u16 << i;
                        }
                    }
                    if cfg.xwing {
                        if u < 9 { rowpos[u] = pos; }
                        else if u < 18 { colpos[u - 9] = pos; }
                    }
                    if cfg.hpair || cfg.htriple {
                        let mut dpos = [0u16; 9];
                        let mut ddig = [0u8; 9];
                        let mut nd = 0usize;
                        let mut rr = (if cfg.hpair { exact2 } else { 0 })
                            | (if cfg.htriple { exact3 } else { 0 });
                        while rr != 0 {
                            let bit = rr & rr.wrapping_neg();
                            rr &= rr - 1;
                            let d = bit.trailing_zeros() as usize;
                            dpos[nd] = pos[d];
                            ddig[nd] = d as u8;
                            nd += 1;
                        }
                        for i in 0..nd {
                            for j in (i + 1)..nd {
                                let pair_cells = dpos[i] | dpos[j];
                                if cfg.hpair && dpos[i] == dpos[j]
                                    && dpos[i].count_ones() == 2 {
                                    let keep = (1u16 << ddig[i]) | (1u16 << ddig[j]);
                                    elim.add_targets(&unit, dpos[i], FULL & !keep);
                                }
                                if cfg.htriple && pair_cells.count_ones() <= 3 {
                                    for k in (j + 1)..nd {
                                        let union_cells = pair_cells | dpos[k];
                                        if union_cells.count_ones() == 3 {
                                            let keep = (1u16 << ddig[i])
                                                | (1u16 << ddig[j]) | (1u16 << ddig[k]);
                                            elim.add_targets(&unit, union_cells, FULL & !keep);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        // --- X-wing (digitos que perdieron alguna casa) ---
        if cfg.xwing {
            let mut ddg = digit_dirty;
            while ddg != 0 {
                let bit = ddg & ddg.wrapping_neg();
                ddg &= ddg - 1;
                let d = bit.trailing_zeros() as usize;
                let mut rows = [0u8; 9];
                let mut rmask = [0u16; 9];
                let mut nr = 0usize;
                for r in 0..9 {
                    let p = rowpos[r][d];
                    if p.count_ones() == 2 { rows[nr] = r as u8; rmask[nr] = p; nr += 1; }
                }
                for i in 0..nr {
                    for j in (i + 1)..nr {
                        if rmask[i] == rmask[j] {
                            let keep_rows = (1u16 << rows[i]) | (1u16 << rows[j]);
                            let mut cols = rmask[i];
                            while cols != 0 {
                                let tb = cols & cols.wrapping_neg();
                                cols &= cols - 1;
                                let c = tb.trailing_zeros() as usize;
                                let targets = colpos[c][d] & !keep_rows;
                                elim.add_targets(&UNITS[9 + c], targets, bit);
                            }
                        }
                    }
                }
                let mut cols_a = [0u8; 9];
                let mut cmask2 = [0u16; 9];
                let mut nc = 0usize;
                for c in 0..9 {
                    let p = colpos[c][d];
                    if p.count_ones() == 2 { cols_a[nc] = c as u8; cmask2[nc] = p; nc += 1; }
                }
                for i in 0..nc {
                    for j in (i + 1)..nc {
                        if cmask2[i] == cmask2[j] {
                            let keep_cols = (1u16 << cols_a[i]) | (1u16 << cols_a[j]);
                            let mut rows2 = cmask2[i];
                            while rows2 != 0 {
                                let tb = rows2 & rows2.wrapping_neg();
                                rows2 &= rows2 - 1;
                                let r = tb.trailing_zeros() as usize;
                                let targets = rowpos[r][d] & !keep_cols;
                                elim.add_targets(&UNITS[r], targets, bit);
                            }
                        }
                    }
                }
            }
        }
        // --- Aplicar en lote + singles ---
        unsafe { STAT_ELIM_CELLS += elim.n as u64; }
        let mut q: Queue = [MaybeUninit::uninit(); 81];
        let (mut head, mut tail) = (0usize, 0usize);
        let mut changed_cells = [0u64; 2];
        let mut changed_digits: u16 = 0;
        for idx in 0..elim.n {
            let c = elim.cells[idx] as usize;
            let e = elim.mask[c] & st.cand[c];
            if e == 0 { continue; }
            let nm = st.cand[c] & !elim.mask[c];
            if nm == 0 { return false; }
            let was_single = st.cand[c] & (st.cand[c] - 1) == 0;
            st.cand[c] = nm;
            st.touched |= CELL_UNIT_MASK[c];
            changed_cells[c >> 6] |= 1u64 << (c & 63);
            changed_digits |= e;
            let t = nm & (nm - 1);
            if t == 0 {
                if !was_single {
                    st.solved += 1;
                    st.biv_clear(c);
                    qpush(&mut q, &mut tail, c);
                }
            } else if t & (t - 1) == 0 {
                st.biv_set(c);
            }
        }
        if !st.prop_queue::<true>(&mut q, &mut head, &mut tail,
                                  &mut changed_cells, &mut changed_digits) {
            return false;
        }
        if st.solved == 81 { return true; }
        if changed_cells == [0, 0] { return true; }
        if cfg.root_stop_elim > 0 && round == 1
            && changed_cells[0].count_ones() + changed_cells[1].count_ones() < cfg.root_stop_elim {
            return true;
        }
        if rounds_limit > 0 && round >= rounds_limit { return true; }
        dirty = 0;
        for w in 0..2 {
            let mut word = changed_cells[w];
            while word != 0 {
                let b = word & word.wrapping_neg();
                word &= word - 1;
                dirty |= CELL_UNIT_MASK[w * 64 + b.trailing_zeros() as usize];
            }
        }
        digit_dirty = changed_digits;
    }
}

// ---------------- Busqueda ----------------

#[inline]
fn select(st: &State, depth: u32, ctx: &Ctx, cfg: &Cfg) -> (usize, u16) {
    if cfg.lc && cfg.lc_bonus == 0.0 && ctx.lc >= 0 {
        let c = ctx.lc as usize;
        let m = st.cand[c];
        let t = m & (m - 1);
        if t != 0 && t & (t - 1) == 0 { return (c, m); }
    }
    if cfg.deg && depth < cfg.deg_depth && (st.solved as u32) < cfg.deg_solved {
        // Grado exacto de peers bivaluados por popcount de interseccion
        // con la mascara de peers; bonus dom/wdeg como el campeon.
        let (biv0, biv1) = if cfg.biv_mrv {
            (st.biv[0], st.biv[1])
        } else {
            let (mut b0, mut b1) = (0u64, 0u64);
            for i in 0..81 {
                let m = st.cand[i];
                let t = m & (m - 1);
                if t != 0 && t & (t - 1) == 0 {
                    if i < 64 { b0 |= 1u64 << i; } else { b1 |= 1u64 << (i - 64); }
                }
            }
            (b0, b1)
        };
        if biv0 | biv1 != 0 {
            let mut best = usize::MAX;
            let mut best_score = f32::NEG_INFINITY;
            let mut w = biv0;
            let mut base = 0usize;
            loop {
                while w != 0 {
                    let bit = w & w.wrapping_neg();
                    w &= w - 1;
                    let i = base + bit.trailing_zeros() as usize;
                    let pm = PEER_MASK[i];
                    let deg = (biv0 & pm[0]).count_ones() + (biv1 & pm[1]).count_ones();
                    let mut score = deg as f32;
                    if cfg.wdeg {
                        if cfg.wsum_cache {
                            score += ctx.wsum[i];
                        } else {
                            let pk = CELL_PACK[i];
                            score += cfg.wcoef * (ctx.wunit[(pk & 31) as usize]
                                + ctx.wunit[9 + ((pk >> 5) & 31) as usize]
                                + ctx.wunit[18 + ((pk >> 10) & 31) as usize]);
                        }
                    }
                    if cfg.lc_bonus != 0.0 && i as i32 == ctx.lc { score += cfg.lc_bonus; }
                    if score > best_score { best_score = score; best = i; }
                }
                if base == 64 { break; }
                base = 64;
                w = biv1;
            }
            return (best, st.cand[best]);
        }
        // sin bivaluadas: cae a MRV plano
    } else if cfg.biv_mrv && (st.biv[0] | st.biv[1]) != 0 {
        let c = if st.biv[0] != 0 {
            st.biv[0].trailing_zeros() as usize
        } else {
            64 + st.biv[1].trailing_zeros() as usize
        };
        return (c, st.cand[c]);
    }
    // MRV plano: primera celda con menos candidatos (>1). Con
    // --deg-nobiv, desempate por grado entre celdas con pc<=3.
    let mut best = usize::MAX;
    let mut best_n = 10u32;
    let mut best_m = 0u16;
    if cfg.deg_nobiv && cfg.deg {
        let mut cells = [0u8; 81];
        let mut nc = 0usize;
        let (mut mask3_0, mut mask3_1) = (0u64, 0u64);
        for i in 0..81 {
            let m = st.cand[i];
            let n = m.count_ones();
            if n > 1 {
                if n <= 3 {
                    if i < 64 { mask3_0 |= 1u64 << i; } else { mask3_1 |= 1u64 << (i - 64); }
                }
                if n < best_n {
                    best_n = n; best = i; best_m = m; nc = 0;
                    cells[nc] = i as u8; nc += 1;
                } else if n == best_n {
                    cells[nc] = i as u8; nc += 1;
                }
            }
        }
        if nc > 1 {
            let mut best_score = f32::NEG_INFINITY;
            for &ci in cells[..nc].iter() {
                let i = ci as usize;
                let pm = PEER_MASK[i];
                let deg = (mask3_0 & pm[0]).count_ones() + (mask3_1 & pm[1]).count_ones();
                let mut score = deg as f32;
                if cfg.wdeg {
                    let pk = CELL_PACK[i];
                    score += cfg.wcoef * (ctx.wunit[(pk & 31) as usize]
                        + ctx.wunit[9 + ((pk >> 5) & 31) as usize]
                        + ctx.wunit[18 + ((pk >> 10) & 31) as usize]);
                }
                if score > best_score {
                    best_score = score; best = i; best_m = st.cand[i];
                }
            }
        }
        return (best, best_m);
    }
    for i in 0..81 {
        let m = st.cand[i];
        let n = m.count_ones();
        if n > 1 && n < best_n {
            best_n = n; best = i; best_m = m;
            if n == 2 { break; }
        }
    }
    (best, best_m)
}

fn solve_d(st: &mut State, guesses: &mut u64, depth: u32, ctx: &mut Ctx, cfg: &Cfg) -> bool {
    if st.solved == 81 { return true; }
    let (best, best_m) = select(st, depth, ctx, cfg);
    if best == usize::MAX { return st.solved == 81; }
    let strong = (depth as i32) <= cfg.strong_depth && (st.solved as u32) < cfg.strong_max_solved;
    // Camino caliente: celda bivaluada, orden asc/desc sin array de bits.
    if cfg.value <= 1 && best_m & (best_m - 1) != 0
        && (best_m & (best_m - 1)) & ((best_m & (best_m - 1)) - 1) == 0 {
        let b1 = best_m & best_m.wrapping_neg();
        let b2 = best_m & !b1;
        let order = if cfg.value == 0 { [b1, b2] } else { [b2, b1] };
        for &bit in order.iter() {
            *guesses += 1;
            let mut next = *st;
            let ok = if strong && cfg.strong_dirty {
                let (mut cc, mut cd) = ([0u64; 2], 0u16);
                if next.assign_prop_tracked(best, bit, &mut cc, &mut cd) {
                    let mut dirty = 0u32;
                    for w in 0..2 {
                        let mut word = cc[w];
                        while word != 0 {
                            let b = word & word.wrapping_neg();
                            word &= word - 1;
                            dirty |= CELL_UNIT_MASK[w * 64 + b.trailing_zeros() as usize];
                        }
                    }
                    strong_propagate_init(&mut next, cfg, dirty, cd, cfg.strong_rounds)
                } else { false }
            } else {
                next.assign_prop(best, bit)
                    && (!strong || strong_propagate_init(&mut next, cfg, (1 << 27) - 1, FULL, cfg.strong_rounds))
            };
            if ok {
                if cfg.lc && ctx.lc == best as i32 { ctx.lc = -1; }
                if solve_d(&mut next, guesses, depth + 1, ctx, cfg) {
                    *st = next;
                    return true;
                }
            } else {
                ctx.conflict(best, cfg);
            }
        }
        return false;
    }
    let mut bits = [0u16; 9];
    let mut nb = 0usize;
    let mut m = best_m;
    while m != 0 { let bit = m & m.wrapping_neg(); m &= m - 1; bits[nb] = bit; nb += 1; }
    if cfg.value == 1 {
        bits[..nb].reverse();
    } else if cfg.value >= 2 && nb > 1 {
        // mcv (2): digito presente en mas peers primero; lcv (3): en menos
        let mut score = [0u32; 9];
        for &pp in PEERS[best].iter() {
            let pm = st.cand[pp as usize];
            if pm & (pm - 1) != 0 {
                for k in 0..nb { if pm & bits[k] != 0 { score[k] += 1; } }
            }
        }
        let descending = cfg.value == 2;
        for i in 1..nb {
            let (b, s) = (bits[i], score[i]);
            let mut j = i;
            while j > 0 && if descending { score[j - 1] < s } else { score[j - 1] > s } {
                bits[j] = bits[j - 1]; score[j] = score[j - 1]; j -= 1;
            }
            bits[j] = b; score[j] = s;
        }
    }
    for &bit in bits[..nb].iter() {
        *guesses += 1;
        let mut next = *st;
        let ok = if strong && cfg.strong_dirty {
            let (mut cc, mut cd) = ([0u64; 2], 0u16);
            if next.assign_prop_tracked(best, bit, &mut cc, &mut cd) {
                let mut dirty = 0u32;
                for w in 0..2 {
                    let mut word = cc[w];
                    while word != 0 {
                        let b = word & word.wrapping_neg();
                        word &= word - 1;
                        dirty |= CELL_UNIT_MASK[w * 64 + b.trailing_zeros() as usize];
                    }
                }
                strong_propagate_init(&mut next, cfg, dirty, cd, cfg.strong_rounds)
            } else { false }
        } else {
            next.assign_prop(best, bit)
                && (!strong || strong_propagate_init(&mut next, cfg, (1 << 27) - 1, FULL, cfg.strong_rounds))
        };
        if ok {
            if cfg.lc && ctx.lc == best as i32 { ctx.lc = -1; }
            if solve_d(&mut next, guesses, depth + 1, ctx, cfg) {
                *st = next;
                return true;
            }
        } else {
            ctx.conflict(best, cfg);
        }
    }
    false
}

fn parse_root(p: &[u8], cfg: &Cfg) -> Option<State> {
    let mut st = State::new();
    let mut q: Queue = [MaybeUninit::uninit(); 81];
    let (mut head, mut tail) = (0usize, 0usize);
    let mut idx = 0usize;
    for &ch in p {
        if idx >= 81 { break; }
        match ch {
            b'1'..=b'9' => {
                let bit = 1u16 << (ch - b'1');
                if st.cand[idx] & bit == 0 { return None; }
                if st.cand[idx] != bit {
                    st.cand[idx] = bit;
                    st.solved += 1;
                    st.touched |= CELL_UNIT_MASK[idx];
                    qpush(&mut q, &mut tail, idx);
                }
                idx += 1;
            }
            b'0' | b'.' => { idx += 1; }
            _ => {}
        }
    }
    if idx != 81 { return None; }
    let (mut cc, mut cd) = ([0u64; 2], 0u16);
    if !st.prop_queue::<false>(&mut q, &mut head, &mut tail, &mut cc, &mut cd) { return None; }
    if !strong_propagate(&mut st, cfg) { return None; }
    Some(st)
}

fn solution_string(st: &State) -> String {
    let mut s = String::with_capacity(81);
    for &m in st.cand.iter() {
        s.push((b'1' + m.trailing_zeros() as u8) as char);
    }
    s
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let has = |f: &str| args.iter().any(|a| a == f);
    let opt = |f: &str| args.iter().position(|a| a == f)
        .and_then(|i| args.get(i + 1)).cloned();
    let repeat: usize = opt("-r").and_then(|s| s.parse().ok()).unwrap_or(1);
    let print_sol = has("--print");
    let mut cfg = Cfg::default();
    if let Some(v) = opt("--root") {
        cfg.root_level = match v.as_str() {
            "none" => 0, "locked" => 1, "hpair" => 2, "triples" => 3, "xwing" => 4,
            _ => v.parse().unwrap_or(3),
        };
        cfg.npair = cfg.root_level == 1 || cfg.root_level >= 3;
        cfg.hpair = cfg.root_level >= 2;
        cfg.ntriple = cfg.root_level >= 3;
        cfg.htriple = cfg.root_level >= 3;
        cfg.xwing = cfg.root_level >= 4;
    }
    if has("--no-hpair") { cfg.hpair = false; }
    if has("--hpair") { cfg.hpair = true; }
    if has("--ntriple") { cfg.ntriple = true; }
    if has("--htriple") { cfg.htriple = true; }
    if has("--no-locked") { cfg.locked = false; }
    if has("--no-point") { cfg.point = false; }
    if has("--no-claim") { cfg.claim = false; }
    if let Some(v) = opt("--root-stop-elim") { cfg.root_stop_elim = v.parse().unwrap_or(0); }
    if let Some(v) = opt("--bump") { cfg.bump_factor = v.parse().unwrap_or(1.0526316); }
    if has("--no-npair") { cfg.npair = false; }
    if has("--npair") { cfg.npair = true; }
    if has("--no-ntriple") { cfg.ntriple = false; }
    if has("--no-htriple") { cfg.htriple = false; }
    if has("--xwing") { cfg.xwing = true; }
    if let Some(v) = opt("--root-rounds") { cfg.root_rounds = v.parse().unwrap_or(0); }
    if let Some(v) = opt("--strong-min-solved") { cfg.strong_min_solved = v.parse().unwrap_or(0); }
    if let Some(v) = opt("--strong-min-biv") { cfg.strong_min_biv = v.parse().unwrap_or(0); }
    if let Some(v) = opt("--strong-depth") { cfg.strong_depth = v.parse().unwrap_or(-1); }
    if let Some(v) = opt("--strong-rounds") { cfg.strong_rounds = v.parse().unwrap_or(0); }
    if has("--strong-dirty") { cfg.strong_dirty = true; }
    if let Some(v) = opt("--strong-max-solved") { cfg.strong_max_solved = v.parse().unwrap_or(81); }
    if let Some(v) = opt("--deg-depth") { cfg.deg_depth = v.parse().unwrap_or(6); }
    if let Some(v) = opt("--deg-solved") { cfg.deg_solved = v.parse().unwrap_or(40); }
    if let Some(v) = opt("--wcoef") { cfg.wcoef = v.parse().unwrap_or(0.003); }
    if has("--nodeg") { cfg.deg = false; }
    if has("--nolc") { cfg.lc = false; }
    if has("--nowdeg") { cfg.wdeg = false; }
    if has("--nobiv") { cfg.biv_mrv = false; }
    if has("--deg-nobiv") { cfg.deg_nobiv = true; }
    if has("--wsum-cache") { cfg.wsum_cache = true; }
    if let Some(v) = opt("--lc-bonus") { cfg.lc_bonus = v.parse().unwrap_or(0.0); }
    if let Some(v) = opt("--value") {
        cfg.value = match v.as_str() { "desc" => 1, "mcv" => 2, "lcv" => 3, _ => 0 };
    }
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).unwrap();
    let puzzles: Vec<Vec<u8>> = input.lines()
        .filter(|l| l.bytes().filter(|b| b.is_ascii_digit() || *b == b'.').count() >= 81)
        .map(|l| l.as_bytes().to_vec()).collect();
    let n = puzzles.len();
    // Diagnostico: --bench-root mide solo parse+raiz; --bench-solve parsea
    // las raices una vez y mide solo busqueda sobre copias del estado raiz.
    if has("--bench-root") {
        let t0 = Instant::now();
        let mut ok = 0usize;
        let mut solved_sum = 0u64;
        let mut cand_sum = 0u64;
        let mut biv_sum = 0u64;
        for _ in 0..repeat {
            for p in &puzzles {
                if let Some(st) = parse_root(p, &cfg) { ok += 1; solved_sum += st.solved as u64;
                    cand_sum += st.cand.iter().map(|m| m.count_ones() as u64).sum::<u64>();
                    biv_sum += (st.biv[0].count_ones() + st.biv[1].count_ones()) as u64; }
            }
        }
        let dt = t0.elapsed().as_secs_f64();
        let total = n * repeat;
        eprintln!("stats rounds_per={:.2} elim_cells_per={:.1} dirty_units_per={:.1}",
            unsafe { STAT_ROUNDS } as f64 / total as f64,
            unsafe { STAT_ELIM_CELLS } as f64 / total as f64,
            unsafe { STAT_DIRTY_UNITS } as f64 / total as f64);
        eprintln!("puzzles={} solved={} guesses=0 time={:.3}s rate={:.0}/s us_per={:.2} guesses_per=0.0 root_solved_avg={:.1} cand_avg={:.1} biv_avg={:.1}",
            total, ok, dt, total as f64 / dt, dt * 1e6 / total as f64,
            solved_sum as f64 / total as f64, cand_sum as f64 / total as f64,
            biv_sum as f64 / total as f64);
        return;
    }
    if has("--bench-solve") {
        let roots: Vec<State> = puzzles.iter().filter_map(|p| parse_root(p, &cfg)).collect();
        let t0 = Instant::now();
        let mut total_guesses = 0u64;
        let mut solved = 0usize;
        for _ in 0..repeat {
            for root in &roots {
                let mut st = *root;
                let mut g = 0u64;
                let mut ctx = Ctx::new(&cfg);
                if solve_d(&mut st, &mut g, 0, &mut ctx, &cfg) { solved += 1; }
                total_guesses += g;
            }
        }
        let dt = t0.elapsed().as_secs_f64();
        let total = roots.len() * repeat;
        eprintln!("puzzles={} solved={} guesses={} time={:.3}s rate={:.0}/s us_per={:.2} guesses_per={:.1}",
            total, solved, total_guesses, dt, total as f64 / dt,
            dt * 1e6 / total as f64, total_guesses as f64 / total as f64);
        return;
    }
    let t0 = Instant::now();
    let mut total_guesses = 0u64;
    let mut solved = 0usize;
    for _ in 0..repeat {
        for p in &puzzles {
            if let Some(mut st) = parse_root(p, &cfg) {
                let mut g = 0u64;
                let mut ctx = Ctx::new(&cfg);
                if solve_d(&mut st, &mut g, 0, &mut ctx, &cfg) {
                    solved += 1;
                    if print_sol { println!("{}", solution_string(&st)); }
                }
                total_guesses += g;
            }
        }
    }
    let dt = t0.elapsed().as_secs_f64();
    let total = n * repeat;
    eprintln!("puzzles={} solved={} guesses={} time={:.3}s rate={:.0}/s us_per={:.2} guesses_per={:.1}",
        total, solved, total_guesses, dt, total as f64 / dt,
        dt * 1e6 / total as f64, total_guesses as f64 / total as f64);
}

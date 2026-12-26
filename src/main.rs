// YTTEM Sudoku solver: bitmask candidates + naked/hidden single propagation + MRV.
use std::io::Read;
use std::time::Instant;

const FULL: u16 = 0x1FF;

// Fase 6: dirty-unit hidden singles + gated degree tie-break are the
// default champion (see README fase 6). Flags --nodirty/--nodeg2 restore
// the fase-5 base for A/B; --lcv/--mcv/--deg/--deg3 are experiments.
static DIRTY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
static LCV: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static DEG: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static DEG2: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false); // fase 7: replaced by DEGX by default
static DEG3: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static MCV: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static DEG_DEPTH: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(6);
static DEG_SOLVED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(40);
// Fase 7 experiment flags (see RESEARCH.md); all default off.
static DEGX: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true); // fase 7 champion
static WDEG: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true); // fase 7 champion
static ACT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static LC: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true); // fase 7 champion
static PHASE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static HPAIR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static PROBE_DEPTH: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);
static LOCK_DEPTH: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
static HPAIR_MAX_SOLVED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(81);
static HPAIR_ROUNDS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(3);
static WCOEF: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3B449BA6); // 0.003f32 bits, fase 7 champion

// Per-puzzle search context for fase-7 heuristics (outside State so the
// copied state stays 162 bytes): unit weights (dom/wdeg), cell activity
// (VSIDS/ABS-lite), last-conflict cell, saved phases.
struct Ctx {
    wunit: [f32; 27],
    act: [f32; 81],
    phase: [u16; 81],
    lc: i32,
    bump: f32,
}
impl Ctx {
    fn new() -> Self { Ctx { wunit: [1.0; 27], act: [0.0; 81], phase: [0; 81], lc: -1, bump: 1.0 } }
    #[inline]
    fn conflict(&mut self, cell: usize) {
        if flag(&WDEG) {
            for k in 0..3 { self.wunit[CELL_UNITS_F7[cell][k] as usize] += self.bump; }
        }
        if flag(&ACT) { self.act[cell] += self.bump; }
        if flag(&WDEG) || flag(&ACT) {
            self.bump *= 1.0526316; // VSIDS-style decay 0.95 via growing bump
            if self.bump > 1e30 {
                for w in self.wunit.iter_mut() { *w *= 1e-30; }
                for a in self.act.iter_mut() { *a *= 1e-30; }
                self.bump *= 1e-30;
            }
        }
        if flag(&LC) { self.lc = cell as i32; }
    }
}
const fn build_cell_units_f7() -> [[u8;3];81] {
    let mut u = [[0u8;3];81];
    let mut i=0; while i<81 { u[i]=[(i/9) as u8, (9+i%9) as u8, (18+(i/27)*3+(i%9)/3) as u8]; i+=1; }
    u
}
const CELL_UNITS_F7: [[u8;3];81] = build_cell_units_f7();
#[inline] fn flag(f: &std::sync::atomic::AtomicBool) -> bool {
    f.load(std::sync::atomic::Ordering::Relaxed)
}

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

const fn build_units() -> [[u8; 9]; 27] {
    let mut u = [[0u8; 9]; 27];
    let mut k = 0;
    while k < 9 { // rows
        let mut j = 0; while j < 9 { u[k][j] = (k * 9 + j) as u8; j += 1; }
        k += 1;
    }
    while k < 18 { // cols
        let c = k - 9; let mut j = 0;
        while j < 9 { u[k][j] = (j * 9 + c) as u8; j += 1; }
        k += 1;
    }
    while k < 27 { // boxes
        let b = k - 18; let br = (b / 3) * 3; let bc = (b % 3) * 3;
        let mut j = 0;
        while j < 9 { u[k][j] = ((br + j / 3) * 9 + bc + j % 3) as u8; j += 1; }
        k += 1;
    }
    u
}
const UNITS: [[u8; 9]; 27] = build_units();

#[derive(Clone, Copy)]
struct State { cand: [u16; 81], solved: u8, touched: u32 }

impl State {
    fn new() -> Self { State { cand: [FULL; 81], solved: 0, touched: (1<<27)-1 } }

    // Assign cell to single-bit mask, propagate naked singles. Returns false on contradiction.
    #[inline]
    fn assign(&mut self, cell: usize, bit: u16) -> bool {
        let dirty = flag(&DIRTY);
        let mut queue = [0u8; 81];
        let mut qh = 0usize; let mut qt = 0usize;
        if self.cand[cell] & bit == 0 { return false; }
        if self.cand[cell] != bit {
            self.cand[cell] = bit;
            self.solved += 1;
            if dirty { self.touched |= CELL_UNIT_MASK[cell]; }
            else { self.touched |= 1u32 << CELL_UNITS[cell][0] | 1u32 << CELL_UNITS[cell][1] | 1u32 << CELL_UNITS[cell][2]; }
            queue[qt] = cell as u8; qt += 1;
        }
        while qh < qt {
            let c = queue[qh] as usize; qh += 1;
            let b = self.cand[c];
            for &p in PEERS[c].iter() {
                let p = p as usize;
                let m = self.cand[p];
                if m & b != 0 {
                    if m == b { return false; }
                    let nm = m & !b;
                    self.cand[p] = nm;
                    // Fase 6: a hidden single can only appear in a unit where
                    // some mask actually changed, so mark all 3 units of p.
                    if dirty { self.touched |= CELL_UNIT_MASK[p]; }
                    if nm & (nm - 1) == 0 {
                        self.solved += 1;
                        queue[qt] = p as u8; qt += 1;
                    }
                }
            }
        }
        true
    }

    // Hidden singles until fixpoint. Returns false on contradiction.
    #[inline]
    fn hidden_singles(&mut self) -> bool {
        loop {
            let mut progress = false;
            for unit in UNITS.iter() {
                // For each digit, count positions
                let mut once: u16 = 0; // digits seen at least once
                let mut twice: u16 = 0; // digits seen at least twice
                for &c in unit.iter() {
                    let m = self.cand[c as usize];
                    twice |= once & m;
                    once |= m;
                }
                if once != FULL { return false; } // digit with no home
                let hidden = once & !twice; // digits with exactly one home
                if hidden != 0 {
                    for &c in unit.iter() {
                        let c = c as usize;
                        let m = self.cand[c];
                        let h = m & hidden;
                        if h != 0 && m != h {
                            // h must be single bit here (digit unique in unit)
                            if h & (h - 1) != 0 { return false; }
                            if !self.assign(c, h) { return false; }
                            progress = true;
                        }
                    }
                }
            }
            if !progress { return true; }
        }
    }

    // Fase 6: hidden singles only in units where a mask changed since the
    // last scan. Sound because a digit can only become unique (or homeless)
    // in a unit when some cell of that unit loses a candidate, and assign/
    // eliminate now mark all 3 units of every cell whose mask changes
    // (the fase-2 attempt only marked the assigned cell, so it missed units
    // and changed guesses). Fixpoint is the same as the full scan, so
    // guesses must be identical; only the work differs.
    #[inline]
    fn hidden_singles_dirty(&mut self) -> bool {
        while self.touched != 0 {
            let u = self.touched.trailing_zeros() as usize;
            self.touched &= self.touched - 1;
            let unit = &UNITS[u];
            let mut once: u16 = 0;
            let mut twice: u16 = 0;
            for &c in unit.iter() {
                let m = self.cand[c as usize];
                twice |= once & m;
                once |= m;
            }
            if once != FULL { return false; }
            let hidden = once & !twice;
            if hidden != 0 {
                for &c in unit.iter() {
                    let c = c as usize;
                    let m = self.cand[c];
                    let h = m & hidden;
                    if h != 0 && m != h {
                        if h & (h - 1) != 0 { return false; }
                        if !self.assign(c, h) { return false; }
                    }
                }
            }
        }
        true
    }

    // Eliminate mask from cell; propagate naked singles. Ok(progress) or Err contradiction.
    #[inline]
    fn eliminate(&mut self, cell: usize, mask: u16) -> Result<bool, ()> {
        let dirty = flag(&DIRTY);
        let m = self.cand[cell];
        if m & mask == 0 { return Ok(false); }
        let nm = m & !mask;
        if nm == 0 { return Err(()); }
        self.cand[cell] = nm;
        if dirty { self.touched |= CELL_UNIT_MASK[cell]; }
        else { self.touched |= 1u32 << CELL_UNITS[cell][0] | 1u32 << CELL_UNITS[cell][1] | 1u32 << CELL_UNITS[cell][2]; }
        if nm & (nm - 1) == 0 {
            self.solved += 1;
            // propagate this single to peers via assign-like queue
            let mut queue = [0u8; 81];
            let mut qh = 0usize; let mut qt = 0usize;
            queue[qt] = cell as u8; qt += 1;
            while qh < qt {
                let c = queue[qh] as usize; qh += 1;
                let b = self.cand[c];
                for &p in PEERS[c].iter() {
                    let p = p as usize;
                    let pm = self.cand[p];
                    if pm & b != 0 {
                        if pm == b { return Err(()); }
                        let npm = pm & !b;
                        self.cand[p] = npm;
                        if dirty { self.touched |= CELL_UNIT_MASK[p]; }
                        if npm & (npm - 1) == 0 {
                            self.solved += 1;
                            queue[qt] = p as u8; qt += 1;
                        }
                    }
                }
            }
        }
        Ok(true)
    }

    // Locked candidates (box-line and line-box) + naked pairs.
    fn locked_and_pairs(&mut self) -> Result<bool, ()> {
        let mut progress = false;
        // Box -> line
        for b in 0..9 {
            let br = (b / 3) * 3; let bc = (b % 3) * 3;
            for d in 0..9 {
                let bit = 1u16 << d;
                let mut rows = 0u16; let mut cols = 0u16; let mut cnt = 0;
                for dr in 0..3 { for dc in 0..3 {
                    let c = (br + dr) * 9 + bc + dc;
                    if self.cand[c] & bit != 0 { rows |= 1 << dr; cols |= 1 << dc; cnt += 1; }
                }}
                if cnt == 0 { return Err(()); }
                if cnt > 1 {
                    if rows & (rows - 1) == 0 {
                        let r = br + rows.trailing_zeros() as usize;
                        for c in 0..9 {
                            if c / 3 != b % 3 {
                                if self.eliminate(r * 9 + c, bit)? { progress = true; }
                            }
                        }
                    }
                    if cols & (cols - 1) == 0 {
                        let c = bc + cols.trailing_zeros() as usize;
                        for r in 0..9 {
                            if r / 3 != b / 3 {
                                if self.eliminate(r * 9 + c, bit)? { progress = true; }
                            }
                        }
                    }
                }
            }
        }
        // Line -> box
        for r in 0..9 {
            for d in 0..9 {
                let bit = 1u16 << d;
                let mut boxes = 0u16; let mut cnt = 0;
                for c in 0..9 {
                    if self.cand[r * 9 + c] & bit != 0 { boxes |= 1 << (c / 3); cnt += 1; }
                }
                if cnt == 0 { return Err(()); }
                if cnt > 1 && boxes & (boxes - 1) == 0 {
                    let bc = boxes.trailing_zeros() as usize * 3;
                    let br = (r / 3) * 3;
                    for dr in 0..3 {
                        if br + dr != r {
                            for dc in 0..3 {
                                if self.eliminate((br + dr) * 9 + bc + dc, bit)? { progress = true; }
                            }
                        }
                    }
                }
            }
        }
        for c in 0..9 {
            for d in 0..9 {
                let bit = 1u16 << d;
                let mut boxes = 0u16; let mut cnt = 0;
                for r in 0..9 {
                    if self.cand[r * 9 + c] & bit != 0 { boxes |= 1 << (r / 3); cnt += 1; }
                }
                if cnt == 0 { return Err(()); }
                if cnt > 1 && boxes & (boxes - 1) == 0 {
                    let br = boxes.trailing_zeros() as usize * 3;
                    let bc = (c / 3) * 3;
                    for dc in 0..3 {
                        if bc + dc != c {
                            for dr in 0..3 {
                                if self.eliminate((br + dr) * 9 + bc + dc, bit)? { progress = true; }
                            }
                        }
                    }
                }
            }
        }
        // Naked pairs
        for unit in UNITS.iter() {
            for i in 0..9 {
                let mi = self.cand[unit[i] as usize];
                if mi.count_ones() != 2 { continue; }
                for j in (i + 1)..9 {
                    if self.cand[unit[j] as usize] == mi {
                        for k in 0..9 {
                            if k != i && k != j {
                                if self.eliminate(unit[k] as usize, mi)? { progress = true; }
                            }
                        }
                    }
                }
            }
        }
        Ok(progress)
    }

    // Fase 7 experiment: hidden pairs (two digits sharing exactly the same
    // two homes in a unit eliminate other candidates from those cells).
    fn hidden_pairs(&mut self) -> Result<bool, ()> {
        let mut progress = false;
        for unit in UNITS.iter() {
            // digits with exactly two homes: once/twice/thrice trick
            let (mut once, mut twice, mut thrice) = (0u16, 0u16, 0u16);
            for &c in unit.iter() {
                let m = self.cand[c as usize];
                thrice |= twice & m;
                twice |= once & m;
                once |= m;
            }
            let exact2 = twice & !thrice;
            if exact2.count_ones() < 2 { continue; }
            // pos[d] = 9-bit mask of positions where digit d can go (d in exact2)
            let mut pos = [0u16; 9];
            for (pi, &c) in unit.iter().enumerate() {
                let mut m = self.cand[c as usize] & exact2;
                while m != 0 {
                    let bit = m & m.wrapping_neg(); m &= m - 1;
                    pos[bit.trailing_zeros() as usize] |= 1u16 << pi;
                }
            }
            let mut ds = [0usize; 9];
            let mut nd = 0usize;
            let mut e = exact2;
            while e != 0 { let b = e & e.wrapping_neg(); e &= e - 1; ds[nd] = b.trailing_zeros() as usize; nd += 1; }
            for a in 0..nd {
                for b in (a + 1)..nd {
                    let (d1, d2) = (ds[a], ds[b]);
                    if pos[d1] == pos[d2] && pos[d1] != 0 {
                        let keep = (1u16 << d1) | (1u16 << d2);
                        let mut p = pos[d1];
                        while p != 0 {
                            let pb = p & p.wrapping_neg(); p &= p - 1;
                            let c = unit[pb.trailing_zeros() as usize] as usize;
                            if self.eliminate(c, FULL & !keep)? { progress = true; }
                        }
                    }
                }
            }
        }
        Ok(progress)
    }

    #[inline]
    fn propagate(&mut self) -> bool { self.propagate_full(true) }

    #[inline]
    fn propagate_full(&mut self, full: bool) -> bool {
        let dirty = flag(&DIRTY);
        if !full {
            return if dirty { self.hidden_singles_dirty() } else { self.hidden_singles() };
        }
        let mut hpair_rounds = 0;
        loop {
            if dirty {
                if !self.hidden_singles_dirty() { return false; }
            } else if !self.hidden_singles() { return false; }
            match self.locked_and_pairs() {
                Err(()) => return false,
                Ok(true) => continue,
                Ok(false) => {
                    // Fase 7: hidden pairs only once cheaper propagation
                    // is at fixpoint, and at most a few rounds.
                    if flag(&HPAIR) && hpair_rounds < HPAIR_ROUNDS.load(std::sync::atomic::Ordering::Relaxed) && (self.solved as u32) < HPAIR_MAX_SOLVED.load(std::sync::atomic::Ordering::Relaxed) {
                        hpair_rounds += 1;
                        match self.hidden_pairs() {
                            Err(()) => return false,
                            Ok(true) => continue,
                            Ok(false) => return true,
                        }
                    }
                    return true;
                }
            }
        }
    }
}

fn solve(st: &mut State, guesses: &mut u64) -> bool {
    let mut ctx = Ctx::new();
    solve_d(st, guesses, 0, &mut ctx)
}
fn solve_d(st: &mut State, guesses: &mut u64, depth: u32, ctx: &mut Ctx) -> bool {
    if st.solved == 81 { return true; }
    // Fase 7: failed-literal probing at shallow depth. For each bivalue
    // cell, if one value dies under propagation the other is forced.
    if (depth as i32) <= PROBE_DEPTH.load(std::sync::atomic::Ordering::Relaxed) {
        let mut forced = true;
        while forced && st.solved < 81 {
            forced = false;
            for i in 0..81 {
                let m = st.cand[i];
                if m.count_ones() != 2 { continue; }
                let b1 = m & m.wrapping_neg();
                let b2 = m & !b1;
                let mut t1 = *st;
                let ok1 = t1.assign(i, b1) && t1.propagate_full(false);
                if !ok1 {
                    if !(st.assign(i, b2) && st.propagate_full(false)) { return false; }
                    forced = true;
                    break;
                }
                let mut t2 = *st;
                let ok2 = t2.assign(i, b2) && t2.propagate_full(false);
                if !ok2 {
                    if !(st.assign(i, b1) && st.propagate_full(false)) { return false; }
                    forced = true;
                    break;
                }
            }
        }
        if st.solved == 81 { return true; }
    }
    // MRV: cell with fewest candidates >1
    let mut best = usize::MAX;
    let mut best_n = 10u32;
    let mut best_m = 0u16;
    // Fase 7: last-conflict cell first if still bivalue (n=2 is minimal).
    if flag(&LC) && ctx.lc >= 0 {
        let c = ctx.lc as usize;
        let m = st.cand[c];
        if m.count_ones() == 2 {
            best = c; best_n = 2; best_m = m;
        }
    }
    if best == usize::MAX && (flag(&DEG2) || flag(&DEG3) || flag(&DEGX) || flag(&WDEG) || flag(&ACT))
        && depth < DEG_DEPTH.load(std::sync::atomic::Ordering::Relaxed)
        && (st.solved as u32) < DEG_SOLVED.load(std::sync::atomic::Ordering::Relaxed) {
        // Cheap degree proxy: per-unit counts (bivalue cells for --deg2,
        // unsolved cells for --deg3) from one scan; tie-break MRV by the
        // sum over the cell's 3 units. No per-peer work.
        // Fase 7 --degx: exact bivalue-peer degree via inclusion-exclusion
        // with triad counts. --wdeg/--act: conflict-learned scores.
        let bivalue_only = !flag(&DEG3);
        let degx = flag(&DEGX);
        let mut unit_cnt = [0u8; 27];
        let mut rt_cnt = [0u8; 27]; // row-triads: r*3 + c/3
        let mut ct_cnt = [0u8; 27]; // col-triads: c*3 + r/3
        let mut biv = [0u8; 81];
        let mut nbiv = 0usize;
        for i in 0..81 {
            let m = st.cand[i];
            if m & (m - 1) != 0 {
                let n = m.count_ones();
                if n < best_n { best_n = n; best = i; best_m = m; }
                if n == 2 {
                    biv[nbiv] = i as u8; nbiv += 1;
                    unit_cnt[i / 9] += 1;
                    unit_cnt[9 + i % 9] += 1;
                    unit_cnt[18 + (i / 27) * 3 + (i % 9) / 3] += 1;
                    if degx {
                        rt_cnt[(i / 9) * 3 + (i % 9) / 3] += 1;
                        ct_cnt[(i % 9) * 3 + (i / 9) / 3] += 1;
                    }
                } else if !bivalue_only {
                    unit_cnt[i / 9] += 1;
                    unit_cnt[9 + i % 9] += 1;
                    unit_cnt[18 + (i / 27) * 3 + (i % 9) / 3] += 1;
                }
            }
        }
        if best_n == 2 {
            let mut best_score = f32::NEG_INFINITY;
            for &bi in biv[..nbiv].iter() {
                let i = bi as usize;
                let (r, c) = (i / 9, i % 9);
                let mut score = if degx {
                    // |bivalue peers| = R+C+B-RT-CT-1 (inclusion-exclusion)
                    (unit_cnt[r] as i32 + unit_cnt[9 + c] as i32
                        + unit_cnt[18 + (r / 3) * 3 + c / 3] as i32
                        - rt_cnt[r * 3 + c / 3] as i32
                        - ct_cnt[c * 3 + r / 3] as i32) as f32
                } else if flag(&DEG2) || flag(&DEG3) {
                    (unit_cnt[r] as u32 + unit_cnt[9 + c] as u32
                        + unit_cnt[18 + (r / 3) * 3 + c / 3] as u32) as f32
                } else {
                    0.0
                };
                if flag(&WDEG) {
                    let w = ctx.wunit[r] + ctx.wunit[9 + c]
                        + ctx.wunit[18 + (r / 3) * 3 + c / 3];
                    // alone: pure wdeg; combined with a degree: small bonus
                    score += if degx || flag(&DEG2) { f32::from_bits(WCOEF.load(std::sync::atomic::Ordering::Relaxed)) * w } else { w };
                }
                if flag(&ACT) {
                    score += if degx || flag(&DEG2) { f32::from_bits(WCOEF.load(std::sync::atomic::Ordering::Relaxed)) * ctx.act[i] } else { ctx.act[i] };
                }
                if score > best_score {
                    best = i; best_m = st.cand[i]; best_score = score;
                }
            }
        }
    } else if best == usize::MAX && flag(&DEG) && depth < DEG_DEPTH.load(std::sync::atomic::Ordering::Relaxed) {
        // Fase 6 experiment: MRV, tie-break by degree (unsolved peers,
        // weighted by peer candidate count). No early break on bivalue.
        let mut best_deg = 0u32;
        for i in 0..81 {
            let m = st.cand[i];
            let n = m.count_ones();
            if n > 1 && n <= best_n {
                let mut deg = 0u32;
                for &p in PEERS[i].iter() {
                    let pm = st.cand[p as usize];
                    if pm & (pm - 1) != 0 { deg += 16 - pm.count_ones(); }
                }
                if n < best_n || deg > best_deg {
                    best_n = n; best = i; best_m = m; best_deg = deg;
                }
            }
        }
    } else if best == usize::MAX {
        for i in 0..81 {
            let m = st.cand[i];
            let n = m.count_ones();
            if n > 1 && n < best_n {
                best_n = n; best = i; best_m = m;
                if n == 2 { break; }
            }
        }
    }
    if best == usize::MAX { return st.solved == 81; }
    // Value order: ascending digit by default; --lcv tries the digit that
    // appears in fewest peer candidate masks first (least constraining).
    let mut bits = [0u16; 9];
    let mut nb = 0usize;
    let mut m = best_m;
    while m != 0 { let bit = m & m.wrapping_neg(); m &= m - 1; bits[nb] = bit; nb += 1; }
    if flag(&PHASE) && nb > 1 && ctx.phase[best] != 0 {
        // Fase 7: saved phase first.
        if let Some(pos) = bits[..nb].iter().position(|&b| b == ctx.phase[best]) {
            bits[..=pos].rotate_right(1);
        }
    }
    if (flag(&LCV) || flag(&MCV)) && nb > 1 {
        let descending = flag(&MCV); // --mcv: most constraining value first
        let mut score = [0u32; 9];
        for &p in PEERS[best].iter() {
            let pm = st.cand[p as usize];
            if pm & (pm - 1) != 0 {
                for k in 0..nb { if pm & bits[k] != 0 { score[k] += 1; } }
            }
        }
        // insertion sort by score ascending (nb is usually 2)
        for i in 1..nb {
            let (b, s) = (bits[i], score[i]);
            let mut j = i;
            while j > 0 && if descending { score[j - 1] < s } else { score[j - 1] > s } { bits[j] = bits[j - 1]; score[j] = score[j - 1]; j -= 1; }
            bits[j] = b; score[j] = s;
        }
    }
    let lock = (depth as i32) < LOCK_DEPTH.load(std::sync::atomic::Ordering::Relaxed);
    for &bit in bits[..nb].iter() {
        *guesses += 1;
        if flag(&PHASE) { ctx.phase[best] = bit; }
        let mut next = *st;
        if next.assign(best, bit) && next.propagate_full(lock) {
            if flag(&LC) && ctx.lc == best as i32 { ctx.lc = -1; }
            if solve_d(&mut next, guesses, depth + 1, ctx) {
                *st = next;
                return true;
            }
        } else {
            ctx.conflict(best);
        }
    }
    false
}

fn parse(line: &[u8]) -> Option<State> {
    let mut st = State::new();
    let mut idx = 0usize;
    for &ch in line {
        if idx >= 81 { break; }
        match ch {
            b'1'..=b'9' => {
                let bit = 1u16 << (ch - b'1');
                if !st.assign(idx, bit) { return None; }
                idx += 1;
            }
            b'0' | b'.' => { idx += 1; }
            _ => {}
        }
    }
    if idx != 81 { return None; }
    if !st.propagate() { return None; }
    Some(st)
}

fn solution_string(st: &State) -> String {
    let mut s = String::with_capacity(81);
    for &m in st.cand.iter() {
        s.push((b'1' + m.trailing_zeros() as u8) as char);
    }
    s
}

// Fase 17: batch parallelism as a measured category. One spawn for the
// whole batch (all repeats), the main thread works too, and work is
// handed out by an atomic counter with guided self-scheduling (large
// chunks first, shrinking to 1 at the tail) instead of the old static
// contiguous chunks re-spawned per repeat behind a barrier. Modes:
// --jmode 0 dynamic guided (default), 1 static contiguous over the
// whole batch, 2 strided; --jchunk N forces a fixed dynamic chunk;
// --jorder 1 schedules fewest-givens first (LPT-ish). Solutions are
// collected per worker and returned keyed by input position so
// --print keeps input order (the old -j path printed nothing).
#[inline(never)]
fn solve_parallel(flat: &[[u8; 81]], repeat: usize, threads: usize, v8_mode: bool,
                  opts: &v8::Opts, print_sol: bool, jmode: i32, jchunk: usize,
                  jorder: i32) -> (usize, u64, Vec<(usize, String)>) {
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    let n = flat.len();
    let total = n * repeat;
    if total == 0 { return (0, 0, Vec::new()); }
    let order: Vec<u32> = if jorder == 1 {
        let mut idx: Vec<u32> = (0..n as u32).collect();
        idx.sort_by_key(|&i| flat[i as usize].iter()
            .filter(|&&c| (b'1'..=b'9').contains(&c)).count());
        idx
    } else { Vec::new() };
    let threads = threads.min(total.max(1));
    let counter = AtomicUsize::new(0);
    let worker = |tid: usize| -> (usize, u64, Vec<(usize, String)>) {
        let mut solved = 0usize;
        let mut guesses = 0u64;
        let mut sols: Vec<(usize, String)> = Vec::new();
        let solve_one = |idx: usize, solved: &mut usize, guesses: &mut u64,
                             sols: &mut Vec<(usize, String)>| {
            let base = if repeat == 1 { idx } else { idx % n };
            let pidx = if order.is_empty() { base } else { order[base] as usize };
            let mut g = 0u64;
            let mut sol = String::new();
            let ok = if v8_mode {
                v8::solve_line(&flat[pidx], &mut g, opts,
                               if print_sol { Some(&mut sol) } else { None })
            } else if let Some(mut st) = parse(&flat[pidx]) {
                let ok = solve(&mut st, &mut g);
                if ok && print_sol { sol = solution_string(&st); }
                ok
            } else { false };
            if ok {
                *solved += 1;
                if print_sol {
                    let key = if repeat == 1 { pidx } else { (idx / n) * n + pidx };
                    sols.push((key, sol));
                }
            }
            *guesses += g;
        };
        if jmode == 1 {
            // Static contiguous partition of the whole batch.
            let start = total * tid / threads;
            let end = total * (tid + 1) / threads;
            for idx in start..end { solve_one(idx, &mut solved, &mut guesses, &mut sols); }
        } else if jmode == 2 {
            // Strided: puzzle tid, tid+threads, ...
            let mut idx = tid;
            while idx < total {
                solve_one(idx, &mut solved, &mut guesses, &mut sols);
                idx += threads;
            }
        } else {
            // Dynamic: guided self-scheduling unless --jchunk fixes it.
            loop {
                let chunk = if jchunk > 0 { jchunk } else {
                    let rem = total.saturating_sub(counter.load(Relaxed));
                    if rem == 0 { break; }
                    (rem / (threads * 64)).clamp(1, 64)
                };
                let start = counter.fetch_add(chunk, Relaxed);
                if start >= total { break; }
                let end = (start + chunk).min(total);
                for idx in start..end { solve_one(idx, &mut solved, &mut guesses, &mut sols); }
            }
        }
        (solved, guesses, sols)
    };
    let worker = &worker;
    std::thread::scope(|s| {
        let handles: Vec<_> = (1..threads).map(|tid| s.spawn(move || worker(tid))).collect();
        let mut solved = 0usize;
        let mut guesses = 0u64;
        let mut sols: Vec<(usize, String)> = Vec::new();
        let (sv, tg, mut so) = worker(0);
        solved += sv; guesses += tg; sols.append(&mut so);
        for h in handles {
            let (sv, tg, mut so) = h.join().unwrap();
            solved += sv; guesses += tg; sols.append(&mut so);
        }
        (solved, guesses, sols)
    })
}

const USAGE: &str = "Uso: yttem-sudoku [opciones] < puzzles.txt\n\
  Puzzles de 81 caracteres por línea (1-9, 0 o . para vacío) por stdin.\n\
  --print     imprime una solución de 81 caracteres por línea (stdout)\n\
  -j N        paralelismo por lotes con N hilos (defecto 1)\n\
  -r N        repite el lote N veces (benchmark; defecto 1)\n\
  --count     cuenta como resueltos solo los puzzles de solución única\n\
  --v15/--v14/.../--v8/--fase7  campeones de fases anteriores\n\
  --v13logic  modo de menos guesses; --v16 nogoods+restarts (no pagó)\n\
  --help      esta ayuda\n\
  El resumen va por stderr. Flags --vN* adicionales son el banco de\n\
  experimentos del paper (ver PAPER.md); --v19* es el banco de la fase 19\n  (sin campeon; el defecto es el campeon fase 18).\n";

fn main() {
    let args: Vec<String> = std::env::args_os().map(|a| match a.to_str() {
        Some(s) => s.to_owned(),
        None => {
            eprintln!("error: argumento no UTF-8\n{}", USAGE);
            std::process::exit(2);
        }
    }).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print!("{}", USAGE);
        return;
    }
    // Validacion estricta de flags: un flag desconocido o un valor no
    // numerico es un error (antes se ignoraba en silencio y el
    // benchmark medía otra cosa sin avisar).
    const VALUE_FLAGS: &[&str] = &["-j", "-r", "--degdepth", "--degsolved",
        "--probedepth", "--lockdepth", "--hpairmax", "--hpairrounds",
        "--wcoef", "--jmode", "--jchunk", "--jorder"];
    {
        let mut i = 1;
        while i < args.len() {
            let a = &args[i];
            const V_VALUE_FLAGS: &[&str] = &["--v9depth", "--v9kind", "--v9mode",
                "--v9lock", "--v9hidden", "--v9pairs", "--v9branch", "--v9dorder",
                "--v9pairkind", "--v9tdepth", "--v12probe", "--v12probeu",
                "--v12scc", "--v12wdeg", "--v12twdeg", "--v12bump",
                "--v12probeafter", "--v12probemode", "--v12sccafter",
                "--v13probe", "--v13rounds", "--v13budget", "--v13mindeg",
                "--v13minu", "--v13maxu", "--v13after", "--v13order",
                "--v13minw", "--v13vord", "--v13nmode", "--v13scc",
                "--v14mode", "--v14wcoef", "--v14bump", "--v14lc", "--v14biv",
                "--v14vord", "--v14e3", "--v16budget", "--v16policy",
                "--v16nogood", "--v16maxlen", "--v16maxbase", "--v16noise",
                "--v16maxrestarts", "--v18", "--v18pen", "--v18e2",
                "--v18coef", "--v18bump", "--v18deg", "--v19", "--v19pen",
                "--v19pen2", "--v19e2", "--v19deg", "--v19biv",
                "--v19coef", "--v19bump", "--v19e3w", "--v19vord",
                "--v19umax", "--v19dmin"];
            let is_value = VALUE_FLAGS.contains(&a.as_str())
                || V_VALUE_FLAGS.contains(&a.as_str());
            if is_value {
                match args.get(i + 1) {
                    Some(v) if v.parse::<i64>().is_ok() || v.parse::<f64>().is_ok() => i += 2,
                    _ => {
                        eprintln!("error: {} necesita un valor numérico\n{}", a, USAGE);
                        std::process::exit(2);
                    }
                }
            } else if a.starts_with('-') && a.len() > 1
                && !matches!(a.as_str(), "--print" | "--fast" | "--dpll" | "--trail"
                    | "--hb" | "--count" | "--logic" | "--triad" | "--simd"
                    | "--v8" | "--v8logic" | "--v9" | "--v9logic" | "--v10"
                    | "--v11" | "--v12" | "--v12logic" | "--v12val" | "--v13"
                    | "--v13logic" | "--v14" | "--v15" | "--v16" | "--v16stats"
                    | "--v16phase" | "--v16vrand" | "--v16prunebump" | "--v16min"
                    | "--v18sel" | "--v18champ" | "--fase6" | "--fase7" | "--hpair"
                    | "--probe" | "--phase" | "--act" | "--lc" | "--nolc" | "--degx"
                    | "--nodegx" | "--deg2" | "--nodeg2" | "--deg" | "--deg3"
                    | "--nodirty" | "--lcv" | "--mcv" | "--wdeg" | "--nowdeg")
            {
                eprintln!("error: flag desconocido {}\n{}", a, USAGE);
                std::process::exit(2);
            } else {
                i += 1;
            }
        }
    }
    let threads: usize = args.iter().position(|a| a == "-j")
        .and_then(|i| args.get(i + 1)).and_then(|s| s.parse().ok()).unwrap_or(1);
    let repeat: usize = args.iter().position(|a| a == "-r")
        .and_then(|i| args.get(i + 1)).and_then(|s| s.parse().ok()).unwrap_or(1);
    if threads == 0 || threads > 256 || repeat == 0 {
        eprintln!("error: -j debe estar entre 1 y 256 y -r debe ser >= 1\n{}", USAGE);
        std::process::exit(2);
    }
    let print_sol = args.iter().any(|a| a == "--print");
    let fast = args.iter().any(|a| a == "--fast");
    let dpll = args.iter().any(|a| a == "--dpll");
    let trail = args.iter().any(|a| a == "--trail");
    let hb = args.iter().any(|a| a == "--hb");
    let count_mode = args.iter().any(|a| a == "--count");
    let logic_mode = args.iter().any(|a| a == "--logic");
    let triad_mode = args.iter().any(|a| a == "--triad");
    let simd_mode = args.iter().any(|a| a == "--simd");
    // Fase 8: digit-bitboard core is the default; --fase7 (or any fase<=7
    // mode/experiment flag) restores the previous champion. --v8logic is
    // the fewest-guesses configuration of the new core.
    let v8logic = args.iter().any(|a| a == "--v8logic");
    // Fase 9: band matching grafted on the v8 core (--v9). Tuning flags:
    // --v9depth N (band depth cap), --v9kind N (1=H,2=V,3=both),
    // --v9mode N (0=full scan,1=dirty), --v9lock N (locked depth),
    // --v9hidden N (0=all units,1=boxes only), --v9pairs N (pairs depth),
    // --v9branch N (branching variant).
    let v9 = args.iter().any(|a| a == "--v9" || a == "--v9logic");
    let v9logic = args.iter().any(|a| a == "--v9logic");
    let arg_i32 = |name: &str, def: i32| -> i32 {
        args.iter().position(|a| a == name)
            .and_then(|i| args.get(i + 1)).and_then(|s| s.parse().ok()).unwrap_or(def)
    };
    let v10 = args.iter().any(|a| a == "--v10")
        || (!args.iter().any(|a| a == "--v8" || a == "--v8logic" || a.starts_with("--v9")));
    let mut v9opts = v8::Opts {
        logic: v8logic || v9logic,
        v9,
        v10,
        band_depth: arg_i32("--v9depth", 999),
        band_kind: arg_i32("--v9kind", 3) as u8,
        band_mode: arg_i32("--v9mode", 0) as u8,
        locked_depth: arg_i32("--v9lock", -2),
        hidden_kind: arg_i32("--v9hidden", 1) as u8,
        pairs_depth: arg_i32("--v9pairs", -2),
        branch: arg_i32("--v9branch", 2) as u8,
        dorder: arg_i32("--v9dorder", 0) as u8,
        pair_kind: arg_i32("--v9pairkind", 3) as u8,
        triad_depth: arg_i32("--v9tdepth", 999),
        v10exact: args.iter().any(|a| a == "--v10"),
        v12probe: arg_i32("--v12probe", -1),
        v12probeu: arg_i32("--v12probeu", 0) as u32,
        v12scc: arg_i32("--v12scc", -1),
        v12wdeg: arg_i32("--v12wdeg", 0),
        v12twdeg: arg_i32("--v12twdeg", 0),
        v12val: args.iter().any(|a| a == "--v12val"),
        v12bump: arg_i32("--v12bump", 1020),
        v12probeafter: arg_i32("--v12probeafter", -1),
        v12probemode: arg_i32("--v12probemode", 0),
        v12sccafter: arg_i32("--v12sccafter", -1),
        v11: args.iter().any(|a| a == "--v11"),
        v12logic: args.iter().any(|a| a == "--v12logic"),
        v12: args.iter().any(|a| a == "--v12"),
        v13probe: arg_i32("--v13probe", -1),
        v13rounds: arg_i32("--v13rounds", 1),
        v13budget: arg_i32("--v13budget", -1),
        v13mindeg: arg_i32("--v13mindeg", 0),
        v13minu: arg_i32("--v13minu", 0),
        v13maxu: arg_i32("--v13maxu", 999),
        v13after: arg_i32("--v13after", -1),
        v13order: arg_i32("--v13order", 0),
        v13minw: arg_i32("--v13minw", 0),
        v13vord: arg_i32("--v13vord", 0),
        v13nmode: arg_i32("--v13nmode", 2),
        v13scc: arg_i32("--v13scc", -1),
        v13logic: args.iter().any(|a| a == "--v13logic"),
        v13: args.iter().any(|a| a == "--v13"),
        v13exp: args.iter().any(|a| a.starts_with("--v13") && a != "--v13" && a != "--v13logic"),
        v14mode: arg_i32("--v14mode", 0) as u8,
        v14wcoef: arg_i32("--v14wcoef", 1000) as f32 / 1000.0,
        v14bump: arg_i32("--v14bump", 1015) as f32 / 1000.0,
        v14lc: arg_i32("--v14lc", 0) as f32 / 1000.0,
        v14biv: arg_i32("--v14biv", 200) as f32 / 1000.0,
        v14vord: arg_i32("--v14vord", 0) as u8,
        v14e3: arg_i32("--v14e3", 0) as f32 / 1000.0,
        v14: args.iter().any(|a| a == "--v14"),
        v15: args.iter().any(|a| a == "--v15"),
        v16: args.iter().any(|a| a == "--v16" || (a.starts_with("--v16") && a != "--v16stats")),
        v16budget: arg_i32("--v16budget", 32) as i64,
        v16policy: arg_i32("--v16policy", 0) as u8,
        v16nogood: arg_i32("--v16nogood", 1) as u8,
        v16maxlen: arg_i32("--v16maxlen", 16).max(2) as usize,
        v16maxbase: arg_i32("--v16maxbase", 512).max(0) as usize,
        v16noise: arg_i32("--v16noise", 5000) as f32 / 1000.0,
        v16phase: arg_i32("--v16phase", 1) != 0,
        v16vrand: arg_i32("--v16vrand", 0) != 0,
        v16maxrestarts: arg_i32("--v16maxrestarts", 64).max(0) as u32,
        v16prunebump: arg_i32("--v16prunebump", 0) != 0,
        v16min: arg_i32("--v16min", 0) != 0,
        v18: arg_i32("--v18", -1),
        v18pen: arg_i32("--v18pen", 25) as f32,
        v18e2: arg_i32("--v18e2", 2),
        v18sel: args.iter().any(|a| a == "--v18sel"),
        v18coef: arg_i32("--v18coef", 100),
        v18bump: arg_i32("--v18bump", 1015),
        v18deg: arg_i32("--v18deg", 5),
        v19: arg_i32("--v19", -1),
        v19pen: arg_i32("--v19pen", 40),
        v19pen2: arg_i32("--v19pen2", 80),
        v19e2: arg_i32("--v19e2", 2),
        v19deg: arg_i32("--v19deg", 700),
        v19biv: arg_i32("--v19biv", 100),
        v19coef: arg_i32("--v19coef", 100),
        v19bump: arg_i32("--v19bump", 1015),
        v19e3w: arg_i32("--v19e3w", 0),
        v19vord: arg_i32("--v19vord", 0),
        v19umax: arg_i32("--v19umax", 99),
        v19dmin: arg_i32("--v19dmin", 0),
        v18champ: args.iter().any(|a| a == "--v18champ"),
    };
    // Rangos de tuning que llegan a la ruta campeona: bump <= 0 o
    // coeficientes negativos producian pesos inf/NaN y UB en la
    // seleccion (auditoria H1/H2). Se rechazan antes de medir nada.
    // Los equivalentes de la fase 19 (--v19coef/--v19bump/...) se
    // acotan igual: bump_mul <= 2 y coeficientes finitos en f32.
    if v9opts.v14bump <= 0.0 || v9opts.v14bump > 100.0
        || v9opts.v14wcoef < 0.0 || v9opts.v14wcoef > 100.0
        || v9opts.v12bump <= 0 || v9opts.v18bump <= 0
        || v9opts.v19coef <= 0 || v9opts.v19coef > 10000
        || v9opts.v19bump <= 0 || v9opts.v19bump > 2000
        || v9opts.v19deg.abs() > 100000 || v9opts.v19biv.abs() > 100000
        || v9opts.v19e3w.abs() > 100000 || v9opts.v19e2 < 0
        || v9opts.v19umax < 0 || v9opts.v19dmin < 0 {
        eprintln!("error: --v14bump/--v12bump/--v18bump/--v19coef/--v19bump deben ser > 0, --v14wcoef >= 0 y coeficientes --v19* en rango\n{}", USAGE);
        std::process::exit(2);
    }
    let champ_flags = ["--fase7","--fase6","--hpair","--probe","--phase","--act",
        "--lc","--nolc","--degx","--nodegx","--deg2","--nodeg2","--deg","--deg3",
        "--nodirty","--lcv","--mcv","--wdeg","--nowdeg","--lockdepth","--wcoef",
        "--degdepth","--degsolved","--probedepth","--hpairmax","--hpairrounds"];
    let v8_mode = args.iter().any(|a| a == "--v8") || v8logic || v9
        || (!fast && !dpll && !trail && !hb && !count_mode && !logic_mode
            && !triad_mode && !simd_mode
            && !args.iter().any(|a| champ_flags.contains(&a.as_str())));
    // Fase 9 champion is the default; --v8 reproduces fase 8 exactly.
    if v8_mode && !args.iter().any(|a| a == "--v8") && !v8logic {
        v9opts.v9 = true;
    }
    // Fase 6 experiment flags (combinable with the default solver)
    if args.iter().any(|a| a == "--nodirty") {
        DIRTY.store(false, std::sync::atomic::Ordering::Relaxed);
    }
    LCV.store(args.iter().any(|a| a == "--lcv"), std::sync::atomic::Ordering::Relaxed);
    DEG.store(args.iter().any(|a| a == "--deg"), std::sync::atomic::Ordering::Relaxed);
    if args.iter().any(|a| a == "--nodeg2")
        || ((args.iter().any(|a| a == "--deg") || args.iter().any(|a| a == "--deg3"))
            && !args.iter().any(|a| a == "--deg2")) {
        DEG2.store(false, std::sync::atomic::Ordering::Relaxed);
    }
    DEG3.store(args.iter().any(|a| a == "--deg3"), std::sync::atomic::Ordering::Relaxed);
    MCV.store(args.iter().any(|a| a == "--mcv"), std::sync::atomic::Ordering::Relaxed);
    if let Some(v) = args.iter().position(|a| a == "--degdepth")
        .and_then(|i| args.get(i + 1)).and_then(|s| s.parse::<u32>().ok()) {
        DEG_DEPTH.store(v, std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(v) = args.iter().position(|a| a == "--degsolved")
        .and_then(|i| args.get(i + 1)).and_then(|s| s.parse::<u32>().ok()) {
        DEG_SOLVED.store(v, std::sync::atomic::Ordering::Relaxed);
    }
    // Fase 7 champion defaults: --lc --degx --wdeg (wcoef 0.003).
    // --fase6 restores the fase-6 champion for A/B. --hpair/--probe/
    // --phase/--act/--lockdepth remain experiments (see README fase 7).
    {
        let has = |f: &str| args.iter().any(|a| a == f);
        if has("--fase6") {
            LC.store(false, std::sync::atomic::Ordering::Relaxed);
            DEGX.store(false, std::sync::atomic::Ordering::Relaxed);
            WDEG.store(false, std::sync::atomic::Ordering::Relaxed);
            DEG2.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if has("--deg2") {
            DEG2.store(true, std::sync::atomic::Ordering::Relaxed);
            if !has("--degx") { DEGX.store(false, std::sync::atomic::Ordering::Relaxed); }
        }
        if has("--degx") {
            DEGX.store(true, std::sync::atomic::Ordering::Relaxed);
            if !has("--deg2") { DEG2.store(false, std::sync::atomic::Ordering::Relaxed); }
        }
        if has("--nodegx") { DEGX.store(false, std::sync::atomic::Ordering::Relaxed); }
        if has("--wdeg") { WDEG.store(true, std::sync::atomic::Ordering::Relaxed); }
        if has("--nowdeg") { WDEG.store(false, std::sync::atomic::Ordering::Relaxed); }
        if has("--lc") { LC.store(true, std::sync::atomic::Ordering::Relaxed); }
        if has("--nolc") { LC.store(false, std::sync::atomic::Ordering::Relaxed); }
        ACT.store(has("--act"), std::sync::atomic::Ordering::Relaxed);
        PHASE.store(has("--phase"), std::sync::atomic::Ordering::Relaxed);
        HPAIR.store(has("--hpair"), std::sync::atomic::Ordering::Relaxed);
        if has("--probe") {
            PROBE_DEPTH.store(0, std::sync::atomic::Ordering::Relaxed);
        }
        if let Some(v) = args.iter().position(|a| a == "--probedepth")
            .and_then(|i| args.get(i + 1)).and_then(|s| s.parse::<i32>().ok()) {
            PROBE_DEPTH.store(v, std::sync::atomic::Ordering::Relaxed);
        }
        if let Some(v) = args.iter().position(|a| a == "--lockdepth")
            .and_then(|i| args.get(i + 1)).and_then(|s| s.parse::<i32>().ok()) {
            LOCK_DEPTH.store(v, std::sync::atomic::Ordering::Relaxed);
        }
    }
    if let Some(v) = args.iter().position(|a| a == "--hpairmax")
        .and_then(|i| args.get(i + 1)).and_then(|s| s.parse::<u32>().ok()) {
        HPAIR_MAX_SOLVED.store(v, std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(v) = args.iter().position(|a| a == "--hpairrounds")
        .and_then(|i| args.get(i + 1)).and_then(|s| s.parse::<u32>().ok()) {
        HPAIR_ROUNDS.store(v, std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(v) = args.iter().position(|a| a == "--wcoef")
        .and_then(|i| args.get(i + 1)).and_then(|s| s.parse::<f32>().ok()) {
        WCOEF.store(v.to_bits(), std::sync::atomic::Ordering::Relaxed);
    }
    // Fase 17: parse straight into flat [u8;81] rows (first 81 digit/dot
    // cells per line, same semantics as the old Vec<Vec<u8>> + extract
    // in each solver, without per-line allocations or a second copy).
    let mut input: Vec<u8> = Vec::new();
    if let Err(e) = std::io::stdin().read_to_end(&mut input) {
        eprintln!("error: leyendo stdin: {}", e);
        std::process::exit(1);
    }
    let mut flat: Vec<[u8; 81]> = Vec::with_capacity(input.len() / 82 + 1);
    let mut invalid_lines = 0usize;
    for line in input.split(|&b| b == b'\n') {
        let line = if line.last() == Some(&b'\r') { &line[..line.len() - 1] } else { line };
        if line.len() == 81 && line.iter().all(|&b| b.is_ascii_digit() || b == b'.') {
            let mut a = [0u8; 81];
            a.copy_from_slice(line);
            flat.push(a);
        } else {
            let mut a = [0u8; 81];
            let mut idx = 0usize;
            for &ch in line {
                if ch.is_ascii_digit() || ch == b'.' {
                    if idx < 81 { a[idx] = ch; }
                    idx += 1;
                }
            }
            // Exactamente 81 celdas: mas de 81 antes se truncaba en
            // silencio y se resolvia un puzzle distinto del dado.
            if idx == 81 { flat.push(a); }
            else if idx > 0 { invalid_lines += 1; }
        }
    }
    if invalid_lines > 0 {
        eprintln!("aviso: {} línea(s) descartada(s) por no tener 81 celdas", invalid_lines);
    }
    if flat.len().checked_mul(repeat).is_none() {
        eprintln!("error: lote x repeticiones desborda usize");
        std::process::exit(2);
    }
    let n = flat.len();
    let jmode = arg_i32("--jmode", 0);
    let jchunk = arg_i32("--jchunk", 0).max(0) as usize;
    let jorder = arg_i32("--jorder", 0);
    let t0 = Instant::now();
    let mut total_guesses = 0u64;
    let mut solved = 0usize;
    // Fase 17: below ~64 puzzles spawning threads costs more than it
    // saves; run the single-thread path even if -j was requested.
    // El camino paralelo solo implementa el nucleo v8 y el campeon
    // fase 7: con un modo legacy (--count/--fast/...) se corre
    // secuencial con aviso, nunca se sustituye el modo en silencio.
    let legacy_mode = fast || dpll || trail || hb || count_mode
        || logic_mode || triad_mode || simd_mode;
    if threads > 1 && legacy_mode {
        eprintln!("aviso: -j no paraleliza modos legacy; ejecucion secuencial");
    }
    if threads > 1 && !legacy_mode && n * repeat >= 64 {
        let (sv, tg, mut sols) = solve_parallel(&flat, repeat, threads, v8_mode,
            &v9opts, print_sol, jmode, jchunk, jorder);
        solved = sv;
        total_guesses = tg;
        if print_sol {
            sols.sort_unstable_by_key(|(k, _)| *k);
            let mut out = String::new();
            for (_, sol) in &sols { out.push_str(sol); out.push('\n'); }
            use std::io::Write;
            let _ = std::io::stdout().lock().write_all(out.as_bytes());
        }
    } else if v8_mode {
        use std::io::Write;
        let mut stdout = std::io::BufWriter::new(std::io::stdout().lock());
        'outer: for _ in 0..repeat {
            for p in &flat {
                let mut g = 0u64;
                let mut sol = String::new();
                if v8::solve_line(p, &mut g, &v9opts, if print_sol { Some(&mut sol) } else { None }) {
                    solved += 1;
                    if print_sol && writeln!(stdout, "{}", sol).is_err() {
                        break 'outer; // pipe roto: salir sin panic
                    }
                }
                total_guesses += g;
            }
        }
        let _ = stdout.flush();
    } else {
        for _ in 0..repeat {
            for p in &flat {
                let p: &[u8] = p;
                if simd_mode {
                    let mut g=0u64;
                    #[cfg(target_arch = "x86_64")]
                    if simd_solver::solve_puzzle(p,&mut g) { solved+=1; }
                    #[cfg(not(target_arch = "x86_64"))]
                    if let Some(mut st) = parse(p) {
                        if solve(&mut st,&mut g) { solved+=1; }
                    }
                    total_guesses+=g;
                } else if triad_mode {
                    let mut g=0u64;
                    if solve_triad_puzzle(p,&mut g) { solved+=1; }
                    total_guesses+=g;
                } else if count_mode {
                    if let Some(st) = parse(p) {
                        let mut g=0u64;
                        if count_solutions(&st, 2, &mut g)==1 { solved+=1; }
                        total_guesses+=g;
                    }
                } else if logic_mode {
                    if let Some(mut st) = parse(p) {
                        let mut g=0u64;
                        if solve_logic(&mut st,&mut g) { solved+=1; }
                        total_guesses+=g;
                    }
                } else if hb {
                    let mut g = 0u64;
                    if solve_hb_puzzle(p, &mut g) { solved += 1; }
                    total_guesses += g;
                } else if trail {
                    let mut g = 0u64;
                    if solve_trail(p, &mut g) { solved += 1; }
                    total_guesses += g;
                } else if dpll {
                    let mut g = 0u64;
                    if solve_dpll(p, &mut g) { solved += 1; }
                    total_guesses += g;
                } else if fast {
                    let mut g = 0u64;
                    if solve_fast(p, &mut g) { solved += 1; }
                    total_guesses += g;
                } else if let Some(mut st) = parse(p) {
                    let mut g = 0u64;
                    if solve(&mut st, &mut g) {
                        solved += 1;
                        if print_sol {
                            use std::io::Write;
                            let _ = writeln!(std::io::stdout().lock(),
                                             "{}", solution_string(&st));
                        }
                    }
                    total_guesses += g;
                }
            }
        }
    }
    if args.iter().any(|a| a == "--v16stats") { v8::print_stats16(); }
    let dt = t0.elapsed().as_secs_f64();
    let total = n * repeat;
    let (rate, us_per, guesses_per) = if total > 0 && dt > 0.0 {
        (total as f64 / dt, dt * 1e6 / total as f64,
         total_guesses as f64 / total as f64)
    } else { (0.0, 0.0, 0.0) };
    eprintln!("puzzles={} solved={} guesses={} time={:.3}s rate={:.0}/s us_per={:.2} guesses_per={:.1}",
        total, solved, total_guesses, dt, rate, us_per, guesses_per);
}

// ---- Fast solver: used-mask MRV, no candidate array ----
struct Fast { row: [u16;9], col: [u16;9], bx: [u16;9], grid: [u8;81], empty: [u8;81], n_empty: usize }
impl Fast {
    fn solve(&mut self, guesses: &mut u64) -> bool {
        if self.n_empty == 0 { return true; }
        // MRV scan
        let mut best_i = 0usize; let mut best_m = 0u16; let mut best_n = 10u32;
        for i in 0..self.n_empty {
            let c = self.empty[i] as usize;
            let m = FULL & !(self.row[c/9] | self.col[c%9] | self.bx[(c/27)*3 + (c%9)/3]);
            let n = m.count_ones();
            if n == 0 { return false; }
            if n < best_n { best_n = n; best_i = i; best_m = m; if n == 1 { break; } }
        }
        let c = self.empty[best_i] as usize;
        self.n_empty -= 1;
        self.empty[best_i] = self.empty[self.n_empty];
        let (r, co, b) = (c/9, c%9, (c/27)*3 + (c%9)/3);
        let mut m = best_m;
        while m != 0 {
            let bit = m & m.wrapping_neg(); m &= m - 1;
            *guesses += 1;
            self.row[r] |= bit; self.col[co] |= bit; self.bx[b] |= bit;
            self.grid[c] = bit.trailing_zeros() as u8 + 1;
            if self.solve(guesses) { return true; }
            self.row[r] &= !bit; self.col[co] &= !bit; self.bx[b] &= !bit;
        }
        self.empty[self.n_empty] = c as u8;
        self.n_empty += 1;
        false
    }
}
fn solve_fast(p: &[u8], guesses: &mut u64) -> bool {
    let mut f = Fast { row:[0;9], col:[0;9], bx:[0;9], grid:[0;81], empty:[0;81], n_empty:0 };
    let mut idx = 0usize;
    for &ch in p {
        if idx >= 81 { break; }
        match ch {
            b'1'..=b'9' => {
                let bit = 1u16 << (ch - b'1');
                let (r, co, b) = (idx/9, idx%9, (idx/27)*3 + (idx%9)/3);
                if (f.row[r] | f.col[co] | f.bx[b]) & bit != 0 { return false; }
                f.row[r] |= bit; f.col[co] |= bit; f.bx[b] |= bit;
                f.grid[idx] = ch - b'0';
                idx += 1;
            }
            b'0' | b'.' => { f.empty[f.n_empty] = idx as u8; f.n_empty += 1; idx += 1; }
            _ => {}
        }
    }
    idx == 81 && f.solve(guesses)
}

// ---- DPLL incremental unit propagation ----
const fn build_cell_units() -> [[u8;3];81] {
    let mut u = [[0u8;3];81];
    let mut i=0; while i<81 { u[i]=[(i/9) as u8, (9+i%9) as u8, (18+(i/27)*3+(i%9)/3) as u8]; i+=1; }
    u
}
const CELL_UNITS: [[u8;3];81] = build_cell_units();
const fn build_cell_pos() -> [[u8;3];81] {
    let mut u = [[0u8;3];81];
    let mut i=0; while i<81 { let r=i/9; let c=i%9; u[i]=[c as u8, r as u8, ((r%3)*3 + c%3) as u8]; i+=1; }
    u
}
const CELL_POS: [[u8;3];81] = build_cell_pos();

#[derive(Clone,Copy)]
struct Dpll {
    cand: [u16;81],
    pos: [[u16;9];27], // per unit, per digit: mask of positions in unit
    assigned: [u64;2],
    solved: u8,
}
impl Dpll {
    fn new() -> Self { Dpll { cand:[FULL;81], pos:[[0x1FF;9];27], assigned:[0;2], solved:0 } }
    #[inline] fn is_assigned(&self, c: usize) -> bool { self.assigned[c>>6] >> (c&63) & 1 == 1 }
    // queue of (cell, bit) assignments packed u16: cell<<9 | digit
    fn assign_queue(&mut self, cell: usize, bit: u16) -> bool {
        let mut q = [0u16; 729];
        let mut qh=0usize; let mut qt=0usize;
        q[qt] = ((cell as u16) << 4) | bit.trailing_zeros() as u16; qt+=1;
        while qh < qt {
            let code = q[qh]; qh+=1;
            let c = (code >> 4) as usize;
            let d = (code & 15) as usize;
            let b = 1u16 << d;
            if self.cand[c] & b == 0 { return false; }
            if self.is_assigned(c) { continue; }
            self.assigned[c>>6] |= 1u64 << (c&63);
            self.solved += 1;
            // eliminate other digits from c, and b from peers: collect eliminations
            // process eliminations inline with a small stack
            let mut elim = [(0u8,0u8); 128];
            let mut en = 0usize;
            let others = self.cand[c] & !b;
            let mut m = others;
            while m != 0 { let bit2 = m & m.wrapping_neg(); m &= m-1;
                elim[en] = (c as u8, bit2.trailing_zeros() as u8); en+=1; }
            for &p in PEERS[c].iter() {
                if self.cand[p as usize] & b != 0 {
                    elim[en] = (p, d as u8); en+=1;
                }
            }
            for i in 0..en {
                let (ec, ed) = (elim[i].0 as usize, elim[i].1 as usize);
                let eb = 1u16 << ed;
                if self.cand[ec] & eb == 0 { continue; }
                self.cand[ec] &= !eb;
                if self.cand[ec] == 0 { return false; }
                // update pos masks
                for k in 0..3 {
                    let unit = CELL_UNITS[ec][k] as usize;
                    let p = CELL_POS[ec][k];
                    self.pos[unit][ed] &= !(1u16 << p);
                    let pm = self.pos[unit][ed];
                    if pm == 0 { return false; }
                    if pm & (pm-1) == 0 {
                        let hc = UNITS[unit][pm.trailing_zeros() as usize] as usize;
                        if !self.is_assigned(hc) {
                            q[qt] = ((hc as u16) << 4) | ed as u16; qt+=1;
                        }
                    }
                }
                if self.cand[ec] & (self.cand[ec]-1) == 0 && !self.is_assigned(ec) {
                    q[qt] = ((ec as u16) << 4) | self.cand[ec].trailing_zeros() as u16; qt+=1;
                }
            }
        }
        true
    }
    fn solve(&mut self, guesses: &mut u64) -> bool {
        if self.solved == 81 { return true; }
        // MRV cell
        let mut best=usize::MAX; let mut best_n=10u32; let mut best_m=0u16;
        for i in 0..81 {
            if !self.is_assigned(i) {
                let n = self.cand[i].count_ones();
                if n < best_n { best_n=n; best=i; best_m=self.cand[i]; if n==2 { break; } }
            }
        }
        if best==usize::MAX { return true; }
        let mut m = best_m;
        while m != 0 {
            let bit = m & m.wrapping_neg(); m &= m-1;
            *guesses += 1;
            let mut next = *self;
            if next.assign_queue(best, bit) && next.solve(guesses) { *self = next; return true; }
        }
        false
    }
}
fn solve_dpll(p: &[u8], guesses: &mut u64) -> bool {
    let mut st = Dpll::new();
    let mut idx=0usize;
    for &ch in p {
        if idx>=81 { break; }
        match ch {
            b'1'..=b'9' => { if !st.assign_queue(idx, 1u16<<(ch-b'1')) { return false; } idx+=1; }
            b'0'|b'.' => idx+=1,
            _ => {}
        }
    }
    idx==81 && st.solve(guesses)
}

// ---- DPLL with trail undo ----
struct Trail {
    cand: [u16;81],
    pos: [[u16;9];27],
    assigned: [u64;2],
    solved: u8,
    trail: Vec<u32>, // kind<<28 | a<<18 | b<<9 | oldmask ; kind0 cand cell=a ; kind1 pos unit=a digit=b ; kind2 assigned cell=a
}
impl Trail {
    fn new() -> Self { Trail { cand:[FULL;81], pos:[[0x1FF;9];27], assigned:[0;2], solved:0, trail: Vec::with_capacity(8192) } }
    #[inline] fn is_assigned(&self, c: usize) -> bool { self.assigned[c>>6] >> (c&63) & 1 == 1 }
    fn undo(&mut self, checkpoint: usize) {
        while self.trail.len() > checkpoint {
            let e = self.trail.pop().unwrap();
            let kind = e >> 28;
            let a = ((e >> 18) & 0x3FF) as usize;
            let b = ((e >> 9) & 0x1FF) as usize;
            let old = (e & 0x1FF) as u16;
            match kind {
                0 => self.cand[a] = old,
                1 => self.pos[a][b] = old,
                _ => { self.assigned[a>>6] &= !(1u64 << (a&63)); self.solved -= 1; }
            }
        }
    }
    fn assign_queue(&mut self, cell: usize, bit: u16) -> bool {
        let mut q = [0u16; 729];
        let mut qh=0usize; let mut qt=0usize;
        q[qt] = ((cell as u16) << 4) | bit.trailing_zeros() as u16; qt+=1;
        while qh < qt {
            let code = q[qh]; qh+=1;
            let c = (code >> 4) as usize;
            let d = (code & 15) as usize;
            let b = 1u16 << d;
            if self.cand[c] & b == 0 { return false; }
            if self.is_assigned(c) { continue; }
            self.trail.push((2u32<<28) | ((c as u32)<<18));
            self.assigned[c>>6] |= 1u64 << (c&63);
            self.solved += 1;
            let mut elim = [(0u8,0u8); 128];
            let mut en = 0usize;
            let mut m = self.cand[c] & !b;
            while m != 0 { let bit2 = m & m.wrapping_neg(); m &= m-1;
                elim[en] = (c as u8, bit2.trailing_zeros() as u8); en+=1; }
            for &p in PEERS[c].iter() {
                if self.cand[p as usize] & b != 0 { elim[en] = (p, d as u8); en+=1; }
            }
            for i in 0..en {
                let (ec, ed) = (elim[i].0 as usize, elim[i].1 as usize);
                let eb = 1u16 << ed;
                if self.cand[ec] & eb == 0 { continue; }
                self.trail.push(((ec as u32)<<18) | (self.cand[ec] as u32));
                self.cand[ec] &= !eb;
                if self.cand[ec] == 0 { return false; }
                for k in 0..3 {
                    let unit = CELL_UNITS[ec][k] as usize;
                    let p = CELL_POS[ec][k];
                    if self.pos[unit][ed] & (1u16<<p) != 0 {
                        self.trail.push((1u32<<28) | ((unit as u32)<<18) | ((ed as u32)<<9) | (self.pos[unit][ed] as u32));
                        self.pos[unit][ed] &= !(1u16 << p);
                    }
                    let pm = self.pos[unit][ed];
                    if pm == 0 { return false; }
                    if pm & (pm-1) == 0 {
                        let hc = UNITS[unit][pm.trailing_zeros() as usize] as usize;
                        if !self.is_assigned(hc) {
                            q[qt] = ((hc as u16) << 4) | ed as u16; qt+=1;
                        }
                    }
                }
                if self.cand[ec] & (self.cand[ec]-1) == 0 && !self.is_assigned(ec) {
                    q[qt] = ((ec as u16) << 4) | self.cand[ec].trailing_zeros() as u16; qt+=1;
                }
            }
        }
        true
    }
    fn solve(&mut self, guesses: &mut u64) -> bool {
        if self.solved == 81 { return true; }
        let mut best=usize::MAX; let mut best_n=10u32; let mut best_m=0u16;
        for i in 0..81 {
            if !self.is_assigned(i) {
                let n = self.cand[i].count_ones();
                if n < best_n { best_n=n; best=i; best_m=self.cand[i]; if n==2 { break; } }
            }
        }
        if best==usize::MAX { return true; }
        let mut m = best_m;
        while m != 0 {
            let bit = m & m.wrapping_neg(); m &= m-1;
            *guesses += 1;
            let cp = self.trail.len();
            if self.assign_queue(best, bit) && self.solve(guesses) { return true; }
            self.undo(cp);
        }
        false
    }
}
fn solve_trail(p: &[u8], guesses: &mut u64) -> bool {
    let mut st = Trail::new();
    let mut idx=0usize;
    for &ch in p {
        if idx>=81 { break; }
        match ch {
            b'1'..=b'9' => { if !st.assign_queue(idx, 1u16<<(ch-b'1')) { return false; } idx+=1; }
            b'0'|b'.' => idx+=1,
            _ => {}
        }
    }
    idx==81 && st.solve(guesses)
}

// Branch on unit-digit with fewest positions (hidden MRV)
fn solve_hb(st: &mut State, guesses: &mut u64) -> bool {
    if st.solved == 81 { return true; }
    let mut best_n = 10u32;
    let mut best_cells = [0u8;9];
    let mut best_bit = 0u16;
    for unit in UNITS.iter() {
        for d in 0..9 {
            let bit = 1u16<<d;
            let mut cnt=0u32; let mut cells=[0u8;9];
            for &c in unit.iter() {
                if st.cand[c as usize] & bit != 0 && st.cand[c as usize] != bit {
                    cells[cnt as usize]=c; cnt+=1;
                }
            }
            if cnt>=2 && cnt<best_n {
                best_n=cnt; best_cells=cells; best_bit=bit;
                if cnt==2 { break; }
            }
        }
        if best_n==2 { break; }
    }
    if best_n==10 { return st.solved==81; }
    for i in 0..best_n as usize {
        *guesses += 1;
        let mut next = *st;
        if next.assign(best_cells[i] as usize, best_bit) && next.propagate_full(false) && solve_hb(&mut next, guesses) {
            *st = next; return true;
        }
    }
    false
}
fn solve_hb_puzzle(p: &[u8], guesses: &mut u64) -> bool {
    if let Some(mut st) = parse(p) { solve_hb(&mut st, guesses) } else { false }
}

// ---- Categories: counting (cap 2) and fewest-guesses logic mode ----
fn count_solutions(st: &State, cap: u32, guesses: &mut u64) -> u32 {
    if st.solved == 81 { return 1; }
    let mut best=usize::MAX; let mut best_n=10u32; let mut best_m=0u16;
    for i in 0..81 {
        let n = st.cand[i].count_ones();
        if n>1 && n<best_n { best_n=n; best=i; best_m=st.cand[i]; if n==2 {break;} }
    }
    if best==usize::MAX { return if st.solved==81 {1} else {0}; }
    let mut total=0u32; let mut m=best_m;
    while m!=0 {
        let bit=m & m.wrapping_neg(); m&=m-1;
        *guesses+=1;
        let mut next=*st;
        if next.assign(best,bit) && next.propagate_full(false) {
            total += count_solutions(&next, cap, guesses);
            if total>=cap { return total; }
        }
    }
    total
}
fn solve_logic(st: &mut State, guesses: &mut u64) -> bool {
    if st.solved==81 { return true; }
    let mut best=usize::MAX; let mut best_n=10u32; let mut best_m=0u16;
    for i in 0..81 {
        let n=st.cand[i].count_ones();
        if n>1 && n<best_n { best_n=n; best=i; best_m=st.cand[i]; if n==2 {break;} }
    }
    if best==usize::MAX { return st.solved==81; }
    let mut m=best_m;
    while m!=0 {
        let bit=m & m.wrapping_neg(); m&=m-1;
        *guesses+=1;
        let mut next=*st;
        if next.assign(best,bit) && next.propagate_full(true) && solve_logic(&mut next,guesses) {
            *st=next; return true;
        }
    }
    false
}

// Triad propagation localized to touched units (box-line / line-box locked candidates)
impl State {
    fn triads_touched(&mut self) -> Result<bool, ()> {
        let mut progress = false;
        let touched = self.touched;
        self.touched = 0;
        // boxes touched: units 18..27
        for b in 0..9 {
            if touched >> (18 + b) & 1 == 0 { continue; }
            let br = (b / 3) * 3; let bc = (b % 3) * 3;
            for d in 0..9 {
                let bit = 1u16 << d;
                let mut rows = 0u16; let mut cols = 0u16; let mut cnt = 0;
                for dr in 0..3 { for dc in 0..3 {
                    let c = (br + dr) * 9 + bc + dc;
                    if self.cand[c] & bit != 0 { rows |= 1 << dr; cols |= 1 << dc; cnt += 1; }
                }}
                if cnt == 0 { return Err(()); }
                if cnt > 1 {
                    if rows & (rows - 1) == 0 {
                        let r = br + rows.trailing_zeros() as usize;
                        for c in 0..9 { if c / 3 != b % 3 {
                            if self.eliminate(r * 9 + c, bit)? { progress = true; }
                        }}
                    }
                    if cols & (cols - 1) == 0 {
                        let c = bc + cols.trailing_zeros() as usize;
                        for r in 0..9 { if r / 3 != b / 3 {
                            if self.eliminate(r * 9 + c, bit)? { progress = true; }
                        }}
                    }
                }
            }
        }
        // rows touched: units 0..9 ; cols 9..18
        for r in 0..9 {
            if touched >> r & 1 == 0 { continue; }
            for d in 0..9 {
                let bit = 1u16 << d;
                let mut boxes = 0u16; let mut cnt = 0;
                for c in 0..9 { if self.cand[r*9+c] & bit != 0 { boxes |= 1 << (c/3); cnt += 1; } }
                if cnt == 0 { return Err(()); }
                if cnt > 1 && boxes & (boxes - 1) == 0 {
                    let bc = boxes.trailing_zeros() as usize * 3;
                    let br = (r / 3) * 3;
                    for dr in 0..3 { if br + dr != r {
                        for dc in 0..3 {
                            if self.eliminate((br+dr)*9 + bc + dc, bit)? { progress = true; }
                        }
                    }}
                }
            }
        }
        for c in 0..9 {
            if touched >> (9 + c) & 1 == 0 { continue; }
            for d in 0..9 {
                let bit = 1u16 << d;
                let mut boxes = 0u16; let mut cnt = 0;
                for r in 0..9 { if self.cand[r*9+c] & bit != 0 { boxes |= 1 << (r/3); cnt += 1; } }
                if cnt == 0 { return Err(()); }
                if cnt > 1 && boxes & (boxes - 1) == 0 {
                    let br = boxes.trailing_zeros() as usize * 3;
                    let bc = (c / 3) * 3;
                    for dc in 0..3 { if bc + dc != c {
                        for dr in 0..3 {
                            if self.eliminate((br+dr)*9 + bc + dc, bit)? { progress = true; }
                        }
                    }}
                }
            }
        }
        Ok(progress)
    }
    fn propagate_triad(&mut self) -> bool {
        loop {
            if !self.hidden_singles() { return false; }
            match self.triads_touched() {
                Err(()) => return false,
                Ok(false) => {
                    if self.touched == 0 { return true; }
                }
                Ok(true) => continue,
            }
        }
    }
}
fn solve_triad(st: &mut State, guesses: &mut u64) -> bool { solve_triad_d(st,guesses,0) }
fn solve_triad_d(st: &mut State, guesses: &mut u64, depth: u32) -> bool {
    if st.solved == 81 { return true; }
    let mut best=usize::MAX; let mut best_n=10u32; let mut best_m=0u16;
    for i in 0..81 {
        let n=st.cand[i].count_ones();
        if n>1 && n<best_n { best_n=n; best=i; best_m=st.cand[i]; if n==2 {break;} }
    }
    if best==usize::MAX { return st.solved==81; }
    let mut m=best_m;
    while m!=0 {
        let bit=m & m.wrapping_neg(); m&=m-1;
        *guesses+=1;
        let mut next=*st;
        if next.assign(best,bit) && (if depth<1 { next.propagate_triad() } else { next.propagate_full(false) }) && solve_triad_d(&mut next,guesses,depth+1) {
            *st=next; return true;
        }
    }
    false
}
fn solve_triad_puzzle(p: &[u8], guesses: &mut u64) -> bool {
    // parse with triad propagation at root too
    let mut st = State::new();
    let mut idx=0usize;
    for &ch in p {
        if idx>=81 { break; }
        match ch {
            b'1'..=b'9' => { if !st.assign(idx, 1u16<<(ch-b'1')) { return false; } idx+=1; }
            b'0'|b'.' => idx+=1,
            _ => {}
        }
    }
    idx==81 && st.propagate_triad() && solve_triad(&mut st, guesses)
}

// ---- SIMD solver: AVX2 peer elimination over padded candidate array ----
#[cfg(target_arch = "x86_64")]
mod simd_solver {
    use super::*;
    use std::arch::x86_64::*;
    use std::sync::OnceLock;

    #[derive(Clone, Copy)]
    pub struct SState { pub cand: [u16; 96], pub solved: u8, pub assigned: [u64;2] }
    fn peer_masks() -> &'static [[u16; 96]; 81] {
        static M: OnceLock<[[u16; 96]; 81]> = OnceLock::new();
        M.get_or_init(|| {
            let mut m = [[0u16; 96]; 81];
            for cell in 0..81 {
                for &p in PEERS[cell].iter() { m[cell][p as usize] = 0xFFFF; }
            }
            m
        })
    }
    impl SState {
        pub fn new() -> Self { let mut c=[0u16;96]; for i in 0..81 {c[i]=FULL;} SState{cand:c,solved:0,assigned:[0;2]} }
        #[target_feature(enable="avx512bw,avx512f")]
        unsafe fn eliminate_peers(&mut self, cell: usize, bit: u16) {
            let masks = peer_masks();
            let b = _mm512_set1_epi16(bit as i16);
            for chunk in 0..3 {
                let off = chunk*32;
                let cand = _mm512_loadu_si512(self.cand.as_ptr().add(off) as *const __m512i);
                let mask = _mm512_loadu_si512(masks[cell].as_ptr().add(off) as *const __m512i);
                let elim = _mm512_and_si512(mask, b);
                let new = _mm512_andnot_si512(elim, cand);
                _mm512_storeu_si512(self.cand.as_mut_ptr().add(off) as *mut __m512i, new);
            }
        }
        pub fn assign(&mut self, cell: usize, bit: u16) -> bool {
            // Cola acotada: cada celda entra como mucho una vez
            // (marca inqueue), asi qt <= 81 y nunca desborda. Antes
            // los duplicados podian pasar de 512 (panic) y el
            // desbordamiento devolvia false en silencio.
            let mut queue = [(0usize,0u16); 81];
            let mut inqueue = [false; 81];
            let mut qh=0usize; let mut qt=0usize;
            queue[qt]=(cell,bit); qt+=1; inqueue[cell]=true;
            while qh<qt {
                let (c,b)=queue[qh]; qh+=1;
                if self.assigned[c/64] >> (c%64) & 1 == 1 {
                    if self.cand[c]==b { continue; } else { return false; }
                }
                let m=self.cand[c];
                if m & b == 0 { return false; }
                self.cand[c]=b; self.solved+=1;
                self.assigned[c/64] |= 1u64 << (c%64);
                // eliminate_peers exige AVX-512BW+F: sin deteccion en
                // runtime, un binario compilado con target-cpu=native
                // en una maquina con AVX-512 crashea (SIGILL) en otra
                // sin el. Fallback escalar equivalente.
                if std::is_x86_feature_detected!("avx512bw")
                    && std::is_x86_feature_detected!("avx512f") {
                    unsafe { self.eliminate_peers(c,b); }
                } else {
                    for &pp in PEERS[c].iter() { self.cand[pp as usize] &= !b; }
                }
                for &pp in PEERS[c].iter() {
                    let p=pp as usize;
                    let pm=self.cand[p];
                    if pm==0 { return false; }
                    if pm & (pm-1)==0 && self.assigned[p/64] >> (p%64) & 1 == 0
                        && !inqueue[p] {
                        queue[qt]=(p,pm); qt+=1; inqueue[p]=true;
                    }
                }
            }
            true
        }
        pub fn hidden_singles(&mut self) -> bool {
            loop {
                let mut progress=false;
                for unit in UNITS.iter() {
                    let mut once=0u16; let mut twice=0u16;
                    for &cc in unit.iter() { let m=self.cand[cc as usize]; twice|=once&m; once|=m; }
                    if once!=FULL { return false; }
                    let hidden=once & !twice;
                    if hidden!=0 {
                        for &cc in unit.iter() {
                            let c=cc as usize;
                            let m=self.cand[c];
                            if m & hidden != 0 && m & (m-1)!=0 {
                                let bit=m & hidden;
                                if bit & (bit-1)!=0 { return false; }
                                if !self.assign(c,bit) { return false; }
                                progress=true;
                            }
                        }
                    }
                }
                if !progress { return true; }
            }
        }
    }
    pub fn solve(st:&mut SState, guesses:&mut u64)->bool{
        if st.solved==81 { return true; }
        let mut best=usize::MAX; let mut best_n=10u32; let mut best_m=0u16;
        for i in 0..81 { let n=st.cand[i].count_ones(); if n>1 && n<best_n {best_n=n;best=i;best_m=st.cand[i]; if n==2 {break;}} }
        if best==usize::MAX { return st.solved==81; }
        let mut m=best_m;
        while m!=0 { let bit=m&m.wrapping_neg(); m&=m-1; *guesses+=1;
            let mut next=*st;
            if next.assign(best,bit) && next.hidden_singles() && solve(&mut next,guesses) { *st=next; return true; }
        }
        false
    }
    pub fn solve_puzzle(p:&[u8], guesses:&mut u64)->bool{
        let mut st=SState::new(); let mut idx=0usize;
        for &ch in p { if idx>=81 {break;} match ch {
            b'1'..=b'9'=>{ if !st.assign(idx,1u16<<(ch-b'1')) {return false;} idx+=1; }
            b'0'|b'.'=>idx+=1, _=>{}
        }}
        idx==81 && st.hidden_singles() && solve(&mut st,guesses)
    }
}

// ---- Fase 8: digit-bitboard core (--v8, default; --fase7 = previous champion) ----
// State B[d]: u128 candidate cells per digit (+ solved bit stays in B[d]),
// U: u128 unresolved cells. Propagation by set operations: naked singles
// via once/twice over the 9 boards, hidden singles and locked candidates
// (pointing) only on dirty (unit,digit) pairs. Branching on bivalue cells
// (exactly-2 via once/twice/thrice) with degree tie-break (unresolved
// peers, popcount). Implemented from concepts; see README fase 8 and
// proto-digit/ for the standalone prototype with ablation flags.
mod v8 {
// SAFETY (get_unchecked en este modulo): todos los indices salen de
// trailing_zeros de mascaras contenidas en ALL (81 bits) -> celda < 81;
// digitos d < 9 por bucle; matrices de banda de 9 bits -> indice < 512
// en MATCH_SUP/MATCH_UNSUP; triadas h*9+t y s*9+t con h,s,t < 3 -> < 27;
// cajas i < 9 porque las mascaras dirty solo llevan 9 bits. Las tablas
// indexadas (BIT, PEER, BOX_BIT9, ...) tienen 81 entradas. Si un cambio
// futuro rompe alguno de estos invariantes, los get_unchecked dejan de
// ser validos: revisar este comentario antes de tocar la propagacion.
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
const fn build_box_bits() -> ([u32; 81], [u32; 81]) {
    let mut bb = [0u32; 81];
    let mut ab = [0u32; 81];
    let mut c = 0usize;
    while c < 81 {
        bb[c] = 1u32 << (18 + BOX_OF[c] as usize);
        ab[c] = AFFECTED[c] & 0x7fc0000;
        c += 1;
    }
    (bb, ab)
}
const BOX_BIT: [u32; 81] = build_box_bits().0;
const AFFECTED_BOX: [u32; 81] = build_box_bits().1;
const fn build_box_bits9() -> ([u32; 81], [u32; 81]) {
    let mut bb = [0u32; 81];
    let mut ab = [0u32; 81];
    let mut c = 0usize;
    while c < 81 {
        bb[c] = BOX_BIT[c] >> 18;
        ab[c] = AFFECTED_BOX[c] >> 18;
        c += 1;
    }
    (bb, ab)
}
const BOX_BIT9: [u32; 81] = build_box_bits9().0;
const AFFECTED_BOX9: [u32; 81] = build_box_bits9().1;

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

// ---- Fase 9: band matching (proto-band concept on digit bitboards) ----
// For each horizontal band (3 rows) / vertical stack (3 cols) and digit,
// the 3x3 triad-presence matrix must contain a perfect matching (one of
// the 6 permutations row->box-col / box-row->col); triads in no matching
// lose the digit. Presence includes the solved bit, which stays in B[d].
// Matrices are gathered from B[d] with PEXT: with x = bd|bd>>1|bd>>2,
// bit s of x says whether the horizontal triad starting at cell s holds
// the digit; with y = bd|bd>>9|bd>>18, bit p says the same for the
// vertical triad starting at p.
const fn build_triads() -> ([u128; 27], [u128; 27]) {
    let mut th = [0u128; 27]; // [(band*3+dr)*3+bc]
    let mut tv = [0u128; 27]; // [(stack*3+br)*3+dc]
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

const PERMS: [[usize; 3]; 6] = [
    [0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0],
];
/// MATCH_SUP[mat] = union of triads belonging to some perfect matching.
const fn build_match_sup() -> [u16; 512] {
    let mut sup = [0u16; 512];
    let mut mask = 0usize;
    while mask < 512 {
        let mut s = 0u16;
        let mut pi = 0;
        while pi < 6 {
            let p = PERMS[pi];
            let bits = (1u16 << p[0]) | (1u16 << (3 + p[1])) | (1u16 << (6 + p[2]));
            if mask as u16 & bits == bits {
                s |= bits;
            }
            pi += 1;
        }
        sup[mask] = s;
        mask += 1;
    }
    sup
}
const MATCH_SUP: [u16; 512] = build_match_sup();
/// MATCH_CNT[mat] = number of perfect matchings of the matrix.
const fn build_match_cnt() -> [u8; 512] {
    let mut cnt = [0u8; 512];
    let mut mask = 0usize;
    while mask < 512 {
        let mut n = 0u8;
        let mut pi = 0;
        while pi < 6 {
            let p = PERMS[pi];
            let bits = (1u16 << p[0]) | (1u16 << (3 + p[1])) | (1u16 << (6 + p[2]));
            if mask as u16 & bits == bits {
                n += 1;
            }
            pi += 1;
        }
        cnt[mask] = n;
        mask += 1;
    }
    cnt
}
const MATCH_CNT: [u8; 512] = build_match_cnt();
const fn build_band_masks() -> ([u128; 3], [u128; 3]) {
    let mut bm = [0u128; 3];
    let mut sm = [0u128; 3];
    let mut i = 0usize;
    while i < 3 {
        bm[i] = ROW[i * 3] | ROW[i * 3 + 1] | ROW[i * 3 + 2];
        sm[i] = COL[i * 3] | COL[i * 3 + 1] | COL[i * 3 + 2];
        i += 1;
    }
    (bm, sm)
}
const BAND_MASK: [u128; 3] = build_band_masks().0;
const STACK_MASK: [u128; 3] = build_band_masks().1;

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

/// Triad-presence matrices of digit board bd: [H band0..2, V stack0..2],
/// bit dr*3+bc (H) / br*3+dc (V).
#[inline(always)]
fn band_mats(bd: u128) -> [u16; 6] {
    let x = bd | (bd >> 1) | (bd >> 2);
    let y = bd | (bd >> 9) | (bd >> 18);
    let (xl, xh, yl) = (x as u64, (x >> 64) as u64, y as u64);
    // H band h: triad starts at 27h + 9dr + 3bc.
    // V stack s: triad starts at 27br + 3s + dc (all < 64).
    [
        pext64(xl, 0x0000_0000_0124_9249) as u16, // 0,3,6,9,...,24
        pext64(xl, 0x0009_2492_4800_0000) as u16, // 27,30,...,51
        (pext64(xl, 0x9240_0000_0000_0000) | (pext64(xh, 0x0000_0000_0000_4924) << 4)) as u16,
        pext64(yl, 0x01C0_0000_3800_0007) as u16, // s=0: 0-2,27-29,54-56
        pext64(yl, 0x0E00_0001_C000_0038) as u16, // s=1: 3-5,30-32,57-59
        pext64(yl, 0x7000_000E_0000_01C0) as u16, // s=2: 6-8,33-35,60-62
    ]
}

#[inline(always)]
fn band_mats10(bd: u128) -> [u16; 6] {
    // Fase 10: 3 PEXT instead of 7. All 27 H triad starts in board order
    // are exactly [band0 mat | band1 mat | band2 mat] (9 bits each); all
    // 27 V starts are in the low 64 bits ordered by (box-row, stack, dc),
    // so each stack matrix is three 3-bit chunks 9 bits apart.
    let x = bd | (bd >> 1) | (bd >> 2);
    let y = bd | (bd >> 9) | (bd >> 18);
    let (xl, xh, yl) = (x as u64, (x >> 64) as u64, y as u64);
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
    hidden_kind: u8, // 0 = all units, 1 = boxes only
    locked_depth: i32,
    locked_kind: u8,
    pairs_depth: i32,
    pairs_kind: u8,
    pairs_iters: u32,
    branch: u8,
    dorder: u8,
    dirty: bool,
    band_depth: i32, // -1 = band matching off
    band_kind: u8,   // bit0 = horizontal bands, bit1 = vertical stacks
    band_mode: u8,   // 0 = full scan, 1 = dirty (band,digit) only, 2 = full fixpoint
    triad_depth: i32,
}

/// Marca sucias las unidades que intersectan `cells` para el digito d.
#[inline(always)]
fn mark_cells(st: &mut State, cfg: &Cfg, locked_dirty: &mut [u32; 9], d: usize, mut cells: u128) {
    let mut m = 0u32;
    while cells != 0 {
        let c = cells.trailing_zeros() as usize;
        cells &= cells - 1;
        m |= UNITS_OF[c];
    }
    if cfg.hidden_kind == 1 {
        m &= 0x7fc0000;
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
                            mark_cells(st, cfg, locked_dirty, d, elim);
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
                            mark_cells(st, cfg, locked_dirty, d, elim);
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
                            mark_cells(st, cfg, locked_dirty, d, elim);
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
                            mark_cells(st, cfg, locked_dirty, d, elim);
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
    if cfg.pairs_kind == 4 {
        // Hidden pairs in dirty boxes only (fase 9): two digits with the
        // same two candidate cells in a box lose all other digits there.
        let mut boxes = unit_mask >> 18 & 0x1ff;
        while boxes != 0 {
            let bx = boxes.trailing_zeros() as usize;
            boxes &= boxes - 1;
            let box_u = BOX[bx] & u;
            let mut dig = [0usize; 9];
            let mut cells_of = [0u128; 9];
            let mut nh = 0usize;
            for d in 0..9 {
                if st.solved_units[d] >> (18 + bx) & 1 != 0 {
                    continue;
                }
                let m = st.b[d] & box_u;
                if m.count_ones() == 2 {
                    dig[nh] = d;
                    cells_of[nh] = m;
                    nh += 1;
                }
            }
            for i in 0..nh {
                for j in i + 1..nh {
                    if cells_of[i] != cells_of[j] {
                        continue;
                    }
                    for d3 in 0..9 {
                        if d3 != dig[i] && d3 != dig[j] {
                            let elim = st.b[d3] & cells_of[i];
                            if elim != 0 {
                                st.b[d3] &= !elim;
                                changed = true;
                                if cfg.dirty {
                                    mark_cells(st, cfg, locked_dirty, d3, elim);
                                }
                            }
                        }
                    }
                }
            }
        }
        return changed;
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
                                mark_cells(st, cfg, locked_dirty, d, elim);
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
                                    mark_cells(st, cfg, locked_dirty, d3, elim);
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

/// Matching de banda para un digito: poda triadas sin matching perfecto.
/// None = contradiccion (sin matching), Some(changed).
#[inline]
fn band_digit(
    st: &mut State,
    cfg: &Cfg,
    locked_dirty: &mut [u32; 9],
    d: usize,
    want_h: u8,
    want_v: u8,
) -> Option<bool> {
    let mut bd = st.b[d];
    let mats = band_mats(bd);
    let mut changed = false;
    for h in 0..3 {
        if want_h >> h & 1 == 0 {
            continue;
        }
        let mat = mats[h];
        let sup = MATCH_SUP[mat as usize];
        if sup == 0 {
            return None;
        }
        let mut unsup = mat & !sup;
        while unsup != 0 {
            let t = unsup.trailing_zeros() as usize;
            unsup &= unsup - 1;
            let elim = bd & st.u & TRIAD_H[h * 9 + t];
            if elim != 0 {
                bd &= !elim;
                changed = true;
                st.b[d] = bd;
                mark_cells(st, cfg, locked_dirty, d, elim);
            }
        }
    }
    for s in 0..3 {
        if want_v >> s & 1 == 0 {
            continue;
        }
        let mat = mats[3 + s];
        let sup = MATCH_SUP[mat as usize];
        if sup == 0 {
            return None;
        }
        let mut unsup = mat & !sup;
        while unsup != 0 {
            let t = unsup.trailing_zeros() as usize;
            unsup &= unsup - 1;
            let elim = bd & st.u & TRIAD_V[s * 9 + t];
            if elim != 0 {
                bd &= !elim;
                changed = true;
                st.b[d] = bd;
                mark_cells(st, cfg, locked_dirty, d, elim);
            }
        }
    }
    st.b[d] = bd;
    Some(changed)
}

/// Band/stack matching: escaneo completo de las 54 (banda,digito) con
/// PEXT (el dirty tracking por (banda,digito) se probo y fue mas lento:
/// el marcado en assign/mark_cells y la reevaluacion por digito cuestan
/// mas que los ~63 PEXT del escaneo completo). Mode 2 repite a punto
/// fijo dentro del escaneo. None = contradiccion, Some(changed).
#[inline]
fn band_scan(st: &mut State, cfg: &Cfg, locked_dirty: &mut [u32; 9]) -> Option<bool> {
    let mut changed = false;
    let want_h = if cfg.band_kind & 1 != 0 { 0b111 } else { 0 };
    let want_v = if cfg.band_kind & 2 != 0 { 0b111 } else { 0 };
    loop {
        let mut pass_changed = false;
        for d in 0..9 {
            if st.solved_units[d] == ALL_UNITS {
                continue; // digit placed everywhere: mat is a perm
            }
            pass_changed |= band_digit(st, cfg, locked_dirty, d, want_h, want_v)?;
        }
        changed |= pass_changed;
        if cfg.band_mode != 2 || !pass_changed {
            break;
        }
    }
    Some(changed)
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
                } & !st.solved_units[d]
                    & if cfg.hidden_kind == 1 { 0x7fc0000 } else { ALL_UNITS };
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
        // Band matching (fase 9): subsume locked pointing/claiming
        if depth <= cfg.band_depth {
            match band_scan(st, cfg, &mut locked_dirty) {
                None => return false,
                Some(true) => continue,
                Some(false) => {}
            }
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

/// Ramificacion por triada (fase 9, branch 8/9/10): digito confinado a
/// exactamente dos triadas de una fila/columna; cada hijo lo elimina de
/// una de ellas (el matching deriva el resto del lock). Devuelve
/// (digito, elim_a, elim_b). Modo 8: primer candidato en orden de grupo
/// (banda y stack alternados, como el tie=40 de proto-band); modo 9:
/// menor numero total de celdas candidatas en ambas triadas.
fn find_triad_branch(st: &State, cfg: &Cfg) -> Option<(usize, u128, u128)> {
    let mut mats = [[0u16; 6]; 9];
    for d in 0..9 {
        mats[d] = band_mats(st.b[d]);
    }
    if cfg.branch == 9 {
        let mut best: Option<(u32, usize, u128, u128)> = None;
        for h in 0..3 {
            for d in 0..9 {
                let mat = mats[d][h];
                for dr in 0..3 {
                    let row_bits = (mat >> (dr * 3)) & 0x7;
                    if row_bits.count_ones() == 2 {
                        let b0 = row_bits.trailing_zeros() as usize;
                        let b1 = (row_bits & (row_bits - 1)).trailing_zeros() as usize;
                        let ta = TRIAD_H[h * 9 + dr * 3 + b0];
                        let tb = TRIAD_H[h * 9 + dr * 3 + b1];
                        let score = (st.b[d] & st.u & (ta | tb)).count_ones();
                        if best.map_or(true, |(bs, _, _, _)| score < bs) {
                            best = Some((score, d, st.b[d] & st.u & tb, st.b[d] & st.u & ta));
                        }
                    }
                }
            }
        }
        for s in 0..3 {
            for d in 0..9 {
                let mat = mats[d][3 + s];
                for dc in 0..3 {
                    let col_bits = ((mat >> dc) & 1)
                        | (((mat >> (3 + dc)) & 1) << 1)
                        | (((mat >> (6 + dc)) & 1) << 2);
                    if col_bits.count_ones() == 2 {
                        let b0 = col_bits.trailing_zeros() as usize;
                        let b1 = (col_bits & (col_bits - 1)).trailing_zeros() as usize;
                        let ta = TRIAD_V[s * 9 + b0 * 3 + dc];
                        let tb = TRIAD_V[s * 9 + b1 * 3 + dc];
                        let score = (st.b[d] & st.u & (ta | tb)).count_ones();
                        if best.map_or(true, |(bs, _, _, _)| score < bs) {
                            best = Some((score, d, st.b[d] & st.u & tb, st.b[d] & st.u & ta));
                        }
                    }
                }
            }
        }
        return best.map(|(_, d, ea, eb)| (d, ea, eb));
    }
    for grp in 0..3 {
        for dr in 0..3 {
            for d in 0..9 {
                let row_bits = (mats[d][grp] >> (dr * 3)) & 0x7;
                if row_bits.count_ones() == 2 {
                    let b0 = row_bits.trailing_zeros() as usize;
                    let b1 = (row_bits & (row_bits - 1)).trailing_zeros() as usize;
                    let ta = TRIAD_H[grp * 9 + dr * 3 + b0];
                    let tb = TRIAD_H[grp * 9 + dr * 3 + b1];
                    return Some((d, st.b[d] & st.u & tb, st.b[d] & st.u & ta));
                }
            }
        }
        for dc in 0..3 {
            for d in 0..9 {
                let mat = mats[d][3 + grp];
                let col_bits = ((mat >> dc) & 1)
                    | (((mat >> (3 + dc)) & 1) << 1)
                    | (((mat >> (6 + dc)) & 1) << 2);
                if col_bits.count_ones() == 2 {
                    let b0 = col_bits.trailing_zeros() as usize;
                    let b1 = (col_bits & (col_bits - 1)).trailing_zeros() as usize;
                    let ta = TRIAD_V[grp * 9 + b0 * 3 + dc];
                    let tb = TRIAD_V[grp * 9 + b1 * 3 + dc];
                    return Some((d, st.b[d] & st.u & tb, st.b[d] & st.u & ta));
                }
            }
        }
    }
    None
}

/// Ramificacion por configuracion de banda (branch 11): (banda,digito)
/// con menos matchings perfectos (>=2); un hijo por permutacion.
fn find_band_branch(st: &State) -> Option<(usize, [u128; 6], usize)> {
    let mut best: Option<(u8, usize, [u128; 6], usize)> = None;
    for d in 0..9 {
        let mats = band_mats(st.b[d]);
        for h in 0..3 {
            let mat = mats[h];
            let cnt = MATCH_CNT[mat as usize];
            if cnt >= 2 && best.map_or(true, |(bc, _, _, _)| cnt < bc) {
                let mut elims = [0u128; 6];
                let mut n = 0usize;
                for p in PERMS {
                    let bits = (1u16 << p[0]) | (1u16 << (3 + p[1])) | (1u16 << (6 + p[2]));
                    if mat & bits == bits {
                        let keep = TRIAD_H[h * 9 + p[0]]
                            | TRIAD_H[h * 9 + 3 + p[1]]
                            | TRIAD_H[h * 9 + 6 + p[2]];
                        elims[n] = st.b[d] & st.u & BAND_MASK[h] & !keep;
                        n += 1;
                    }
                }
                best = Some((cnt, d, elims, n));
            }
        }
        for s in 0..3 {
            let mat = mats[3 + s];
            let cnt = MATCH_CNT[mat as usize];
            if cnt >= 2 && best.map_or(true, |(bc, _, _, _)| cnt < bc) {
                let mut elims = [0u128; 6];
                let mut n = 0usize;
                for p in PERMS {
                    let bits = (1u16 << p[0]) | (1u16 << (3 + p[1])) | (1u16 << (6 + p[2]));
                    if mat & bits == bits {
                        let keep = TRIAD_V[s * 9 + p[0]]
                            | TRIAD_V[s * 9 + 3 + p[1]]
                            | TRIAD_V[s * 9 + 6 + p[2]];
                        elims[n] = st.b[d] & st.u & STACK_MASK[s] & !keep;
                        n += 1;
                    }
                }
                best = Some((cnt, d, elims, n));
            }
        }
    }
    best.map(|(_, d, elims, n)| (d, elims, n))
}

fn solve(mut st: State, cfg: &Cfg, depth: i32, guesses: &mut u64) -> Option<State> {
    if !propagate(&mut st, cfg, depth) {
        return None;
    }
    if st.u == 0 {
        return Some(st);
    }
    if cfg.branch >= 8 && depth <= cfg.triad_depth {
        if cfg.branch == 11 {
            if let Some((d, elims, n)) = find_band_branch(&st) {
                for i in 0..n {
                    *guesses += 1;
                    let mut child = st;
                    child.b[d] &= !elims[i];
                    let mut dummy = [0u32; 9];
                    mark_cells(&mut child, cfg, &mut dummy, d, elims[i]);
                    if let Some(sol) = solve(child, cfg, depth + 1, guesses) {
                        return Some(sol);
                    }
                }
                return None;
            }
        } else {
            // branch 10: triada solo si no hay celda bivaluada
            let use_triad = if cfg.branch == 10 {
                let (mut once, mut twice, mut thrice) = (0u128, 0u128, 0u128);
                for d in 0..9 {
                    let m = st.b[d] & st.u;
                    thrice |= twice & m;
                    twice |= once & m;
                    once |= m;
                }
                st.u & twice & !thrice == 0
            } else {
                true
            };
            if use_triad {
                if let Some((d, ea, eb)) = find_triad_branch(&st, cfg) {
                    for elim in [ea, eb] {
                        *guesses += 1;
                        let mut child = st;
                        child.b[d] &= !elim;
                        let mut dummy = [0u32; 9];
                        mark_cells(&mut child, cfg, &mut dummy, d, elim);
                        if let Some(sol) = solve(child, cfg, depth + 1, guesses) {
                            return Some(sol);
                        }
                    }
                    return None;
                }
            }
        }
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
        12 => {
            // Grado aproximado: no resueltas en fila+columna+caja
            // (27 popcounts una vez, luego 3 sumas por celda).
            let mut unit_u = [0i64; 27];
            for i in 0..27 {
                unit_u[i] = (UNIT[i] & st.u).count_ones() as i64;
            }
            let mut best = usize::MAX;
            let mut best_score = -1i64;
            let mut m = cand;
            while m != 0 {
                let c = m.trailing_zeros() as usize;
                m &= m - 1;
                let score = unit_u[ROW_OF[c] as usize]
                    + unit_u[9 + COL_OF[c] as usize]
                    + unit_u[18 + BOX_OF[c] as usize];
                if score > best_score {
                    best_score = score;
                    best = c;
                }
            }
            best
        }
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



// ---- Fase 10: specialized hot path (champion semantics, no cfg branches) ----
// Same propagation as fase 9 champion: naked singles, hidden singles in
// boxes only, band matching full scan, bivalue branch with degree
// tie-break. --v9 reproduces the fase 9 generic path. get_unchecked
// indices are cells (<81, from trailing_zeros of 81-bit boards), unit
// indices 18..27 (dirty box bits), triad indices (<27) and 9-bit
// matching matrices (<512).
const fn build_bit() -> [u128; 81] {
    let mut t = [0u128; 81];
    let mut c = 0usize;
    while c < 81 {
        t[c] = 1u128 << c;
        c += 1;
    }
    t
}
const BIT: [u128; 81] = build_bit();

/// Fase 11: smaller state for the v10 path (dirty masks are box bits
/// 0..8 in u16, no pairs_dirty): 224 B vs 240 B copy per branch.
#[derive(Clone, Copy)]
struct State11 {
    b: [u128; 9],
    u: u128,
    dirty: [u16; 9],
    dirty_all: u16,
    solved_packed: [u32; 9], // bits0-8 box mask, bits16+ placed count
    band_dirty: u16,
}

#[inline(always)]
fn mark10(st: &mut State11, d: usize, mut cells: u128) {
    let mut m = 0u16;
    while cells != 0 {
        let c = cells.trailing_zeros() as usize;
        cells &= cells - 1;
        m |= unsafe { *BOX_BIT9.get_unchecked(c) as u16 };
    }
    st.dirty[d] |= m;
}

#[inline(always)]
fn assign10(st: &mut State11, c: usize, d: usize) -> bool {
    let bit = unsafe { *BIT.get_unchecked(c) };
    if st.u & bit == 0 {
        return st.b[d] & bit != 0;
    }
    if st.b[d] & bit == 0 {
        return false;
    }
    st.u &= !bit;
    let nbit = !bit;
    for dd in 0..9 {
        st.b[dd] &= nbit;
    }
    st.band_dirty = 0x1ff;
    st.b[d] |= bit;
    st.b[d] &= !unsafe { *PEER.get_unchecked(c) };
    let bb = unsafe { *BOX_BIT9.get_unchecked(c) };
    st.solved_packed[d] = (st.solved_packed[d] + (1 << 16)) | bb;
    st.dirty_all |= bb as u16;
    st.dirty[d] |= unsafe { *AFFECTED_BOX9.get_unchecked(c) as u16 };
    true
}

/// Naked-single assignment: the cell's only candidate is d, so no other
/// board holds the bit and no other digit's hidden scan is affected.
#[inline(always)]
fn assign_naked10(st: &mut State11, c: usize, d: usize) -> bool {
    let bit = unsafe { *BIT.get_unchecked(c) };
    if st.u & bit == 0 || st.b[d] & bit == 0 {
        return false;
    }
    st.u &= !bit;
    st.band_dirty |= 1u16 << d;
    st.b[d] &= !unsafe { *PEER.get_unchecked(c) };
    st.solved_packed[d] = (st.solved_packed[d] + (1 << 16))
        | unsafe { *BOX_BIT9.get_unchecked(c) };
    st.dirty[d] |= unsafe { *AFFECTED_BOX9.get_unchecked(c) as u16 };
    true
}

#[inline]
fn band_digit10(st: &mut State11, d: usize) -> Option<bool> {
    let mut bd = st.b[d];
    let mats = band_mats10(bd);
    let mut changed = false;
    for h in 0..3 {
        let mat = mats[h];
        let sup = unsafe { *MATCH_SUP.get_unchecked(mat as usize) };
        if sup == 0 {
            return None;
        }
        let mut unsup = mat & !sup;
        while unsup != 0 {
            let t = unsup.trailing_zeros() as usize;
            unsup &= unsup - 1;
            let elim = bd & st.u & unsafe { *TRIAD_H.get_unchecked(h * 9 + t) };
            if elim != 0 {
                bd &= !elim;
                changed = true;
                st.b[d] = bd;
                mark10(st, d, elim);
            }
        }
    }
    for s in 0..3 {
        let mat = mats[3 + s];
        let sup = unsafe { *MATCH_SUP.get_unchecked(mat as usize) };
        if sup == 0 {
            return None;
        }
        let mut unsup = mat & !sup;
        while unsup != 0 {
            let t = unsup.trailing_zeros() as usize;
            unsup &= unsup - 1;
            let elim = bd & st.u & unsafe { *TRIAD_V.get_unchecked(s * 9 + t) };
            if elim != 0 {
                bd &= !elim;
                changed = true;
                st.b[d] = bd;
                mark10(st, d, elim);
            }
        }
    }
    st.b[d] = bd;
    if changed {
        st.band_dirty |= 1u16 << d;
    }
    Some(changed)
}

#[inline]
fn propagate10(st: &mut State11) -> bool {
    loop {
        // Solved bits stay in exactly one board, so once/twice over b[d]
        // directly equals the unresolved version on unresolved cells.
        let (mut o1, mut t1, mut o2, mut t2) = (0u128, 0u128, 0u128, 0u128);
        for d in 0..5 {
            let m = st.b[d];
            t1 |= o1 & m;
            o1 |= m;
        }
        for d in 5..9 {
            let m = st.b[d];
            t2 |= o2 & m;
            o2 |= m;
        }
        let once = o1 | o2;
        let twice = t1 | t2 | (o1 & o2);
        if st.u & !once != 0 {
            return false;
        }
        let singles = st.u & once & !twice;
        if singles != 0 {
            for d in 0..9 {
                let mut s = singles & st.b[d];
                while s != 0 {
                    let c = s.trailing_zeros() as usize;
                    s &= s - 1;
                    if !assign_naked10(st, c, d) {
                        return false;
                    }
                }
            }
            continue;
        }
        if st.u == 0 {
            return true;
        }
        // Hidden singles in boxes only, dirty (box,digit) pairs.
        {
            let mut found = [0u16; 81];
            let mut nf = 0usize;
            let all = st.dirty_all;
            st.dirty_all = 0;
            for d in 0..9 {
                let mut mask = ((all | st.dirty[d]) as u32) & !st.solved_packed[d];
                st.dirty[d] = 0;
                let bd = st.b[d];
                let bdu = bd & st.u;
                while mask != 0 {
                    let i = mask.trailing_zeros() as usize;
                    mask &= mask - 1;
                    let bx = unsafe { *BOX.get_unchecked(i) };
                    let m = bdu & bx;
                    if m == 0 {
                        if bd & bx == 0 {
                            return false;
                        }
                    } else if m & (m - 1) == 0 {
                        found[nf] = (m.trailing_zeros() as u16) | ((d as u16) << 8);
                        nf += 1;
                    }
                }
            }
            if nf > 0 {
                for j in 0..nf {
                    let cd = found[j];
                    if !assign10(st, (cd & 0xff) as usize, (cd >> 8) as usize) {
                        return false;
                    }
                }
                continue;
            }
        }
        // Band matching scan, digits whose board changed only.
        {
            let mut changed = false;
            let mut dm = st.band_dirty & 0x1ff;
            st.band_dirty = 0;
            while dm != 0 {
                let d = dm.trailing_zeros() as usize;
                dm &= dm - 1;
                if st.solved_packed[d] >> 16 == 9 {
                    continue;
                }
                match band_digit10(st, d) {
                    None => return false,
                    Some(ch) => changed |= ch,
                }
            }
            if changed {
                continue;
            }
        }
        return true;
    }
}

fn solve10(mut st: State11, guesses: &mut u64, out: &mut Option<State11>) -> bool {
    if !propagate10(&mut st) {
        return false;
    }
    if st.u == 0 {
        *out = Some(st);
        return true;
    }
    let (mut once, mut twice, mut thrice, mut four) = (0u128, 0u128, 0u128, 0u128);
    for d in 0..9 {
        let m = st.b[d];
        four |= thrice & m;
        thrice |= twice & m;
        twice |= once & m;
        once |= m;
    }
    let e2 = st.u & twice & !thrice;
    let e3 = st.u & thrice & !four;
    let cand = if e2 != 0 { e2 } else if e3 != 0 { e3 } else { st.u };
    let mut cell = usize::MAX;
    let mut best_score = -1i64;
    let mut m = cand;
    while m != 0 {
        let c = m.trailing_zeros() as usize;
        m &= m - 1;
        let degree = (unsafe { *PEER.get_unchecked(c) } & st.u).count_ones() as i64;
        if degree > best_score {
            best_score = degree;
            cell = c;
        }
    }
    let bit = unsafe { *BIT.get_unchecked(cell) };
    for d in 0..9 {
        if st.b[d] & bit != 0 {
            *guesses += 1;
            let mut child = st;
            if assign10(&mut child, cell, d) && solve10(child, guesses, out) {
                return true;
            }
        }
    }
    false
}

fn solve_puzzle10(p: &[u8; 81], guesses: &mut u64) -> Option<State> {
    // Direct root construction: b[d] = ALL minus peers of d's givens,
    // minus other givens, plus d's given bits.
    let mut given = [0u128; 9];
    let mut peer_union = [0u128; 9];
    let mut solved_packed = [0u32; 9];
    let mut solved = 0u128;
    for c in 0..81 {
        let v = p[c];
        if v >= b'1' && v <= b'9' {
            let d = (v - b'1') as usize;
            let bit = unsafe { *BIT.get_unchecked(c) };
            if solved & bit != 0 || peer_union[d] & bit != 0 {
                return None; // duplicate given / same digit in a unit
            }
            given[d] |= bit;
            peer_union[d] |= PEER[c];
            solved |= bit;
            solved_packed[d] = (solved_packed[d] + (1 << 16)) | BOX_BIT9[c];
        }
    }
    let mut b = [0u128; 9];
    for d in 0..9 {
        b[d] = (ALL & !peer_union[d] & !solved) | given[d];
    }
    let st = State11 {
        b,
        u: ALL & !solved,
        dirty: [0x1ff; 9],
        dirty_all: 0x1ff,
        solved_packed,
        band_dirty: 0x1ff,
    };
    let mut out = None;
    solve10(st, guesses, &mut out);
    out.map(|s| State {
        b: s.b,
        u: s.u,
        dirty: [0; 9],
        dirty_all: 0,
        solved_units: [0; 9],
        pairs_dirty: 0,
    })
}

// ---- Fase 12: selective pruning (probing / SCC failed literals /
// dom-wdeg) on the fase 11 core, behind flags. Champion path untouched
// when no --v12* flag is given; --v11 = fase 11 champion. ----
#[derive(Clone, Copy)]
struct Cfg12 {
    probe_depth: i32, // -1 off; probe branch cell at depth <= this
    probe_min_u: u32, // only probe if unresolved >= this
    scc_depth: i32,   // -1 off; bivalued implication failed literals
    wdeg_coef: f32,   // 0 off; cell-weight bonus coefficient
    twdeg_coef: f32,  // 0 off; triad-weight bonus coefficient
    val_order: bool,  // try digit with fewer past failures first
    bump_mul: f32,
    probe_after: i64, // >=0: probing at any depth once guesses spent >= this
    probe_mode: u8,   // 0 full propagate, 1 no band scan, 2 naked singles only
    scc_after: i64,
}

struct Ctx12 {
    w: [f32; 81],
    tw: Option<Box<[f32; 54]>>,
    dw: Option<Box<[[f32; 9]; 81]>>,
    bump: f32,
}

impl Ctx12 {
    fn new(cfg: &Cfg12) -> Self {
        Ctx12 {
            w: [0.0; 81],
            tw: if cfg.twdeg_coef != 0.0 { Some(Box::new([0.0; 54])) } else { None },
            dw: if cfg.val_order { Some(Box::new([[0.0; 9]; 81])) } else { None },
            bump: 1.0,
        }
    }
    fn on_fail(&mut self, cell: usize, d: usize, cfg: &Cfg12) {
        if cfg.wdeg_coef != 0.0 {
            self.w[cell] += self.bump;
        }
        if cfg.twdeg_coef != 0.0 {
            let (r, c) = (cell / 9, cell % 9);
            let th = r * 3 + c / 3; // TRIAD_H index [(band*3+dr)*3+bc] = r*3+bc
            let tv = c * 3 + r / 3; // TRIAD_V index [(stack*3+br)*3+dc] = c*3+br
            let tw = self.tw.as_mut().unwrap();
            tw[th] += self.bump;
            tw[27 + tv] += self.bump;
        }
        if cfg.val_order {
            self.dw.as_mut().unwrap()[cell][d] += self.bump;
        }
        self.bump *= cfg.bump_mul;
    }
}

/// Bivalued-cell implication graph failed-literal detection.
/// Literal L=(cell i, digit k); edge L->M when assigning L forces the
/// bivalued peer cell of M to its other digit. L reaching its negation
/// means L is false. Returns None on contradiction, Some(true) if a
/// forced assignment was applied, Some(false) if nothing found.
fn scc_failed12(st: &mut State11) -> Option<bool> {
    let (mut once, mut twice, mut thrice) = (0u128, 0u128, 0u128);
    for d in 0..9 {
        let m = st.b[d];
        thrice |= twice & m;
        twice |= once & m;
        once |= m;
    }
    let e2 = st.u & twice & !thrice;
    let n = e2.count_ones() as usize;
    if n < 2 || n > 60 {
        return Some(false);
    }
    let mut cells = [0usize; 60];
    let mut digs = [[0usize; 2]; 60];
    let mut idx_of = [usize::MAX; 81];
    let mut m = e2;
    let mut i = 0usize;
    while m != 0 {
        let c = m.trailing_zeros() as usize;
        m &= m - 1;
        cells[i] = c;
        idx_of[c] = i;
        let bit = BIT[c];
        let mut k = 0usize;
        for d in 0..9 {
            if st.b[d] & bit != 0 {
                digs[i][k] = d;
                k += 1;
            }
        }
        i += 1;
    }
    let nodes = 2 * n;
    // NEG[d] = literal bits of negations of e2 cells containing d.
    let mut neg = [0u128; 9];
    for i in 0..n {
        for k in 0..2 {
            neg[digs[i][k]] |= 1u128 << (2 * i + 1 - k);
        }
    }
    let mut adj = [0u128; 120];
    for i in 0..n {
        // Literal bits of peer e2 cells (both literals each).
        let mut peers = PEER[cells[i]] & e2;
        let mut pl = 0u128;
        while peers != 0 {
            let c = peers.trailing_zeros() as usize;
            peers &= peers - 1;
            let j = idx_of[c];
            pl |= 0b11u128 << (2 * j);
        }
        adj[2 * i] = neg[digs[i][0]] & pl;
        adj[2 * i + 1] = neg[digs[i][1]] & pl;
    }
    // Per-literal BFS reachability with early exit on reaching the
    // negation; components are usually small.
    let mut failed = [false; 120];
    for l in 0..nodes {
        let target = 1u128 << (l ^ 1);
        let mut seen = adj[l];
        let mut frontier = seen;
        loop {
            if seen & target != 0 {
                failed[l] = true;
                break;
            }
            if frontier == 0 {
                break;
            }
            let mut next = 0u128;
            let mut f = frontier;
            while f != 0 {
                let b = f.trailing_zeros() as usize;
                f &= f - 1;
                next |= adj[b];
            }
            next &= !seen;
            seen |= next;
            frontier = next;
        }
    }
    let mut applied = false;
    for i in 0..n {
        for k in 0..2 {
            let l = 2 * i + k;
            if failed[l] {
                // Literal l is false: cell takes its other digit.
                if failed[l ^ 1] {
                    return None;
                }
                if !assign10(st, cells[i], digs[i][1 - k]) {
                    return None;
                }
                applied = true;
            }
        }
    }
    Some(applied)
}

/// Limited propagation for probing: mode 1 skips band matching,
/// mode 2 naked singles only. Sound but weaker than propagate10.
fn propagate12(st: &mut State11, mode: u8) -> bool {
    loop {
        let (mut o1, mut t1, mut o2, mut t2) = (0u128, 0u128, 0u128, 0u128);
        for d in 0..5 { let m = st.b[d]; t1 |= o1 & m; o1 |= m; }
        for d in 5..9 { let m = st.b[d]; t2 |= o2 & m; o2 |= m; }
        let once = o1 | o2;
        let twice = t1 | t2 | (o1 & o2);
        if st.u & !once != 0 { return false; }
        let singles = st.u & once & !twice;
        if singles != 0 {
            for d in 0..9 {
                let mut s = singles & st.b[d];
                while s != 0 {
                    let c = s.trailing_zeros() as usize;
                    s &= s - 1;
                    if !assign_naked10(st, c, d) { return false; }
                }
            }
            continue;
        }
        if st.u == 0 || mode == 2 { return true; }
        {
            let mut found = [0u16; 81];
            let mut nf = 0usize;
            let all = st.dirty_all;
            st.dirty_all = 0;
            for d in 0..9 {
                let mut mask = ((all | st.dirty[d]) as u32) & !st.solved_packed[d];
                st.dirty[d] = 0;
                let bd = st.b[d];
                let bdu = bd & st.u;
                while mask != 0 {
                    let i = mask.trailing_zeros() as usize;
                    mask &= mask - 1;
                    let bx = BOX[i];
                    let m = bdu & bx;
                    if m == 0 {
                        if bd & bx == 0 { return false; }
                    } else if m & (m - 1) == 0 {
                        found[nf] = (m.trailing_zeros() as u16) | ((d as u16) << 8);
                        nf += 1;
                    }
                }
            }
            if nf > 0 {
                for j in 0..nf {
                    let cd = found[j];
                    if !assign10(st, (cd & 0xff) as usize, (cd >> 8) as usize) { return false; }
                }
                continue;
            }
        }
        if mode == 1 { return true; }
        {
            let mut changed = false;
            let mut dm = st.band_dirty & 0x1ff;
            st.band_dirty = 0;
            while dm != 0 {
                let d = dm.trailing_zeros() as usize;
                dm &= dm - 1;
                if st.solved_packed[d] >> 16 == 9 { continue; }
                match band_digit10(st, d) {
                    None => return false,
                    Some(ch) => changed |= ch,
                }
            }
            if changed { continue; }
        }
        return true;
    }
}

fn solve12(
    mut st: State11,
    depth: i32,
    pre_propagated: bool,
    guesses: &mut u64,
    out: &mut Option<State11>,
    cfg: &Cfg12,
    ctx: &mut Ctx12,
) -> bool {
    let mut pre = pre_propagated;
    loop {
        if !pre && !propagate10(&mut st) {
            return false;
        }
        pre = false;
        if st.u == 0 {
            *out = Some(st);
            return true;
        }
        if depth <= cfg.scc_depth || (cfg.scc_after >= 0 && *guesses as i64 >= cfg.scc_after) {
            match scc_failed12(&mut st) {
                None => return false,
                Some(true) => continue,
                Some(false) => {}
            }
        }
        let (mut once, mut twice, mut thrice, mut four) = (0u128, 0u128, 0u128, 0u128);
        for d in 0..9 {
            let m = st.b[d];
            four |= thrice & m;
            thrice |= twice & m;
            twice |= once & m;
            once |= m;
        }
        let e2 = st.u & twice & !thrice;
        let e3 = st.u & thrice & !four;
        let cand = if e2 != 0 { e2 } else if e3 != 0 { e3 } else { st.u };
        let mut cell = usize::MAX;
        let mut best_score = f32::NEG_INFINITY;
        let mut m = cand;
        while m != 0 {
            let c = m.trailing_zeros() as usize;
            m &= m - 1;
            let mut score = (PEER[c] & st.u).count_ones() as f32;
            if cfg.wdeg_coef != 0.0 {
                score += cfg.wdeg_coef * ctx.w[c];
            }
            if cfg.twdeg_coef != 0.0 {
                let (r, cc) = (c / 9, c % 9);
                score += cfg.twdeg_coef * (ctx.tw.as_ref().unwrap()[r * 3 + cc / 3] + ctx.tw.as_ref().unwrap()[27 + cc * 3 + r / 3]);
            }
            if cell == usize::MAX || score > best_score { // NaN-proof: un score NaN (coef 0 x peso inf) no debe dejar cell=MAX
                best_score = score;
                cell = c;
            }
        }
        let bit = BIT[cell];
        let mut digs = [0usize; 9];
        let mut nd = 0usize;
        for d in 0..9 {
            if st.b[d] & bit != 0 {
                digs[nd] = d;
                nd += 1;
            }
        }
        if cfg.val_order && nd == 2 && ctx.dw.as_ref().unwrap()[cell][digs[0]] > ctx.dw.as_ref().unwrap()[cell][digs[1]] {
            digs.swap(0, 1);
        }
        // Probing: propagate both values of the branch cell, extract
        // common consequences; a dead side forces the other value.
        if ((depth <= cfg.probe_depth) || (cfg.probe_after >= 0 && *guesses as i64 >= cfg.probe_after)) && nd == 2 && st.u.count_ones() >= cfg.probe_min_u {
            let mut child = [st, st];
            let mut ok = [false, false];
            for k in 0..2 {
                ok[k] = assign10(&mut child[k], cell, digs[k]) && propagate12(&mut child[k], cfg.probe_mode);
            }
            if !ok[0] && !ok[1] {
                return false;
            }
            if !ok[0] || !ok[1] {
                let d = if ok[0] { digs[0] } else { digs[1] };
                if !assign10(&mut st, cell, d) {
                    return false;
                }
                continue;
            }
            let mut any_elim = false;
            for d in 0..9 {
                let elim = st.b[d] & st.u & !(child[0].b[d] | child[1].b[d]);
                if elim != 0 {
                    st.b[d] &= !elim;
                    mark10(&mut st, d, elim);
                    st.band_dirty |= 1u16 << d;
                    any_elim = true;
                }
            }
            if any_elim {
                continue;
            }
            // No common consequences: branch into pre-propagated children.
            for k in 0..2 {
                *guesses += 1;
                if solve12(child[k], depth + 1, cfg.probe_mode == 0, guesses, out, cfg, ctx) {
                    return true;
                }
                ctx.on_fail(cell, digs[k], cfg);
            }
            return false;
        }
        for &d in &digs[..nd] {
            *guesses += 1;
            let mut child = st;
            if assign10(&mut child, cell, d)
                && solve12(child, depth + 1, false, guesses, out, cfg, ctx)
            {
                return true;
            }
            ctx.on_fail(cell, d, cfg);
        }
        return false;
    }
}

fn solve_puzzle12(p: &[u8; 81], guesses: &mut u64, cfg: &Cfg12) -> Option<State> {
    let mut given = [0u128; 9];
    let mut peer_union = [0u128; 9];
    let mut solved_packed = [0u32; 9];
    let mut solved = 0u128;
    for c in 0..81 {
        let v = p[c];
        if v >= b'1' && v <= b'9' {
            let d = (v - b'1') as usize;
            let bit = BIT[c];
            if solved & bit != 0 || peer_union[d] & bit != 0 {
                return None;
            }
            given[d] |= bit;
            peer_union[d] |= PEER[c];
            solved |= bit;
            solved_packed[d] = (solved_packed[d] + (1 << 16)) | BOX_BIT9[c];
        }
    }
    let mut b = [0u128; 9];
    for d in 0..9 {
        b[d] = (ALL & !peer_union[d] & !solved) | given[d];
    }
    let st = State11 {
        b,
        u: ALL & !solved,
        dirty: [0x1ff; 9],
        dirty_all: 0x1ff,
        solved_packed,
        band_dirty: 0x1ff,
    };
    let mut out = None;
    let mut ctx = Ctx12::new(cfg);
    solve12(st, 0, false, guesses, &mut out, cfg, &mut ctx);
    out.map(|s| State {
        b: s.b,
        u: s.u,
        dirty: [0; 9],
        dirty_all: 0,
        solved_units: [0; 9],
        pairs_dirty: 0,
    })
}

// ---- Fase 13: incremental probing on the fase 12 core, behind flags.
// Reuse vs fase 12 probing: a dead probe side takes the surviving
// child state directly (no parent re-propagation); with
// probe_rounds=1 the search branches into the pre-propagated children
// even when common consequences exist (children already contain them),
// instead of discarding both children and re-probing the parent.
// probe_rounds>1 iterates common-consequence rounds like fase 12.
// Optional: budgeted probe propagation (sound: partial propagation
// only removes candidates, so common eliminations and dead sides stay
// valid; children then finish propagating in the recursive call),
// value ordering by child unresolved count, selectivity thresholds,
// and a narrowed assign that marks band/hidden dirty only for digits
// whose board actually changed. Champion semantics otherwise:
// bivalue branch, degree + dom/wdeg cell weights (coef 1, bump 1.015).
#[derive(Clone, Copy)]
struct Cfg13 {
    probe_depth: i32,   // -1 off; probe branch cell at depth <= this
    probe_rounds: u32,  // max probe rounds per node
    probe_budget: i32,  // -1 unlimited; else max propagate iterations per probe child
    probe_min_deg: i64, // only probe if branch degree >= this
    probe_min_u: u32,   // only probe if unresolved >= this
    probe_max_u: u32,   // only probe if unresolved <= this
    probe_after: i64,   // >=0: probing at any depth once guesses spent >= this
    val_order: u8,      // 0 ascending, 1 fewer unresolved child first, 2 more first
    narrow: bool,
    branch_narrow: bool, // bivalue branch assign touches only the 2 boards present
    probe_min_w: f32,   // only probe if cell wdeg weight >= this
    vord: u8,           // cheap value order without probing
    narrow_mode: u8,    // hidden assign narrow: 1 both, 2 band only, 3 dirty only
    band_box: bool,     // triad-box dirty in band scan
    scc_depth: i32,     // -1 off; extended implication failed literals
}

struct Ctx13 {
    w: [f32; 81],
    bump: f32,
}

impl Ctx13 {
    fn new() -> Self { Ctx13 { w: [0.0; 81], bump: 1.0 } }
    #[inline]
    fn on_fail(&mut self, cell: usize) {
        self.w[cell] += self.bump;
        self.bump *= 1.015;
    }
}

/// Narrowed assign: only boards that held the cell bit change, so only
/// those digits need band re-scan and hidden-box checks for this box.
#[inline(always)]
fn assign13(st: &mut State11, c: usize, d: usize, mode: u8) -> bool {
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
    if mode != 3 {
        st.band_dirty |= present;
    } else {
        st.band_dirty = 0x1ff;
    }
    st.b[d] |= bit;
    st.b[d] &= !unsafe { *PEER.get_unchecked(c) };
    let bb = unsafe { *BOX_BIT9.get_unchecked(c) };
    st.solved_packed[d] = (st.solved_packed[d] + (1 << 16)) | bb;
    if mode != 2 {
        let bb16 = bb as u16;
        let mut pm = present;
        while pm != 0 {
            let dd = pm.trailing_zeros() as usize;
            pm &= pm - 1;
            st.dirty[dd] |= bb16;
        }
    } else {
        st.dirty_all |= bb as u16;
    }
    st.dirty[d] |= unsafe { *AFFECTED_BOX9.get_unchecked(c) as u16 };
    true
}

/// propagate10 with optional iteration budget. Returns 0 on
/// contradiction, 1 at fixpoint, 2 when the budget runs out (state is
/// resumable: dirty masks still describe pending work).
#[inline]
fn propagate13<const NARROW: bool>(st: &mut State11, budget: i32, narrow_mode: u8, band_box: bool) -> i32 {
    let mut iters = 0i32;
    loop {
        if budget >= 0 && iters >= budget {
            return 2;
        }
        iters += 1;
        let (mut o1, mut t1, mut o2, mut t2) = (0u128, 0u128, 0u128, 0u128);
        for d in 0..5 {
            let m = st.b[d];
            t1 |= o1 & m;
            o1 |= m;
        }
        for d in 5..9 {
            let m = st.b[d];
            t2 |= o2 & m;
            o2 |= m;
        }
        let once = o1 | o2;
        let twice = t1 | t2 | (o1 & o2);
        if st.u & !once != 0 {
            return 0;
        }
        let singles = st.u & once & !twice;
        if singles != 0 {
            for d in 0..9 {
                let mut s = singles & st.b[d];
                while s != 0 {
                    let c = s.trailing_zeros() as usize;
                    s &= s - 1;
                    if !assign_naked10(st, c, d) {
                        return 0;
                    }
                }
            }
            continue;
        }
        if st.u == 0 {
            return 1;
        }
        {
            let mut found = [0u16; 81];
            let mut nf = 0usize;
            let all = st.dirty_all;
            st.dirty_all = 0;
            for d in 0..9 {
                let mut mask = ((all | st.dirty[d]) as u32) & !st.solved_packed[d];
                st.dirty[d] = 0;
                let bd = st.b[d];
                let bdu = bd & st.u;
                while mask != 0 {
                    let i = mask.trailing_zeros() as usize;
                    mask &= mask - 1;
                    let bx = unsafe { *BOX.get_unchecked(i) };
                    let m = bdu & bx;
                    if m == 0 {
                        if bd & bx == 0 {
                            return 0;
                        }
                    } else if m & (m - 1) == 0 {
                        found[nf] = (m.trailing_zeros() as u16) | ((d as u16) << 8);
                        nf += 1;
                    }
                }
            }
            if nf > 0 {
                for j in 0..nf {
                    let cd = found[j];
                    let ok = if NARROW {
                        assign13(st, (cd & 0xff) as usize, (cd >> 8) as usize, narrow_mode)
                    } else {
                        assign10(st, (cd & 0xff) as usize, (cd >> 8) as usize)
                    };
                    if !ok {
                        return 0;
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
                if st.solved_packed[d] >> 16 == 9 {
                    continue;
                }
                match if band_box { band_digit13(st, d) } else { band_digit10(st, d) } {
                    None => return 0,
                    Some(ch) => changed |= ch,
                }
            }
            if changed {
                continue;
            }
        }
        return 1;
    }
}

#[inline(always)]
fn assign13m<const NARROW: bool>(st: &mut State11, c: usize, d: usize) -> bool {
    if NARROW { assign13(st, c, d, 1) } else { assign10(st, c, d) }
}

/// Bivalue branch assign: only boards d and other hold the cell bit,
/// so only those digits need band/hidden dirty marks.
#[inline(always)]
fn assign_branch13(st: &mut State11, c: usize, d: usize, other: usize) -> bool {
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
    let bb = unsafe { *BOX_BIT9.get_unchecked(c) };
    st.solved_packed[d] = (st.solved_packed[d] + (1 << 16)) | bb;
    let bb16 = bb as u16;
    st.dirty[d] |= bb16 | unsafe { *AFFECTED_BOX9.get_unchecked(c) as u16 };
    st.dirty[other] |= bb16;
    true
}

#[inline(always)]
fn assign_branch13m<const NARROW: bool>(
    st: &mut State11,
    c: usize,
    d: usize,
    digs: &[usize; 9],
    nd: usize,
    cfg: &Cfg13,
) -> bool {
    if cfg.branch_narrow && nd == 2 {
        let other = if digs[0] == d { digs[1] } else { digs[0] };
        assign_branch13(st, c, d, other)
    } else {
        assign13m::<NARROW>(st, c, d)
    }
}


/// band_digit10 with triad-box dirty: eliminations inside a triad all
/// lie in one box, so dirty marking is a single bit, no per-cell loop.
#[inline]
fn band_digit13(st: &mut State11, d: usize) -> Option<bool> {
    let mut bd = st.b[d];
    let mats = band_mats10(bd);
    let mut changed = false;
    for h in 0..3 {
        let mat = mats[h];
        let sup = unsafe { *MATCH_SUP.get_unchecked(mat as usize) };
        if sup == 0 {
            return None;
        }
        let mut unsup = mat & !sup;
        while unsup != 0 {
            let t = unsup.trailing_zeros() as usize;
            unsup &= unsup - 1;
            let elim = bd & st.u & unsafe { *TRIAD_H.get_unchecked(h * 9 + t) };
            if elim != 0 {
                bd &= !elim;
                changed = true;
                st.b[d] = bd;
                st.dirty[d] |= 1u16 << (h * 3 + t % 3);
            }
        }
    }
    for s_ in 0..3 {
        let mat = mats[3 + s_];
        let sup = unsafe { *MATCH_SUP.get_unchecked(mat as usize) };
        if sup == 0 {
            return None;
        }
        let mut unsup = mat & !sup;
        while unsup != 0 {
            let t = unsup.trailing_zeros() as usize;
            unsup &= unsup - 1;
            let elim = bd & st.u & unsafe { *TRIAD_V.get_unchecked(s_ * 9 + t) };
            if elim != 0 {
                bd &= !elim;
                changed = true;
                st.b[d] = bd;
                st.dirty[d] |= 1u16 << ((t / 3) * 3 + s_);
            }
        }
    }
    st.b[d] = bd;
    if changed {
        st.band_dirty |= 1u16 << d;
    }
    Some(changed)
}


/// Extended implication-graph failed literals: variables are candidate
/// literals (cell,digit) of bivalue cells or bivalue unit-digit places.
/// Edges: true(c,d) -> false(c,d') and false(peer,d);
/// false(c,d) -> true(c,d') if the cell is bivalue, and -> true(x,d)
/// if a unit's places for d are exactly {c,x}. A literal reaching its
/// negation is false. Returns None on contradiction.
fn scc13(st: &mut State11) -> Option<bool> {
    let (mut once, mut twice, mut thrice) = (0u128, 0u128, 0u128);
    for d in 0..9 {
        let m = st.b[d];
        thrice |= twice & m;
        twice |= once & m;
        once |= m;
    }
    let e2 = st.u & twice & !thrice;
    let mut idx = [-1i16; 729];
    let mut vars = [(0usize, 0usize); 256];
    let mut nv = 0usize;
    let add_var = |idx: &mut [i16; 729], vars: &mut [(usize, usize); 256], nv: &mut usize, c: usize, d: usize| {
        if idx[c * 9 + d] < 0 && *nv < 256 {
            idx[c * 9 + d] = *nv as i16;
            vars[*nv] = (c, d);
            *nv += 1;
        }
    };
    let mut m = e2;
    while m != 0 {
        let c = m.trailing_zeros() as usize;
        m &= m - 1;
        for d in 0..9 {
            if st.b[d] & BIT[c] != 0 {
                add_var(&mut idx, &mut vars, &mut nv, c, d);
            }
        }
    }
    // Bivalue unit-digit places.
    let mut pairs = [(0usize, 0usize, 0usize); 243]; // (d, cell_a, cell_b)
    let mut np = 0usize;
    for unit in 0..27 {
        for d in 0..9 {
            let places = st.b[d] & UNIT[unit] & st.u;
            if places.count_ones() == 2 {
                let a = places.trailing_zeros() as usize;
                let b = (places & (places - 1)).trailing_zeros() as usize;
                pairs[np] = (d, a, b);
                np += 1;
                add_var(&mut idx, &mut vars, &mut nv, a, d);
                add_var(&mut idx, &mut vars, &mut nv, b, d);
            }
        }
    }
    if nv < 2 || nv >= 256 {
        return Some(false);
    }
    let nodes = 2 * nv;
    let mut adj = vec![[0u128; 4]; nodes];
    let set_edge = |adj: &mut Vec<[u128; 4]>, from: usize, to: usize| {
        adj[from][to >> 7] |= 1u128 << (to & 127);
    };
    for i in 0..nv {
        let (c, d) = vars[i];
        for dd in 0..9 {
            if dd != d {
                let j = idx[c * 9 + dd];
                if j >= 0 {
                    set_edge(&mut adj, 2 * i, 2 * j as usize + 1);
                }
            }
        }
        let mut peers = PEER[c] & st.b[d] & st.u;
        while peers != 0 {
            let pc = peers.trailing_zeros() as usize;
            peers &= peers - 1;
            let j = idx[pc * 9 + d];
            if j >= 0 {
                set_edge(&mut adj, 2 * i, 2 * j as usize + 1);
            }
        }
        if e2 & BIT[c] != 0 {
            for dd in 0..9 {
                if dd != d && st.b[dd] & BIT[c] != 0 {
                    let j = idx[c * 9 + dd];
                    if j >= 0 {
                        set_edge(&mut adj, 2 * i + 1, 2 * j as usize);
                    }
                }
            }
        }
    }
    for &(d, a, b) in &pairs[..np] {
        let (ia, ib) = (idx[a * 9 + d], idx[b * 9 + d]);
        if ia >= 0 && ib >= 0 {
            set_edge(&mut adj, 2 * ia as usize + 1, 2 * ib as usize);
            set_edge(&mut adj, 2 * ib as usize + 1, 2 * ia as usize);
        }
    }
    let mut failed = [false; 256];
    for i in 0..nv {
        let target = 2 * i + 1;
        let mut seen = adj[2 * i];
        let mut frontier = seen;
        loop {
            if seen[target >> 7] >> (target & 127) & 1 == 1 {
                failed[i] = true;
                break;
            }
            if frontier == [0; 4] {
                break;
            }
            let mut next = [0u128; 4];
            for w in 0..4 {
                let mut f = frontier[w];
                while f != 0 {
                    let b = f.trailing_zeros() as usize;
                    f &= f - 1;
                    let node = w * 128 + b;
                    if node < nodes {
                        for ww in 0..4 {
                            next[ww] |= adj[node][ww];
                        }
                    }
                }
            }
            for w in 0..4 {
                next[w] &= !seen[w];
                seen[w] |= next[w];
            }
            frontier = next;
        }
    }
    let mut applied = false;
    for i in 0..nv {
        if failed[i] {
            let (c, d) = vars[i];
            if st.u & BIT[c] == 0 {
                continue;
            }
            if e2 & BIT[c] != 0 {
                // Cell takes its other digit.
                let mut other = usize::MAX;
                for dd in 0..9 {
                    if dd != d && st.b[dd] & BIT[c] != 0 {
                        other = dd;
                    }
                }
                if other == usize::MAX || !assign_branch13(st, c, other, d) {
                    return None;
                }
            } else {
                st.b[d] &= !BIT[c];
                st.dirty[d] |= BOX_BIT9[c] as u16;
                st.band_dirty |= 1u16 << d;
            }
            applied = true;
        }
    }
    Some(applied)
}

fn solve13<const NARROW: bool>(
    mut st: State11,
    depth: i32,
    pre_propagated: bool,
    guesses: &mut u64,
    out: &mut Option<State11>,
    cfg: &Cfg13,
    ctx: &mut Ctx13,
) -> bool {
    let mut pre = pre_propagated;
    let mut rounds_done = 0u32;
    loop {
        if !pre && propagate13::<NARROW>(&mut st, -1, cfg.narrow_mode, cfg.band_box) == 0 {
            return false;
        }
        pre = false;
        if st.u == 0 {
            *out = Some(st);
            return true;
        }
        if depth <= cfg.scc_depth {
            match scc13(&mut st) {
                None => return false,
                Some(true) => continue,
                Some(false) => {}
            }
        }
        let (mut once, mut twice, mut thrice, mut four) = (0u128, 0u128, 0u128, 0u128);
        for d in 0..9 {
            let m = st.b[d];
            four |= thrice & m;
            thrice |= twice & m;
            twice |= once & m;
            once |= m;
        }
        let e2 = st.u & twice & !thrice;
        let e3 = st.u & thrice & !four;
        let cand = if e2 != 0 { e2 } else if e3 != 0 { e3 } else { st.u };
        let mut cell = usize::MAX;
        let mut best_score = f32::NEG_INFINITY;
        let mut best_deg = 0i64;
        let mut m = cand;
        while m != 0 {
            let c = m.trailing_zeros() as usize;
            m &= m - 1;
            let degree = (unsafe { *PEER.get_unchecked(c) } & st.u).count_ones() as i64;
            let score = degree as f32 + ctx.w[c];
            if cell == usize::MAX || score > best_score { // NaN-proof: un score NaN (coef 0 x peso inf) no debe dejar cell=MAX
                best_score = score;
                best_deg = degree;
                cell = c;
            }
        }
        let bit = unsafe { *BIT.get_unchecked(cell) };
        let mut digs = [0usize; 9];
        let mut nd = 0usize;
        for d in 0..9 {
            if st.b[d] & bit != 0 {
                digs[nd] = d;
                nd += 1;
            }
        }
        let unresolved = st.u.count_ones();
        let do_probe = nd == 2
            && rounds_done < cfg.probe_rounds
            && (depth <= cfg.probe_depth
                || (cfg.probe_after >= 0 && *guesses as i64 >= cfg.probe_after))
            && best_deg >= cfg.probe_min_deg
            && ctx.w[cell] >= cfg.probe_min_w
            && unresolved >= cfg.probe_min_u
            && unresolved <= cfg.probe_max_u;
        if do_probe {
            rounds_done += 1;
            let mut child = [st, st];
            let mut res = [0i32; 2];
            for k in 0..2 {
                res[k] = if assign_branch13m::<NARROW>(&mut child[k], cell, digs[k], &digs, nd, cfg) {
                    propagate13::<NARROW>(&mut child[k], cfg.probe_budget, cfg.narrow_mode, cfg.band_box)
                } else {
                    0
                };
            }
            if res[0] == 0 && res[1] == 0 {
                return false;
            }
            if res[0] == 0 || res[1] == 0 {
                // Dead side: take the surviving child as-is (forced,
                // no guess counted), no parent re-propagation.
                let k = if res[0] != 0 { 0 } else { 1 };
                st = child[k];
                pre = res[k] == 1;
                continue;
            }
            if rounds_done < cfg.probe_rounds {
                // Iterated rounds: apply common consequences to the
                // parent and probe again (fase 12 style).
                let mut any_elim = false;
                for d in 0..9 {
                    let elim = st.b[d] & st.u & !(child[0].b[d] | child[1].b[d]);
                    if elim != 0 {
                        st.b[d] &= !elim;
                        mark10(&mut st, d, elim);
                        st.band_dirty |= 1u16 << d;
                        any_elim = true;
                    }
                }
                if any_elim {
                    continue;
                }
            }
            // Branch into the pre-propagated children; they already
            // contain every common consequence.
            let mut order = [0usize, 1usize];
            if cfg.val_order == 1
                && child[1].u.count_ones() < child[0].u.count_ones()
            {
                order = [1, 0];
            } else if cfg.val_order == 2
                && child[1].u.count_ones() > child[0].u.count_ones()
            {
                order = [1, 0];
            }
            for k in order {
                *guesses += 1;
                if solve13::<NARROW>(
                    child[k],
                    depth + 1,
                    res[k] == 1,
                    guesses,
                    out,
                    cfg,
                    ctx,
                ) {
                    return true;
                }
                ctx.on_fail(cell);
            }
            return false;
        }
        if cfg.vord != 0 && nd == 2 {
            let key = |d: usize| -> u32 {
                match cfg.vord {
                    1 | 2 => (st.b[d] & unsafe { *PEER.get_unchecked(cell) } & st.u).count_ones(),
                    _ => (st.b[d] & st.u).count_ones(),
                }
            };
            let (k0, k1) = (key(digs[0]), key(digs[1]));
            if (cfg.vord % 2 == 1 && k1 < k0) || (cfg.vord % 2 == 0 && k1 > k0) {
                digs.swap(0, 1);
            }
        }
        for &d in &digs[..nd] {
            *guesses += 1;
            let mut child = st;
            if assign_branch13m::<NARROW>(&mut child, cell, d, &digs, nd, cfg)
                && solve13::<NARROW>(child, depth + 1, false, guesses, out, cfg, ctx)
            {
                return true;
            }
            ctx.on_fail(cell);
        }
        return false;
    }
}

fn solve_puzzle13(p: &[u8; 81], guesses: &mut u64, cfg: &Cfg13) -> Option<State> {
    let mut given = [0u128; 9];
    let mut peer_union = [0u128; 9];
    let mut solved_packed = [0u32; 9];
    let mut solved = 0u128;
    for c in 0..81 {
        let v = p[c];
        if v >= b'1' && v <= b'9' {
            let d = (v - b'1') as usize;
            let bit = unsafe { *BIT.get_unchecked(c) };
            if solved & bit != 0 || peer_union[d] & bit != 0 {
                return None;
            }
            given[d] |= bit;
            peer_union[d] |= PEER[c];
            solved |= bit;
            solved_packed[d] = (solved_packed[d] + (1 << 16)) | BOX_BIT9[c];
        }
    }
    let mut b = [0u128; 9];
    for d in 0..9 {
        b[d] = (ALL & !peer_union[d] & !solved) | given[d];
    }
    let st = State11 {
        b,
        u: ALL & !solved,
        dirty: [0x1ff; 9],
        dirty_all: 0x1ff,
        solved_packed,
        band_dirty: 0x1ff,
    };
    let mut out = None;
    let mut ctx = Ctx13::new();
    if cfg.narrow {
        solve13::<true>(st, 0, false, guesses, &mut out, cfg, &mut ctx);
    } else {
        solve13::<false>(st, 0, false, guesses, &mut out, cfg, &mut ctx);
    }
    out.map(|s| State {
        b: s.b,
        u: s.u,
        dirty: [0; 9],
        dirty_all: 0,
        solved_units: [0; 9],
        pairs_dirty: 0,
    })
}

// ---- Fase 14: specialized champion path (no probing/SCC/config
// branches in the hot loop; --v13 reproduces fase 13). Experiments
// behind --v14mode N as const-generic variants; mode 0 = champion. ----
thread_local! {
    static CTX14_REUSE: std::cell::RefCell<Ctx14> =
        std::cell::RefCell::new(Ctx14::new(1.0, 1.015, 0.0));
}

struct Ctx14 {
    w: [f32; 81],
    bump: f32,
    coef: f32,
    bump_mul: f32,
    lc: i32,
    lc_bonus: f32,
    biv: f32,
    e3coef: f32,
    vord: u8,
    touched: [u8; 81],
    ntouched: usize,
}

impl Ctx14 {
    fn new(coef: f32, bump_mul: f32, lc_bonus: f32) -> Self {
        Ctx14 { w: [0.0; 81], bump: 1.0, coef, bump_mul, lc: -1, lc_bonus, biv: 0.0, e3coef: 0.0, vord: 0, touched: [0; 81], ntouched: 0 }
    }
    #[inline]
    fn on_fail(&mut self, cell: usize) {
        if self.w[cell] == 0.0 && self.ntouched < 81 {
            self.touched[self.ntouched] = cell as u8;
            self.ntouched += 1;
        }
        self.w[cell] += self.bump;
        self.bump *= self.bump_mul;
        self.lc = cell as i32;
    }
    fn reset(&mut self, coef: f32, bump_mul: f32, lc_bonus: f32) {
        for i in 0..self.ntouched {
            self.w[self.touched[i] as usize] = 0.0;
        }
        self.ntouched = 0;
        self.bump = 1.0;
        self.coef = coef;
        self.bump_mul = bump_mul;
        self.lc = -1;
        self.lc_bonus = lc_bonus;
    }
}

/// Hidden-single assign, fase 13 narrow_mode 2 hardcoded: band dirty
/// only for digits present in the cell, box dirty for all digits.
#[inline(always)]
fn assign_hidden14(st: &mut State11, c: usize, d: usize) -> bool {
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
    let bb = unsafe { *BOX_BIT9.get_unchecked(c) };
    st.solved_packed[d] = (st.solved_packed[d] + (1 << 16)) | bb;
    st.dirty_all |= bb as u16;
    st.dirty[d] |= unsafe { *AFFECTED_BOX9.get_unchecked(c) as u16 };
    true
}

/// Branch assign for nd != 2, fase 13 assign13 mode 1 hardcoded.
#[inline(always)]
fn assign_branch14_wide(st: &mut State11, c: usize, d: usize) -> bool {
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
    let bb = unsafe { *BOX_BIT9.get_unchecked(c) };
    st.solved_packed[d] = (st.solved_packed[d] + (1 << 16)) | bb;
    let bb16 = bb as u16;
    let mut pm = present;
    while pm != 0 {
        let dd = pm.trailing_zeros() as usize;
        pm &= pm - 1;
        st.dirty[dd] |= bb16;
    }
    st.dirty[d] |= unsafe { *AFFECTED_BOX9.get_unchecked(c) as u16 };
    true
}

/// Hidden assign clearing only boards present, testing one word.
#[inline(always)]
fn assign_hidden14_word(st: &mut State11, c: usize, d: usize) -> bool {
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
    if c < 64 {
        for dd in 0..9 {
            if (st.b[dd] as u64) >> c & 1 != 0 {
                present |= 1u16 << dd;
                st.b[dd] &= nbit;
            }
        }
    } else {
        for dd in 0..9 {
            if (st.b[dd] >> 64) as u64 >> (c - 64) & 1 != 0 {
                present |= 1u16 << dd;
                st.b[dd] &= nbit;
            }
        }
    }
    st.band_dirty |= present;
    st.b[d] |= bit;
    st.b[d] &= !unsafe { *PEER.get_unchecked(c) };
    let bb = unsafe { *BOX_BIT9.get_unchecked(c) };
    st.solved_packed[d] = (st.solved_packed[d] + (1 << 16)) | bb;
    st.dirty_all |= bb as u16;
    st.dirty[d] |= unsafe { *AFFECTED_BOX9.get_unchecked(c) as u16 };
    true
}

/// band_digit13 without &u per triad (solved bit in an unsupported
/// triad is a contradiction).
#[inline]
fn band_digit14(st: &mut State11, d: usize) -> Option<bool> {
    let mut bd = st.b[d];
    let mats = band_mats10(bd);
    let mut changed = false;
    for h in 0..3 {
        let mat = mats[h];
        let sup = unsafe { *MATCH_SUP.get_unchecked(mat as usize) };
        if sup == 0 {
            return None;
        }
        let mut unsup = mat & !sup;
        while unsup != 0 {
            let t = unsup.trailing_zeros() as usize;
            unsup &= unsup - 1;
            let elim = bd & unsafe { *TRIAD_H.get_unchecked(h * 9 + t) };
            if elim != 0 {
                if elim & !st.u != 0 {
                    return None;
                }
                bd &= !elim;
                changed = true;
                st.b[d] = bd;
                st.dirty[d] |= 1u16 << (h * 3 + t % 3);
            }
        }
    }
    for s_ in 0..3 {
        let mat = mats[3 + s_];
        let sup = unsafe { *MATCH_SUP.get_unchecked(mat as usize) };
        if sup == 0 {
            return None;
        }
        let mut unsup = mat & !sup;
        while unsup != 0 {
            let t = unsup.trailing_zeros() as usize;
            unsup &= unsup - 1;
            let elim = bd & unsafe { *TRIAD_V.get_unchecked(s_ * 9 + t) };
            if elim != 0 {
                if elim & !st.u != 0 {
                    return None;
                }
                bd &= !elim;
                changed = true;
                st.b[d] = bd;
                st.dirty[d] |= 1u16 << ((t / 3) * 3 + s_);
            }
        }
    }
    st.b[d] = bd;
    if changed {
        st.band_dirty |= 1u16 << d;
    }
    Some(changed)
}

#[inline(always)]
fn assign_naked14s(st: &mut State11, c: usize, d: usize) -> bool {
    let bit = unsafe { *BIT.get_unchecked(c) };
    if st.u & bit == 0 || st.b[d] & bit == 0 {
        return false;
    }
    st.u &= !bit;
    st.band_dirty |= 1u16 << d;
    st.b[d] &= !unsafe { *PEER.get_unchecked(c) };
    st.solved_packed[d] |= unsafe { *BOX_BIT9.get_unchecked(c) };
    st.dirty[d] |= unsafe { *AFFECTED_BOX9.get_unchecked(c) as u16 };
    true
}

#[inline(always)]
fn assign_hidden14s(st: &mut State11, c: usize, d: usize) -> bool {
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
    let bb = unsafe { *BOX_BIT9.get_unchecked(c) };
    st.solved_packed[d] |= bb;
    st.dirty_all |= bb as u16;
    st.dirty[d] |= unsafe { *AFFECTED_BOX9.get_unchecked(c) as u16 };
    true
}

#[inline(always)]
fn assign_branch14s(st: &mut State11, c: usize, d: usize, other: usize) -> bool {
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
    let bb = unsafe { *BOX_BIT9.get_unchecked(c) };
    st.solved_packed[d] |= bb;
    let bb16 = bb as u16;
    st.dirty[d] |= bb16 | unsafe { *AFFECTED_BOX9.get_unchecked(c) as u16 };
    st.dirty[other] |= bb16;
    true
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f")]
unsafe fn once_twice_avx512(b: &[u128; 9]) -> (u128, u128) {
    use std::arch::x86_64::*;
    unsafe {
        let z0 = _mm512_loadu_si512(b.as_ptr() as *const __m512i);
        let z1 = _mm512_loadu_si512(b.as_ptr().add(4) as *const __m512i);
        let z2 = _mm512_castsi128_si512(_mm_loadu_si128(b.as_ptr().add(8) as *const __m128i));
        let r1 = |z: __m512i| _mm512_shuffle_i64x2::<0x39>(z, z);
        let r2 = |z: __m512i| _mm512_shuffle_i64x2::<0x4e>(z, z);
        let r3 = |z: __m512i| _mm512_shuffle_i64x2::<0x93>(z, z);
        let z1r1 = r1(z1);
        let z1r2 = r2(z1);
        let mut t = _mm512_and_si512(z0, r1(z0));
        t = _mm512_or_si512(t, _mm512_and_si512(z0, r2(z0)));
        t = _mm512_or_si512(t, _mm512_and_si512(z1, z1r1));
        t = _mm512_or_si512(t, _mm512_and_si512(z1, z1r2));
        t = _mm512_or_si512(t, _mm512_and_si512(z0, z1));
        t = _mm512_or_si512(t, _mm512_and_si512(z0, z1r1));
        t = _mm512_or_si512(t, _mm512_and_si512(z0, z1r2));
        t = _mm512_or_si512(t, _mm512_and_si512(z0, r3(z1)));
        let b8 = _mm512_shuffle_i64x2::<0>(z2, z2);
        t = _mm512_or_si512(t, _mm512_and_si512(b8, z0));
        t = _mm512_or_si512(t, _mm512_and_si512(b8, z1));
        let o = _mm512_or_si512(_mm512_or_si512(z0, z1), z2);
        let hor = |z: __m512i| -> u128 {
            let x = _mm_or_si128(
                _mm_or_si128(
                    _mm512_castsi512_si128(z),
                    _mm512_extracti64x2_epi64::<1>(z),
                ),
                _mm_or_si128(
                    _mm512_extracti64x2_epi64::<2>(z),
                    _mm512_extracti64x2_epi64::<3>(z),
                ),
            );
            std::mem::transmute::<__m128i, u128>(x)
        };
        (hor(o), hor(t))
    }
}

const fn build_union_tables() -> ([u128; 512], [u128; 512], [u128; 512]) {
    let mut ru = [0u128; 512];
    let mut cu = [0u128; 512];
    let mut bu = [0u128; 512];
    let mut m = 0usize;
    while m < 512 {
        let mut i = 0usize;
        while i < 9 {
            if m >> i & 1 != 0 {
                ru[m] |= ROW[i];
                cu[m] |= COL[i];
                bu[m] |= BOX[i];
            }
            i += 1;
        }
        m += 1;
    }
    (ru, cu, bu)
}
const ROWU: [u128; 512] = build_union_tables().0;
const COLU: [u128; 512] = build_union_tables().1;
const BOXU: [u128; 512] = build_union_tables().2;

fn solve_puzzle14root(
    p: &[u8; 81],
    guesses: &mut u64,
    coef: f32,
    bump_mul: f32,
    lc_bonus: f32,
) -> Option<State> {
    let mut given = [0u128; 9];
    let mut rowmask = [0u16; 9];
    let mut colmask = [0u16; 9];
    let mut boxmask = [0u16; 9];
    let mut solved_packed = [0u32; 9];
    let mut solved = 0u128;
    for c in 0..81 {
        let v = p[c];
        if v >= b'1' && v <= b'9' {
            let d = (v - b'1') as usize;
            let bit = unsafe { *BIT.get_unchecked(c) };
            let r = ROW_OF[c] as usize;
            let k = COL_OF[c] as usize;
            let bx = BOX_OF[c] as usize;
            if solved & bit != 0
                || rowmask[d] >> r & 1 != 0
                || colmask[d] >> k & 1 != 0
                || boxmask[d] >> bx & 1 != 0
            {
                return None;
            }
            given[d] |= bit;
            rowmask[d] |= 1u16 << r;
            colmask[d] |= 1u16 << k;
            boxmask[d] |= 1u16 << bx;
            solved |= bit;
            solved_packed[d] = (solved_packed[d] + (1 << 16)) | BOX_BIT9[c];
        }
    }
    let mut b = [0u128; 9];
    for d in 0..9 {
        let pu = ROWU[rowmask[d] as usize] | COLU[colmask[d] as usize] | BOXU[boxmask[d] as usize];
        b[d] = (ALL & !pu & !solved) | given[d];
    }
    let st = State11 {
        b,
        u: ALL & !solved,
        dirty: [0x1ff; 9],
        dirty_all: 0x1ff,
        solved_packed,
        band_dirty: 0x1ff,
    };
    let mut out = None;
    let mut ctx = Ctx14::new(coef, bump_mul, lc_bonus);
    solve14::<0>(st, guesses, &mut out, &mut ctx);
    out.map(|s| State {
        b: s.b,
        u: s.u,
        dirty: [0; 9],
        dirty_all: 0,
        solved_units: [0; 9],
        pairs_dirty: 0,
    })
}

const fn build_match_unsup() -> [u16; 512] {
    let mut t = [0u16; 512];
    let mut mask = 0usize;
    while mask < 512 {
        let sup = MATCH_SUP[mask];
        t[mask] = if sup == 0 {
            0x8000
        } else {
            mask as u16 & !sup
        };
        mask += 1;
    }
    t
}
const MATCH_UNSUP: [u16; 512] = build_match_unsup();

#[inline]
fn band_digit14u(st: &mut State11, d: usize) -> Option<bool> {
    let mut bd = st.b[d];
    let mats = band_mats10(bd);
    let mut changed = false;
    for h in 0..3 {
        let unsup0 = unsafe { *MATCH_UNSUP.get_unchecked(mats[h] as usize) };
        if unsup0 & 0x8000 != 0 {
            return None;
        }
        let mut unsup = unsup0;
        while unsup != 0 {
            let t = unsup.trailing_zeros() as usize;
            unsup &= unsup - 1;
            let elim = bd & st.u & unsafe { *TRIAD_H.get_unchecked(h * 9 + t) };
            if elim != 0 {
                bd &= !elim;
                changed = true;
                st.b[d] = bd;
                st.dirty[d] |= 1u16 << (h * 3 + t % 3);
            }
        }
    }
    for s_ in 0..3 {
        let unsup0 = unsafe { *MATCH_UNSUP.get_unchecked(mats[3 + s_] as usize) };
        if unsup0 & 0x8000 != 0 {
            return None;
        }
        let mut unsup = unsup0;
        while unsup != 0 {
            let t = unsup.trailing_zeros() as usize;
            unsup &= unsup - 1;
            let elim = bd & st.u & unsafe { *TRIAD_V.get_unchecked(s_ * 9 + t) };
            if elim != 0 {
                bd &= !elim;
                changed = true;
                st.b[d] = bd;
                st.dirty[d] |= 1u16 << ((t / 3) * 3 + s_);
            }
        }
    }
    st.b[d] = bd;
    if changed {
        st.band_dirty |= 1u16 << d;
    }
    Some(changed)
}

fn band_digit14um(st: &mut State11, d: usize) -> Option<bool> {
    let mut bd = st.b[d];
    let mats = band_mats14(bd);
    let mut changed = false;
    for h in 0..3 {
        let unsup0 = unsafe { *MATCH_UNSUP.get_unchecked(mats[h] as usize) };
        if unsup0 & 0x8000 != 0 {
            return None;
        }
        let mut unsup = unsup0;
        while unsup != 0 {
            let t = unsup.trailing_zeros() as usize;
            unsup &= unsup - 1;
            let elim = bd & st.u & unsafe { *TRIAD_H.get_unchecked(h * 9 + t) };
            if elim != 0 {
                bd &= !elim;
                changed = true;
                st.b[d] = bd;
                st.dirty[d] |= 1u16 << (h * 3 + t % 3);
            }
        }
    }
    for s_ in 0..3 {
        let unsup0 = unsafe { *MATCH_UNSUP.get_unchecked(mats[3 + s_] as usize) };
        if unsup0 & 0x8000 != 0 {
            return None;
        }
        let mut unsup = unsup0;
        while unsup != 0 {
            let t = unsup.trailing_zeros() as usize;
            unsup &= unsup - 1;
            let elim = bd & st.u & unsafe { *TRIAD_V.get_unchecked(s_ * 9 + t) };
            if elim != 0 {
                bd &= !elim;
                changed = true;
                st.b[d] = bd;
                st.dirty[d] |= 1u16 << ((t / 3) * 3 + s_);
            }
        }
    }
    st.b[d] = bd;
    if changed {
        st.band_dirty |= 1u16 << d;
    }
    Some(changed)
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

#[inline]
fn band_digit14m(st: &mut State11, d: usize) -> Option<bool> {
    let mut bd = st.b[d];
    let mats = band_mats14(bd);
    let mut changed = false;
    for h in 0..3 {
        let mat = mats[h];
        let sup = unsafe { *MATCH_SUP.get_unchecked(mat as usize) };
        if sup == 0 {
            return None;
        }
        let mut unsup = mat & !sup;
        while unsup != 0 {
            let t = unsup.trailing_zeros() as usize;
            unsup &= unsup - 1;
            let elim = bd & st.u & unsafe { *TRIAD_H.get_unchecked(h * 9 + t) };
            if elim != 0 {
                bd &= !elim;
                changed = true;
                st.b[d] = bd;
                st.dirty[d] |= 1u16 << (h * 3 + t % 3);
            }
        }
    }
    for s_ in 0..3 {
        let mat = mats[3 + s_];
        let sup = unsafe { *MATCH_SUP.get_unchecked(mat as usize) };
        if sup == 0 {
            return None;
        }
        let mut unsup = mat & !sup;
        while unsup != 0 {
            let t = unsup.trailing_zeros() as usize;
            unsup &= unsup - 1;
            let elim = bd & st.u & unsafe { *TRIAD_V.get_unchecked(s_ * 9 + t) };
            if elim != 0 {
                bd &= !elim;
                changed = true;
                st.b[d] = bd;
                st.dirty[d] |= 1u16 << ((t / 3) * 3 + s_);
            }
        }
    }
    st.b[d] = bd;
    if changed {
        st.band_dirty |= 1u16 << d;
    }
    Some(changed)
}

#[inline(always)]
fn elim_box_mask(elim: u128) -> u16 {
    let mut m = 0u16;
    let mut e = elim;
    while e != 0 {
        let x = e.trailing_zeros() as usize;
        e &= e - 1;
        m |= unsafe { *BOX_BIT9.get_unchecked(x) as u16 };
    }
    m
}

#[inline(always)]
fn assign_naked14r(st: &mut State11, c: usize, d: usize) -> bool {
    let bit = unsafe { *BIT.get_unchecked(c) };
    if st.u & bit == 0 || st.b[d] & bit == 0 {
        return false;
    }
    st.u &= !bit;
    st.band_dirty |= 1u16 << d;
    let peer = unsafe { *PEER.get_unchecked(c) };
    let elim = st.b[d] & peer & st.u;
    st.b[d] &= !peer;
    st.solved_packed[d] = (st.solved_packed[d] + (1 << 16))
        | unsafe { *BOX_BIT9.get_unchecked(c) };
    st.dirty[d] |= elim_box_mask(elim);
    true
}

#[inline(always)]
fn assign_hidden14r(st: &mut State11, c: usize, d: usize) -> bool {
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
    let peer = unsafe { *PEER.get_unchecked(c) };
    let elim = st.b[d] & peer & st.u;
    st.b[d] &= !peer;
    let bb = unsafe { *BOX_BIT9.get_unchecked(c) };
    st.solved_packed[d] = (st.solved_packed[d] + (1 << 16)) | bb;
    st.dirty_all |= bb as u16;
    st.dirty[d] |= elim_box_mask(elim);
    true
}

#[inline(always)]
fn assign_branch14r(st: &mut State11, c: usize, d: usize, other: usize) -> bool {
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
    let peer = unsafe { *PEER.get_unchecked(c) };
    let elim = st.b[d] & peer & st.u;
    st.b[d] &= !peer;
    let bb = unsafe { *BOX_BIT9.get_unchecked(c) };
    st.solved_packed[d] = (st.solved_packed[d] + (1 << 16)) | bb;
    let bb16 = bb as u16;
    st.dirty[d] |= bb16 | elim_box_mask(elim);
    st.dirty[other] |= bb16;
    true
}

#[inline(always)]
fn assign_hidden14n(st: &mut State11, c: usize, d: usize) -> bool {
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
    let peer = unsafe { *PEER.get_unchecked(c) };
    st.b[d] &= !peer;
    let bb = unsafe { *BOX_BIT9.get_unchecked(c) };
    st.solved_packed[d] = (st.solved_packed[d] + (1 << 16)) | bb;
    let bb16 = bb as u16;
    let mut pm = present;
    while pm != 0 {
        let dd = pm.trailing_zeros() as usize;
        pm &= pm - 1;
        st.dirty[dd] |= bb16;
    }
    st.dirty[d] |= unsafe { *AFFECTED_BOX9.get_unchecked(c) } as u16;
    true
}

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

fn band_digit14all(st: &mut State11, d: usize) -> Option<bool> {
    let mut bd = st.b[d];
    let mats = band_mats14(bd);
    let mut changed = false;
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
                changed = true;
                st.dirty[d] |= unsafe { *TRIAD_BOXBIT.get_unchecked(k).get_unchecked(t) };
            }
        }
    }
    st.b[d] = bd;
    if changed {
        st.band_dirty |= 1u16 << d;
    }
    Some(changed)
}

#[derive(Clone, Copy)]
struct Cell14 {
    peer: u128,
    bit: u128,
    boxbit: u32,
    affected: u16,
}
const fn build_cell14() -> [Cell14; 81] {
    let mut t = [Cell14 { peer: 0, bit: 0, boxbit: 0, affected: 0 }; 81];
    let mut c = 0;
    while c < 81 {
        t[c] = Cell14 {
            peer: PEER[c],
            bit: BIT[c],
            boxbit: BOX_BIT9[c],
            affected: AFFECTED_BOX9[c] as u16,
        };
        c += 1;
    }
    t
}
const CELL14: [Cell14; 81] = build_cell14();

#[inline(always)]
fn assign_naked14c(st: &mut State11, c: usize, d: usize) -> bool {
    let ci = unsafe { *CELL14.get_unchecked(c) };
    if st.u & ci.bit == 0 || st.b[d] & ci.bit == 0 {
        return false;
    }
    st.u &= !ci.bit;
    st.band_dirty |= 1u16 << d;
    st.b[d] &= !ci.peer;
    st.solved_packed[d] = (st.solved_packed[d] + (1 << 16)) | ci.boxbit;
    st.dirty[d] |= ci.affected;
    true
}

#[inline(always)]
fn assign_hidden14c(st: &mut State11, c: usize, d: usize) -> bool {
    let ci = unsafe { *CELL14.get_unchecked(c) };
    if st.u & ci.bit == 0 {
        return st.b[d] & ci.bit != 0;
    }
    if st.b[d] & ci.bit == 0 {
        return false;
    }
    st.u &= !ci.bit;
    let nbit = !ci.bit;
    let mut present = 0u16;
    for dd in 0..9 {
        present |= (((st.b[dd] & ci.bit) != 0) as u16) << dd;
        st.b[dd] &= nbit;
    }
    st.band_dirty |= present;
    st.b[d] |= ci.bit;
    st.b[d] &= !ci.peer;
    st.solved_packed[d] = (st.solved_packed[d] + (1 << 16)) | ci.boxbit;
    st.dirty_all |= ci.boxbit as u16;
    st.dirty[d] |= ci.affected;
    true
}

#[inline(always)]
fn assign_branch14c(st: &mut State11, c: usize, d: usize, other: usize) -> bool {
    let ci = unsafe { *CELL14.get_unchecked(c) };
    if st.u & ci.bit == 0 || st.b[d] & ci.bit == 0 {
        return false;
    }
    st.u &= !ci.bit;
    let nbit = !ci.bit;
    st.b[d] &= nbit;
    st.b[other] &= nbit;
    st.band_dirty |= (1u16 << d) | (1u16 << other);
    st.b[d] |= ci.bit;
    st.b[d] &= !ci.peer;
    st.solved_packed[d] = (st.solved_packed[d] + (1 << 16)) | ci.boxbit;
    let bb16 = ci.boxbit as u16;
    st.dirty[d] |= bb16 | ci.affected;
    st.dirty[other] |= bb16;
    true
}

#[inline]
fn propagate14<const MODE: u8>(st: &mut State11) -> bool {
    loop {
        let (once, twice) = if MODE == 27 {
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
            (
                o1 | o2 | o3,
                t1 | t2 | t3 | (o1 & o2) | (o1 & o3) | (o2 & o3),
            )
        } else if MODE == 15 {
            #[cfg(target_arch = "x86_64")]
            if std::is_x86_feature_detected!("avx512f") {
                unsafe { once_twice_avx512(&st.b) }
            } else {
                let (mut o, mut t) = (0u128, 0u128);
                for d in 0..9 {
                    let m = st.b[d];
                    t |= o & m;
                    o |= m;
                }
                (o, t)
            }
            #[cfg(not(target_arch = "x86_64"))]
            {
                let (mut o, mut t) = (0u128, 0u128);
                for d in 0..9 {
                    let m = st.b[d];
                    t |= o & m;
                    o |= m;
                }
                (o, t)
            }
        } else if MODE == 6 {
            let (mut o, mut t) = (0u128, 0u128);
            for d in 0..9 {
                let m = st.b[d];
                t |= o & m;
                o |= m;
            }
            (o, t)
        } else if MODE == 65 {
            let (mut o1, mut t1, mut o2, mut t2) = (0u128, 0u128, 0u128, 0u128);
            for d in 0..5 {
                let m = st.b[d];
                t1 |= o1 & m;
                o1 |= m;
            }
            for d in 5..9 {
                let m = st.b[d];
                t2 |= o2 & m;
                o2 |= m;
            }
            (o1 | o2, t1 | t2 | (o1 & o2))
        } else {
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
            (
                o1 | o2 | o3,
                t1 | t2 | t3 | (o1 & o2) | (o1 & o3) | (o2 & o3),
            )
        };
        if st.u & !once != 0 {
            return false;
        }
        let singles = st.u & once & !twice;
        let mut did_singles = false;
        if singles != 0 {
            did_singles = true;
            if MODE == 1 {
                // Batch naked singles per digit via peer union.
                for d in 0..9 {
                    let s = singles & st.b[d];
                    if s == 0 {
                        continue;
                    }
                    let mut pu = 0u128;
                    let mut boxm = 0u32;
                    let mut aff = 0u32;
                    let mut ss = s;
                    while ss != 0 {
                        let c = ss.trailing_zeros() as usize;
                        ss &= ss - 1;
                        pu |= unsafe { *PEER.get_unchecked(c) };
                        boxm |= unsafe { *BOX_BIT9.get_unchecked(c) };
                        aff |= unsafe { *AFFECTED_BOX9.get_unchecked(c) };
                    }
                    if pu & s != 0 {
                        return false;
                    }
                    st.u &= !s;
                    st.band_dirty |= 1u16 << d;
                    st.b[d] &= !pu;
                    st.solved_packed[d] =
                        (st.solved_packed[d] + (s.count_ones() << 16)) | boxm;
                    st.dirty[d] |= aff as u16;
                }
            } else if MODE == 19 {
                let mut rem = singles;
                for d in 0..9 {
                    let mut s = rem & st.b[d];
                    rem &= !s;
                    while s != 0 {
                        let c = s.trailing_zeros() as usize;
                        s &= s - 1;
                        if !assign_naked10(st, c, d) {
                            return false;
                        }
                    }
                    if rem == 0 {
                        break;
                    }
                }
            } else {
                for d in 0..9 {
                    let mut s = singles & st.b[d];
                    while s != 0 {
                        let c = s.trailing_zeros() as usize;
                        s &= s - 1;
                        let ok = if MODE == 54 {
                            assign_naked14c(st, c, d)
                        } else if MODE == 11 {
                            assign_naked14s(st, c, d)
                        } else if MODE == 35 {
                            assign_naked14r(st, c, d)
                        } else {
                            assign_naked10(st, c, d)
                        };
                        if !ok {
                            return false;
                        }
                    }
                }
            }
            if MODE != 4 {
                continue;
            }
            if st.u == 0 {
                return true;
            }
        }
        if st.u == 0 {
            return true;
        }
        let mut did_hidden = false;
        if MODE != 30 && !(MODE == 62 && st.dirty_all == 0
            && st.dirty.iter().all(|&x| x == 0)) {
            let mut found = [std::mem::MaybeUninit::<u16>::uninit(); 81];
            let mut nf = 0usize;
            let all = st.dirty_all;
            st.dirty_all = 0;
            for d in 0..9 {
                let mut mask = ((all | st.dirty[d]) as u32) & !st.solved_packed[d];
                st.dirty[d] = 0;
                if mask == 0 {
                    continue;
                }
                let bd = st.b[d];
                let bdu = bd & st.u;
                while mask != 0 {
                    let i = mask.trailing_zeros() as usize;
                    mask &= mask - 1;
                    let bx = unsafe { *BOX.get_unchecked(i) };
                    if MODE == 3 {
                        // Solved bit of d lives only in its solved box,
                        // excluded by mask, so bd&bx is already unresolved.
                        let m = bd & bx;
                        if m == 0 {
                            return false;
                        } else if m & (m - 1) == 0 {
                            debug_assert!(nf < 81);
                            found[nf].write((m.trailing_zeros() as u16) | ((d as u16) << 8));
                            nf += 1;
                        }
                    } else {
                        let m = bdu & bx;
                        if m == 0 {
                            if bd & bx == 0 {
                                return false;
                            }
                        } else if m & (m - 1) == 0 {
                            debug_assert!(nf < 81);
                            found[nf].write((m.trailing_zeros() as u16) | ((d as u16) << 8));
                            nf += 1;
                        }
                    }
                }
            }
            if nf > 0 {
                did_hidden = true;
                if MODE == 2 {
                    // Batch hidden assigns: clear found cells from all
                    // boards at once, present-union via 9 board tests.
                    let mut cells_mask = 0u128;
                    for j in 0..nf {
                        let cd = unsafe { found[j].assume_init() };
                        let c = (cd & 0xff) as usize;
                        let bit = unsafe { *BIT.get_unchecked(c) };
                        if cells_mask & bit != 0 {
                            return false;
                        }
                        cells_mask |= bit;
                        for k in 0..j {
                            let cd2 = unsafe { found[k].assume_init() };
                            if cd2 >> 8 == cd >> 8 {
                                let c2 = (cd2 & 0xff) as usize;
                                if unsafe { *PEER.get_unchecked(c) } & unsafe { *BIT.get_unchecked(c2) } != 0 {
                                    return false;
                                }
                            }
                        }
                    }
                    let mut present = 0u16;
                    for dd in 0..9 {
                        if st.b[dd] & cells_mask != 0 {
                            present |= 1u16 << dd;
                        }
                        st.b[dd] &= !cells_mask;
                    }
                    st.band_dirty |= present;
                    for j in 0..nf {
                        let cd = unsafe { found[j].assume_init() };
                        let c = (cd & 0xff) as usize;
                        let d = (cd >> 8) as usize;
                        let bit = unsafe { *BIT.get_unchecked(c) };
                        st.u &= !bit;
                        st.b[d] |= bit;
                        st.b[d] &= !unsafe { *PEER.get_unchecked(c) };
                        let bb = unsafe { *BOX_BIT9.get_unchecked(c) };
                        st.solved_packed[d] = (st.solved_packed[d] + (1 << 16)) | bb;
                        st.dirty_all |= bb as u16;
                        st.dirty[d] |= unsafe { *AFFECTED_BOX9.get_unchecked(c) as u16 };
                    }
                } else if MODE == 9 {
                    for j in 0..nf {
                        let cd = unsafe { found[j].assume_init() };
                        if !assign_hidden14_word(st, (cd & 0xff) as usize, (cd >> 8) as usize) {
                            return false;
                        }
                    }
                } else if MODE == 11 {
                    for j in 0..nf {
                        let cd = unsafe { found[j].assume_init() };
                        if !assign_hidden14s(st, (cd & 0xff) as usize, (cd >> 8) as usize) {
                            return false;
                        }
                    }
                } else if MODE == 35 {
                    for j in 0..nf {
                        let cd = unsafe { found[j].assume_init() };
                        if !assign_hidden14r(st, (cd & 0xff) as usize, (cd >> 8) as usize) {
                            return false;
                        }
                    }
                } else if MODE == 37 {
                    for j in 0..nf {
                        let cd = unsafe { found[j].assume_init() };
                        if !assign_hidden14n(st, (cd & 0xff) as usize, (cd >> 8) as usize) {
                            return false;
                        }
                    }
                } else if MODE == 54 {
                    for j in 0..nf {
                        let cd = unsafe { found[j].assume_init() };
                        if !assign_hidden14c(st, (cd & 0xff) as usize, (cd >> 8) as usize) {
                            return false;
                        }
                    }
                } else {
                    for j in 0..nf {
                        let cd = unsafe { found[j].assume_init() };
                        if !assign_hidden14(st, (cd & 0xff) as usize, (cd >> 8) as usize) {
                            return false;
                        }
                    }
                }
                if MODE != 5 {
                    continue;
                }
            }
        }
        if did_singles && MODE == 4 && !did_hidden {
            continue;
        }
        if MODE != 31 {
            let mut changed = false;
            let mut dm = st.band_dirty & 0x1ff;
            st.band_dirty = 0;
            while dm != 0 {
                let d = dm.trailing_zeros() as usize;
                dm &= dm - 1;
                if if MODE == 11 {
                    st.solved_packed[d] & 0x1ff == 0x1ff
                } else {
                    st.solved_packed[d] >> 16 == 9
                } {
                    continue;
                }
                match if MODE == 8 { band_digit14(st, d) } else if MODE == 20 { band_digit14u(st, d) } else if MODE == 21 { band_digit14m(st, d) } else if MODE == 53 { band_digit14all(st, d) } else { band_digit14um(st, d) } {
                    None => return false,
                    Some(ch) => changed |= ch,
                }
            }
            if changed || did_hidden {
                continue;
            }
        }
        return true;
    }
}

fn solve14<const MODE: u8>(
    mut st: State11,
    guesses: &mut u64,
    out: &mut Option<State11>,
    ctx: &mut Ctx14,
) -> bool {
    if !propagate14::<MODE>(&mut st) {
        return false;
    }
    if st.u == 0 {
        *out = Some(st);
        return true;
    }
    let (twice, thrice, four) = if MODE == 7 {
        let (mut o1, mut t1, mut th1, mut f1) = (0u128, 0u128, 0u128, 0u128);
        for d in 0..5 {
            let m = st.b[d];
            f1 |= th1 & m;
            th1 |= t1 & m;
            t1 |= o1 & m;
            o1 |= m;
        }
        let (mut o2, mut t2, mut th2, mut f2) = (0u128, 0u128, 0u128, 0u128);
        for d in 5..9 {
            let m = st.b[d];
            f2 |= th2 & m;
            th2 |= t2 & m;
            t2 |= o2 & m;
            o2 |= m;
        }
        (
            t1 | t2 | (o1 & o2),
            th1 | th2 | (t1 & o2) | (o1 & t2),
            f1 | f2 | (th1 & o2) | (t1 & t2) | (o1 & th2),
        )
    } else {
        let (mut once, mut twice, mut thrice, mut four) = (0u128, 0u128, 0u128, 0u128);
        for d in 0..9 {
            let m = st.b[d];
            four |= thrice & m;
            thrice |= twice & m;
            twice |= once & m;
            once |= m;
        }
        (twice, thrice, four)
    };
    let e2 = st.u & twice & !thrice;
    let e3 = st.u & thrice & !four;
    let cand = if MODE == 34 {
        let c2 = st.u & twice;
        if c2 != 0 { c2 } else { st.u }
    } else if e2 != 0 { e2 } else if e3 != 0 { e3 } else { st.u };
    let mut cell = usize::MAX;
    let mut best_score = f32::NEG_INFINITY;
    let mut best_score_i = i32::MIN;
    let mut m = cand;
    while m != 0 {
        let c = m.trailing_zeros() as usize;
        m &= m - 1;
        let degree = if MODE == 32 || MODE == 61 {
            0.0
        } else {
            (unsafe { *PEER.get_unchecked(c) } & st.u).count_ones() as f32
        };
        if MODE == 29 {
            let score_i = (degree as i32) * 1024 + (ctx.coef * ctx.w[c] * 1024.0) as i32
                + if ctx.lc == c as i32 { (ctx.lc_bonus * 1024.0) as i32 } else { 0 };
            if score_i > best_score_i {
                best_score_i = score_i;
                cell = c;
            }
            continue;
        }
        let mut score = if MODE == 60 {
            let bivp = (unsafe { *PEER.get_unchecked(c) } & e2).count_ones();
            (degree as u32 * 5 + bivp) as f32 + 5.0 * ctx.coef * ctx.w[c]
        } else if ctx.biv == 0.2 {
            let bivp = (unsafe { *PEER.get_unchecked(c) } & e2).count_ones();
            (degree as u32 * 5 + bivp) as f32 * 0.2 + ctx.coef * ctx.w[c]
        } else {
            let mut score = degree + ctx.coef * ctx.w[c];
            if ctx.biv != 0.0 {
                score += ctx.biv
                    * (unsafe { *PEER.get_unchecked(c) } & e2).count_ones() as f32;
            }
            score
        };
        if ctx.e3coef != 0.0 {
            score += ctx.e3coef
                * (unsafe { *PEER.get_unchecked(c) } & e3).count_ones() as f32;
        }
        if ctx.lc == c as i32 {
            score += ctx.lc_bonus;
        }
        if cell == usize::MAX || score > best_score { // NaN-proof: un score NaN (coef 0 x peso inf) no debe dejar cell=MAX
            best_score = score;
            cell = c;
        }
    }
    let bit = unsafe { *BIT.get_unchecked(cell) };
    let mut digs = [0usize; 9];
    let mut nd = 0usize;
    for d in 0..9 {
        if st.b[d] & bit != 0 {
            digs[nd] = d;
            nd += 1;
        }
    }
    if ctx.vord != 0 && nd == 2 {
        let (k0, k1) = if ctx.vord >= 3 {
            let peer = unsafe { *PEER.get_unchecked(cell) } & e2;
            (
                (st.b[digs[0]] & peer).count_ones(),
                (st.b[digs[1]] & peer).count_ones(),
            )
        } else {
            (
                (st.b[digs[0]] & st.u).count_ones(),
                (st.b[digs[1]] & st.u).count_ones(),
            )
        };
        if (ctx.vord % 2 == 1 && k1 < k0) || (ctx.vord % 2 == 0 && k1 > k0) {
            digs.swap(0, 1);
        }
    }
    for (i, &d) in digs[..nd].iter().enumerate() {
        *guesses += 1;
        let last = i + 1 == nd;
        if last {
            let ok = if nd == 2 {
                let other = if digs[0] == d { digs[1] } else { digs[0] };
                if MODE == 54 { assign_branch14c(&mut st, cell, d, other) } else if MODE == 35 { assign_branch14r(&mut st, cell, d, other) } else { assign_branch13(&mut st, cell, d, other) }
            } else {
                assign_branch14_wide(&mut st, cell, d)
            };
            if ok && solve14::<MODE>(st, guesses, out, ctx) {
                return true;
            }
            if MODE == 24 {
                let mut peers = unsafe { *PEER.get_unchecked(cell) } & st.u;
                ctx.on_fail(cell);
                while peers != 0 {
                    let pc = peers.trailing_zeros() as usize;
                    peers &= peers - 1;
                    if ctx.w[pc] == 0.0 && ctx.ntouched < 81 {
                        ctx.touched[ctx.ntouched] = pc as u8;
                        ctx.ntouched += 1;
                    }
                    ctx.w[pc] += ctx.bump * 0.1;
                }
            } else {
                ctx.on_fail(cell);
            }
            return false;
        }
        let mut child = st;
        let ok = if nd == 2 {
            let other = if digs[0] == d { digs[1] } else { digs[0] };
            if MODE == 11 {
                assign_branch14s(&mut child, cell, d, other)
            } else if MODE == 54 {
                assign_branch14c(&mut child, cell, d, other)
            } else if MODE == 35 {
                assign_branch14r(&mut child, cell, d, other)
            } else {
                assign_branch13(&mut child, cell, d, other)
            }
        } else {
            assign_branch14_wide(&mut child, cell, d)
        };
        if ok && solve14::<MODE>(child, guesses, out, ctx) {
            return true;
        }
        if MODE == 24 {
                let mut peers = unsafe { *PEER.get_unchecked(cell) } & st.u;
                ctx.on_fail(cell);
                while peers != 0 {
                    let pc = peers.trailing_zeros() as usize;
                    peers &= peers - 1;
                    if ctx.w[pc] == 0.0 && ctx.ntouched < 81 {
                        ctx.touched[ctx.ntouched] = pc as u8;
                        ctx.ntouched += 1;
                    }
                    ctx.w[pc] += ctx.bump * 0.1;
                }
            } else {
                ctx.on_fail(cell);
            }
    }
    false
}

fn solve14p<const K: i32>(
    mut st: State11,
    guesses: &mut u64,
    out: &mut Option<State11>,
    ctx: &mut Ctx14,
    depth: i32,
    preprop: bool,
) -> bool {
    if !preprop && !propagate14::<0>(&mut st) {
        return false;
    }
    if st.u == 0 {
        *out = Some(st);
        return true;
    }
    let (mut once, mut twice, mut thrice, mut four) = (0u128, 0u128, 0u128, 0u128);
    for d in 0..9 {
        let m = st.b[d];
        four |= thrice & m;
        thrice |= twice & m;
        twice |= once & m;
        once |= m;
    }
    let e2 = st.u & twice & !thrice;
    let e3 = st.u & thrice & !four;
    let cand = if e2 != 0 { e2 } else if e3 != 0 { e3 } else { st.u };
    let mut cell = usize::MAX;
    let mut best_score = f32::NEG_INFINITY;
    let mut m = cand;
    while m != 0 {
        let c = m.trailing_zeros() as usize;
        m &= m - 1;
        let degree = (unsafe { *PEER.get_unchecked(c) } & st.u).count_ones() as f32;
        let mut score = degree + ctx.coef * ctx.w[c];
        if ctx.biv != 0.0 {
            score += ctx.biv
                * (unsafe { *PEER.get_unchecked(c) } & e2).count_ones() as f32;
        }
        if ctx.e3coef != 0.0 {
            score += ctx.e3coef
                * (unsafe { *PEER.get_unchecked(c) } & e3).count_ones() as f32;
        }
        if ctx.lc == c as i32 {
            score += ctx.lc_bonus;
        }
        if cell == usize::MAX || score > best_score { // NaN-proof: un score NaN (coef 0 x peso inf) no debe dejar cell=MAX
            best_score = score;
            cell = c;
        }
    }
    let bit = unsafe { *BIT.get_unchecked(cell) };
    let mut digs = [0usize; 9];
    let mut nd = 0usize;
    for d in 0..9 {
        if st.b[d] & bit != 0 {
            digs[nd] = d;
            nd += 1;
        }
    }
    if nd == 2 && depth <= K {
        let mut kids: [Option<State11>; 2] = [None, None];
        let mut ku = [0u32; 2];
        for i in 0..2 {
            let d = digs[i];
            let other = digs[1 - i];
            let mut child = st;
            if assign_branch13(&mut child, cell, d, other) && propagate14::<0>(&mut child) {
                ku[i] = child.u.count_ones();
                kids[i] = Some(child);
            }
        }
        match (kids[0].is_some(), kids[1].is_some()) {
            (false, false) => {
                ctx.on_fail(cell);
                return false;
            }
            (true, false) => {
                *guesses += 1;
                if solve14p::<K>(kids[0].take().unwrap(), guesses, out, ctx, depth + 1, true) {
                    return true;
                }
                ctx.on_fail(cell);
                return false;
            }
            (false, true) => {
                *guesses += 1;
                if solve14p::<K>(kids[1].take().unwrap(), guesses, out, ctx, depth + 1, true) {
                    return true;
                }
                ctx.on_fail(cell);
                return false;
            }
            (true, true) => {
                let order = if ku[1] < ku[0] { [1usize, 0] } else { [0usize, 1] };
                for &i in &order {
                    *guesses += 1;
                    if solve14p::<K>(kids[i].take().unwrap(), guesses, out, ctx, depth + 1, true) {
                        return true;
                    }
                    ctx.on_fail(cell);
                }
                return false;
            }
        }
    }
    for (i, &d) in digs[..nd].iter().enumerate() {
        *guesses += 1;
        let last = i + 1 == nd;
        if last {
            let ok = if nd == 2 {
                let other = if digs[0] == d { digs[1] } else { digs[0] };
                assign_branch13(&mut st, cell, d, other)
            } else {
                assign_branch14_wide(&mut st, cell, d)
            };
            if ok && solve14p::<K>(st, guesses, out, ctx, depth + 1, false) {
                return true;
            }
            ctx.on_fail(cell);
            return false;
        }
        let mut child = st;
        let ok = if nd == 2 {
            let other = if digs[0] == d { digs[1] } else { digs[0] };
assign_branch13(&mut child, cell, d, other)
        } else {
            assign_branch14_wide(&mut child, cell, d)
        };
        if ok && solve14p::<K>(child, guesses, out, ctx, depth + 1, false) {
            return true;
        }
        ctx.on_fail(cell);
    }
    false
}


fn solve14pair<const BOXONLY: bool, const K: i32>(
    mut st: State11,
    guesses: &mut u64,
    out: &mut Option<State11>,
    ctx: &mut Ctx14,
    depth: i32,
) -> bool {
    if !propagate14::<0>(&mut st) {
        return false;
    }
    if st.u == 0 {
        *out = Some(st);
        return true;
    }
    let (cell, digs, nd, e2) = 'select: loop {
    let (mut once, mut twice, mut thrice, mut four) = (0u128, 0u128, 0u128, 0u128);
    for d in 0..9 {
        let m = st.b[d];
        four |= thrice & m;
        thrice |= twice & m;
        twice |= once & m;
        once |= m;
    }
    let e2 = st.u & twice & !thrice;
    let e3 = st.u & thrice & !four;
    if depth <= K {
        let mut changed = false;
        for d1 in 0..9 {
            for d2 in d1 + 1..9 {
                let cells2 = st.b[d1] & st.b[d2] & e2;
                if cells2.count_ones() < 2 {
                    continue;
                }
                let mut list = [0usize; 16];
                let mut nl = 0usize;
                let mut mm = cells2;
                while mm != 0 && nl < 16 {
                    list[nl] = mm.trailing_zeros() as usize;
                    nl += 1;
                    mm &= mm - 1;
                }
                for i in 0..nl {
                    for j in i + 1..nl {
                        let (x, y) = (list[i], list[j]);
                        let mut units = [0u128; 3];
                        let mut nu = 0usize;
                        if x / 9 == y / 9 && !BOXONLY {
                            units[nu] = ROW[x / 9];
                            nu += 1;
                        }
                        if x % 9 == y % 9 && !BOXONLY {
                            units[nu] = COL[x % 9];
                            nu += 1;
                        }
                        if BOX_OF[x] == BOX_OF[y] {
                            units[nu] = BOX[BOX_OF[x] as usize];
                            nu += 1;
                        }
                        for &unit in &units[..nu] {
                            let elim = unit & st.u & !(BIT[x] | BIT[y]);
                            for d in [d1, d2] {
                                if st.b[d] & elim != 0 {
                                    st.b[d] &= !elim;
                                    changed = true;
                                }
                            }
                        }
                    }
                }
                if changed {
                    st.band_dirty |= (1u16 << d1) | (1u16 << d2);
                }
            }
        }
        if changed {
            st.dirty_all |= 0x1ff;
            if !propagate14::<0>(&mut st) {
                return false;
            }
            if st.u == 0 {
                *out = Some(st);
                return true;
            }
            continue 'select;
        }
    }
    let cand = if e2 != 0 { e2 } else if e3 != 0 { e3 } else { st.u };
    let mut cell = usize::MAX;
    let mut best_score = f32::NEG_INFINITY;
    let mut m = cand;
    while m != 0 {
        let c = m.trailing_zeros() as usize;
        m &= m - 1;
        let degree = (unsafe { *PEER.get_unchecked(c) } & st.u).count_ones() as f32;
        let mut score = degree + ctx.coef * ctx.w[c];
        if ctx.biv != 0.0 {
            score += ctx.biv
                * (unsafe { *PEER.get_unchecked(c) } & e2).count_ones() as f32;
        }
        if ctx.e3coef != 0.0 {
            score += ctx.e3coef
                * (unsafe { *PEER.get_unchecked(c) } & e3).count_ones() as f32;
        }
        if ctx.lc == c as i32 {
            score += ctx.lc_bonus;
        }
        if cell == usize::MAX || score > best_score { // NaN-proof: un score NaN (coef 0 x peso inf) no debe dejar cell=MAX
            best_score = score;
            cell = c;
        }
    }
    let bit = unsafe { *BIT.get_unchecked(cell) };
    let mut digs = [0usize; 9];
    let mut nd = 0usize;
    for d in 0..9 {
        if st.b[d] & bit != 0 {
            digs[nd] = d;
            nd += 1;
        }
    }
    break 'select (cell, digs, nd, e2);
    };
    let _ = e2;
    for (i, &d) in digs[..nd].iter().enumerate() {
        *guesses += 1;
        let last = i + 1 == nd;
        if last {
            let ok = if nd == 2 {
                let other = if digs[0] == d { digs[1] } else { digs[0] };
                assign_branch13(&mut st, cell, d, other)
            } else {
                assign_branch14_wide(&mut st, cell, d)
            };
            if ok && solve14pair::<BOXONLY, K>(st, guesses, out, ctx, depth + 1) {
                return true;
            }
            ctx.on_fail(cell);
            return false;
        }
        let mut child = st;
        let ok = if nd == 2 {
            let other = if digs[0] == d { digs[1] } else { digs[0] };
assign_branch13(&mut child, cell, d, other)
        } else {
            assign_branch14_wide(&mut child, cell, d)
        };
        if ok && solve14pair::<BOXONLY, K>(child, guesses, out, ctx, depth + 1) {
            return true;
        }
        ctx.on_fail(cell);
    }
    false
}



fn solve_puzzle14(
    p: &[u8; 81],
    guesses: &mut u64,
    mode: u8,
    coef: f32,
    bump_mul: f32,
    lc_bonus: f32,
    biv: f32,
    vord: u8,
    e3coef: f32,
) -> Option<State> {
    if mode == 10 {
        return solve_puzzle14q(p, guesses, coef, bump_mul, lc_bonus);
    }
    if mode == 14 {
        return solve_puzzle14root(p, guesses, coef, bump_mul, lc_bonus);
    }
    let mut given = [0u128; 9];
    let mut peer_union = [0u128; 9];
    let mut solved_packed = [0u32; 9];
    let mut solved = 0u128;
    for c in 0..81 {
        let v = p[c];
        if v >= b'1' && v <= b'9' {
            let d = (v - b'1') as usize;
            let bit = unsafe { *BIT.get_unchecked(c) };
            if solved & bit != 0 || peer_union[d] & bit != 0 {
                return None;
            }
            given[d] |= bit;
            peer_union[d] |= PEER[c];
            solved |= bit;
            solved_packed[d] = (solved_packed[d] + (1 << 16)) | BOX_BIT9[c];
        }
    }
    let mut b = [0u128; 9];
    for d in 0..9 {
        b[d] = (ALL & !peer_union[d] & !solved) | given[d];
    }
    let st = State11 {
        b,
        u: ALL & !solved,
        dirty: [0x1ff; 9],
        dirty_all: 0x1ff,
        solved_packed,
        band_dirty: 0x1ff,
    };
    let mut out = None;
    if mode == 0 {
        CTX14_REUSE.with(|c| {
            let mut ctx = c.borrow_mut();
            ctx.reset(coef, bump_mul, lc_bonus);
            ctx.biv = biv;
            ctx.vord = vord;
            ctx.e3coef = e3coef;
            solve14::<0>(st, guesses, &mut out, &mut ctx);
        });
        return out.map(|s| State {
            b: s.b,
            u: s.u,
            dirty: [0; 9],
            dirty_all: 0,
            solved_units: [0; 9],
            pairs_dirty: 0,
        });
    }
    let mut ctx = Ctx14::new(coef, bump_mul, lc_bonus);
    ctx.biv = biv;
    ctx.vord = vord;
    ctx.e3coef = e3coef;
    match mode {
        1 => { solve14::<1>(st, guesses, &mut out, &mut ctx); }
        2 => { solve14::<2>(st, guesses, &mut out, &mut ctx); }
        3 => { solve14::<3>(st, guesses, &mut out, &mut ctx); }
        4 => { solve14::<4>(st, guesses, &mut out, &mut ctx); }
        5 => { solve14::<5>(st, guesses, &mut out, &mut ctx); }
        6 => { solve14::<6>(st, guesses, &mut out, &mut ctx); }
        7 => { solve14::<7>(st, guesses, &mut out, &mut ctx); }
        8 => { solve14::<8>(st, guesses, &mut out, &mut ctx); }
        9 => { solve14::<9>(st, guesses, &mut out, &mut ctx); }
        11 => { solve14::<11>(st, guesses, &mut out, &mut ctx); }
        13 => { solve14::<13>(st, guesses, &mut out, &mut ctx); }
        16 => { solve14::<16>(st, guesses, &mut out, &mut ctx); }
        19 => { solve14::<19>(st, guesses, &mut out, &mut ctx); }
        15 => { solve14::<15>(st, guesses, &mut out, &mut ctx); }
        20 => { solve14::<20>(st, guesses, &mut out, &mut ctx); }
        21 => { solve14::<21>(st, guesses, &mut out, &mut ctx); }
        22 => { solve14::<22>(st, guesses, &mut out, &mut ctx); }
        23 => { solve14::<23>(st, guesses, &mut out, &mut ctx); }
        24 => { solve14::<24>(st, guesses, &mut out, &mut ctx); }
        25 => {
            CTX14_REUSE.with(|c| {
                let mut ctx = c.borrow_mut();
                ctx.reset(coef, bump_mul, lc_bonus);
                ctx.biv = biv;
                ctx.vord = vord;
                ctx.e3coef = e3coef;
                solve14::<0>(st, guesses, &mut out, &mut ctx);
            });
        }
        26 => { solve14::<26>(st, guesses, &mut out, &mut ctx); }
        27 => { solve14::<27>(st, guesses, &mut out, &mut ctx); }
        29 => { solve14::<29>(st, guesses, &mut out, &mut ctx); }
        30 => { solve14::<30>(st, guesses, &mut out, &mut ctx); }
        31 => { solve14::<31>(st, guesses, &mut out, &mut ctx); }
        32 => { solve14::<32>(st, guesses, &mut out, &mut ctx); }
        34 => { solve14::<34>(st, guesses, &mut out, &mut ctx); }
        35 => { solve14::<35>(st, guesses, &mut out, &mut ctx); }
        37 => { solve14::<37>(st, guesses, &mut out, &mut ctx); }
        40 => { solve14p::<0>(st, guesses, &mut out, &mut ctx, 0, false); }
        41 => { solve14p::<1>(st, guesses, &mut out, &mut ctx, 0, false); }
        42 => { solve14p::<2>(st, guesses, &mut out, &mut ctx, 0, false); }
        43 => { solve14p::<99>(st, guesses, &mut out, &mut ctx, 0, false); }
        44 => { solve14pair::<false, 99>(st, guesses, &mut out, &mut ctx, 0); }
        45 => { solve14pair::<true, 99>(st, guesses, &mut out, &mut ctx, 0); }
        46 => { solve14pair::<false, 0>(st, guesses, &mut out, &mut ctx, 0); }
        47 => { solve14pair::<false, 1>(st, guesses, &mut out, &mut ctx, 0); }
        48 => { solve14pair::<true, 0>(st, guesses, &mut out, &mut ctx, 0); }
        52 => { solve14::<52>(st, guesses, &mut out, &mut ctx); }
        53 => { solve14::<53>(st, guesses, &mut out, &mut ctx); }
        54 => { solve14::<54>(st, guesses, &mut out, &mut ctx); }
        _ => { solve14::<0>(st, guesses, &mut out, &mut ctx); }
    }
    out.map(|s| State {
        b: s.b,
        u: s.u,
        dirty: [0; 9],
        dirty_all: 0,
        solved_units: [0; 9],
        pairs_dirty: 0,
    })
}

// ---- Fase 15 champion: State11 with solved_box [u16;9] instead of
// solved_packed [u32;9] (208 B state copy vs 224 B), classic dirty
// arrays, scaled selection score (degree*5+bivp + 5*w). Same
// inference and guesses as the fase 14 champion (--v14). The
// combined (digit,box) dirty81 bitset variant was measured slower
// (-2,6/-4,6 %) and removed.
#[derive(Clone, Copy)]
struct State15 {
    b: [u128; 9],
    u: u128,
    dirty: [u16; 9],
    dirty_all: u16,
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
    st.dirty_all |= bb;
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
    true
}

#[inline]
fn band_digit15(st: &mut State15, d: usize) -> Option<bool> {
    let mut bd = st.b[d];
    let mats = band_mats14(bd);
    let mut changed = false;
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
                changed = true;
                st.dirty[d] |= unsafe { *TRIAD_BOXBIT.get_unchecked(k).get_unchecked(t) };
            }
        }
    }
    st.b[d] = bd;
    if changed {
        st.band_dirty |= 1u16 << d;
    }
    Some(changed)
}

fn propagate15(st: &mut State15) -> bool {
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
            for d in 0..9 {
                let mut s = singles & st.b[d];
                while s != 0 {
                    let c = s.trailing_zeros() as usize;
                    s &= s - 1;
                    if !assign_naked15(st, c, d) {
                        return false;
                    }
                }
            }
            continue;
        }
        if st.u == 0 {
            return true;
        }
        {
            let mut found = [std::mem::MaybeUninit::<u16>::uninit(); 81];
            let mut nf = 0usize;
            let all = st.dirty_all;
            st.dirty_all = 0;
            for d in 0..9 {
                let mut mask = (all | st.dirty[d]) & !st.solved_box[d];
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
                        debug_assert!(nf < 81);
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
        return true;
    }
}

fn solve15(
    mut st: State15,
    guesses: &mut u64,
    out: &mut Option<State15>,
    ctx: &mut Ctx14,
) -> bool {
    if !propagate15(&mut st) {
        return false;
    }
    if st.u == 0 {
        *out = Some(st);
        return true;
    }
    let (mut once, mut twice, mut thrice, mut four) = (0u128, 0u128, 0u128, 0u128);
    for d in 0..9 {
        let m = st.b[d];
        four |= thrice & m;
        thrice |= twice & m;
        twice |= once & m;
        once |= m;
    }
    let e2 = st.u & twice & !thrice;
    let e3 = st.u & thrice & !four;
    let cand = if e2 != 0 { e2 } else if e3 != 0 { e3 } else { st.u };
    let mut cell = usize::MAX;
    let mut best_score = f32::NEG_INFINITY;
    let mut m = cand;
    while m != 0 {
        let c = m.trailing_zeros() as usize;
        m &= m - 1;
        let peer = unsafe { *PEER.get_unchecked(c) };
        let degree = (peer & st.u).count_ones();
        let bivp = (peer & e2).count_ones();
        let score = (degree * 5 + bivp) as f32 + 5.0 * ctx.coef * ctx.w[c];
        if cell == usize::MAX || score > best_score { // NaN-proof: un score NaN (coef 0 x peso inf) no debe dejar cell=MAX
            best_score = score;
            cell = c;
        }
    }
    let bit = unsafe { *BIT.get_unchecked(cell) };
    let mut digs = [0usize; 9];
    let mut nd = 0usize;
    for d in 0..9 {
        if st.b[d] & bit != 0 {
            digs[nd] = d;
            nd += 1;
        }
    }
    for (i, &d) in digs[..nd].iter().enumerate() {
        *guesses += 1;
        let last = i + 1 == nd;
        if last {
            let ok = if nd == 2 {
                let other = if digs[0] == d { digs[1] } else { digs[0] };
                assign_branch15(&mut st, cell, d, other)
            } else {
                assign_branch15_wide(&mut st, cell, d)
            };
            if ok && solve15(st, guesses, out, ctx) {
                return true;
            }
            ctx.on_fail(cell);
            return false;
        }
        let mut child = st;
        let ok = if nd == 2 {
            let other = if digs[0] == d { digs[1] } else { digs[0] };
            assign_branch15(&mut child, cell, d, other)
        } else {
            assign_branch15_wide(&mut child, cell, d)
        };
        if ok && solve15(child, guesses, out, ctx) {
            return true;
        }
        ctx.on_fail(cell);
    }
    false
}

fn solve_puzzle15(
    p: &[u8; 81],
    guesses: &mut u64,
    coef: f32,
    bump_mul: f32,
) -> Option<State> {
    let mut given = [0u128; 9];
    let mut peer_union = [0u128; 9];
    let mut solved_box = [0u16; 9];
    let mut solved = 0u128;
    for c in 0..81 {
        let v = p[c];
        if v >= b'1' && v <= b'9' {
            let d = (v - b'1') as usize;
            let bit = unsafe { *BIT.get_unchecked(c) };
            if solved & bit != 0 || peer_union[d] & bit != 0 {
                return None;
            }
            given[d] |= bit;
            peer_union[d] |= PEER[c];
            solved |= bit;
            solved_box[d] |= unsafe { *BOX_BIT9.get_unchecked(c) as u16 };
        }
    }
    let mut b = [0u128; 9];
    for d in 0..9 {
        b[d] = (ALL & !peer_union[d] & !solved) | given[d];
    }
    let st = State15 {
        b,
        u: ALL & !solved,
        dirty: [0x1ff; 9],
        dirty_all: 0x1ff,
        solved_box,
        band_dirty: 0x1ff,
    };
    let mut out = None;
    CTX14_REUSE.with(|c| {
        let mut ctx = c.borrow_mut();
        ctx.reset(coef, bump_mul, 0.0);
        ctx.biv = 0.2;
        ctx.vord = 0;
        ctx.e3coef = 0.0;
        solve15(st, guesses, &mut out, &mut ctx);
    });
    out.map(|s| State {
        b: s.b,
        u: s.u,
        dirty: [0; 9],
        dirty_all: 0,
        solved_units: [0; 9],
        pairs_dirty: 0,
    })
}

// ---- Fase 18 experiments on the fase 15 core (--v18 MODE bits) ----
// 1: row/col hidden singles at branch node (band matching does not
//    assign them: it only eliminates unsupported triads).
// 2: box naked pairs at branch node (via e2 cells, cheap subset of
//    the fase 14 pairs-at-node that cost -14/-20 %).
// 4: include e3 cells in branch selection with score penalty
//    (ctx.e3coef, scaled-score units).
// 8: box hidden pairs at branch node.
// 16: activity bump to unresolved peers on failure (ABS/VSIDS-like).
// 32: nonlinear bivalue-peer bonus (bivp^2 instead of bivp).
fn hidden_rc18(st: &mut State15) -> Option<bool> {
    let mut found = [(0u8, 0u8); 36];
    let mut nf = 0usize;
    for d in 0..9 {
        if st.solved_box[d] == 0x1ff { continue; }
        let bd = st.b[d];
        let bdu = bd & st.u;
        for r in 0..9 {
            let row = unsafe { *ROW.get_unchecked(r) };
            let m = bdu & row;
            if m == 0 {
                if bd & row == 0 { return None; }
            } else if m & (m - 1) == 0 && nf < 36 {
                found[nf] = (m.trailing_zeros() as u8, d as u8);
                nf += 1;
            }
            let col = unsafe { *COL.get_unchecked(r) };
            let m = bdu & col;
            if m == 0 {
                if bd & col == 0 { return None; }
            } else if m & (m - 1) == 0 && nf < 36 {
                found[nf] = (m.trailing_zeros() as u8, d as u8);
                nf += 1;
            }
        }
    }
    let mut any = false;
    for &(c, d) in &found[..nf] {
        if st.u & unsafe { *BIT.get_unchecked(c as usize) } != 0 {
            if !assign_hidden15(st, c as usize, d as usize) { return None; }
            any = true;
        }
    }
    Some(any)
}

fn box_pairs18(st: &mut State15, e2: u128) -> bool {
    // Signature of each e2 cell: its two digits as a 9-bit mask.
    let mut cells = [(0u8, 0u16); 40];
    let mut nc = 0usize;
    let mut m = e2;
    while m != 0 && nc < 40 {
        let c = m.trailing_zeros() as usize;
        m &= m - 1;
        let bit = unsafe { *BIT.get_unchecked(c) };
        let mut sig = 0u16;
        for d in 0..9 {
            if st.b[d] & bit != 0 { sig |= 1u16 << d; }
        }
        cells[nc] = (c as u8, sig);
        nc += 1;
    }
    let mut changed = false;
    for i in 0..nc {
        for j in (i + 1)..nc {
            let (ci, si) = cells[i];
            let (cj, sj) = cells[j];
            if si != sj { continue; }
            let bx = unsafe { *BOX_OF.get_unchecked(ci as usize) } as usize;
            if unsafe { *BOX_OF.get_unchecked(cj as usize) } as usize != bx { continue; }
            let others = unsafe { *BOX.get_unchecked(bx) } & st.u
                & !unsafe { *BIT.get_unchecked(ci as usize) }
                & !unsafe { *BIT.get_unchecked(cj as usize) };
            if others == 0 { continue; }
            let mut sig = si;
            while sig != 0 {
                let d = sig.trailing_zeros() as usize;
                sig &= sig - 1;
                if st.b[d] & others != 0 {
                    st.b[d] &= !others;
                    st.band_dirty |= 1u16 << d;
                    st.dirty[d] |= 1u16 << bx;
                    changed = true;
                }
            }
        }
    }
    changed
}

fn box_hidden_pairs18(st: &mut State15) -> bool {
    let mut changed = false;
    for bx in 0..9 {
        let boxm = unsafe { *BOX.get_unchecked(bx) };
        // placement mask per digit within the box
        let mut place = [0u128; 9];
        for d in 0..9 { place[d] = st.b[d] & st.u & boxm; }
        for d1 in 0..9 {
            let m1 = place[d1];
            if m1.count_ones() != 2 { continue; }
            for d2 in (d1 + 1)..9 {
                if place[d2] != m1 { continue; }
                for dd in 0..9 {
                    if dd == d1 || dd == d2 { continue; }
                    if st.b[dd] & m1 != 0 {
                        st.b[dd] &= !m1;
                        st.band_dirty |= 1u16 << dd;
                        st.dirty[dd] |= 1u16 << bx;
                        changed = true;
                    }
                }
            }
        }
    }
    changed
}

fn solve18(
    mut st: State15,
    guesses: &mut u64,
    out: &mut Option<State15>,
    ctx: &mut Ctx14,
    mode: u16,
    depth: u32,
) -> bool {
    loop {
        if !propagate15(&mut st) {
            return false;
        }
        if st.u == 0 {
            *out = Some(st);
            return true;
        }
        if mode & 1 != 0 {
            match hidden_rc18(&mut st) {
                None => return false,
                Some(true) => continue,
                Some(false) => {}
            }
        }
        if (mode & 8 != 0 || (mode & 2048 != 0 && depth == 0))
            && box_hidden_pairs18(&mut st) {
            continue;
        }
        break;
    }
    let (mut once, mut twice, mut thrice, mut four) = (0u128, 0u128, 0u128, 0u128);
    for d in 0..9 {
        let mm = st.b[d];
        four |= thrice & mm;
        thrice |= twice & mm;
        twice |= once & mm;
        once |= mm;
    }
    let e2 = st.u & twice & !thrice;
    let e3 = st.u & thrice & !four;
    let pairs_ok = mode & 2 != 0
        && (mode & 512 == 0 || st.u.count_ones() as f32 <= ctx.e3coef)
        || (mode & 2048 != 0 && depth == 0);
    if pairs_ok && e2 != 0 && box_pairs18(&mut st, e2) {
        return solve18(st, guesses, out, ctx, mode, depth);
    }
    let cand = if mode & 4 != 0 && e2 != 0
        && (mode & 1024 == 0 || e2.count_ones() as f32 <= ctx.lc_bonus) {
        e2 | e3
    } else if e2 != 0 { e2 } else if e3 != 0 { e3 } else { st.u };
    // NaN-proof sin rama por iteracion: cand != 0 siempre (st.u != 0),
    // asi que cell arranca en el primer candidato; un score NaN
    // (coef 0 x peso inf) nunca gana la comparacion y cell nunca
    // queda en usize::MAX (auditoria H1).
    let mut cell = cand.trailing_zeros() as usize;
    let mut best_score = f32::NEG_INFINITY;
    let mut m = cand;
    while m != 0 {
        let c = m.trailing_zeros() as usize;
        m &= m - 1;
        let peer = unsafe { *PEER.get_unchecked(c) };
        let degree = (peer & st.u).count_ones();
        let bivp = (peer & e2).count_ones();
        let biv_term = if mode & 32 != 0 { bivp * bivp } else { bivp };
        let domdeg = if mode & 64 != 0 {
            bivp * 5 + (peer & e3).count_ones() * 2
        } else { 0 };
        let mut score = (degree * 5 + biv_term + domdeg) as f32
            + 5.0 * ctx.coef * ctx.w[c];
        if mode & 4 != 0 && e2 & unsafe { *BIT.get_unchecked(c) } == 0 {
            score -= ctx.e3coef;
        }
        if score > best_score {
            best_score = score;
            cell = c;
        }
    }
    let bit = unsafe { *BIT.get_unchecked(cell) };
    let mut digs = [0usize; 9];
    let mut nd = 0usize;
    for d in 0..9 {
        if st.b[d] & bit != 0 {
            digs[nd] = d;
            nd += 1;
        }
    }
    if mode & (128 | 256) != 0 && nd == 2 {
        let peer = unsafe { *PEER.get_unchecked(cell) } & st.u;
        let e0 = (st.b[digs[0]] & peer).count_ones();
        let e1 = (st.b[digs[1]] & peer).count_ones();
        if (mode & 128 != 0 && e1 > e0) || (mode & 256 != 0 && e1 < e0) {
            digs.swap(0, 1);
        }
    }
    for (i, &d) in digs[..nd].iter().enumerate() {
        *guesses += 1;
        let last = i + 1 == nd;
        if last {
            let ok = if nd == 2 {
                let other = if digs[0] == d { digs[1] } else { digs[0] };
                assign_branch15(&mut st, cell, d, other)
            } else {
                assign_branch15_wide(&mut st, cell, d)
            };
            if ok && solve18(st, guesses, out, ctx, mode, depth) {
                return true;
            }
            on_fail18(ctx, cell, &st, mode);
            return false;
        }
        let mut child = st;
        let ok = if nd == 2 {
            let other = if digs[0] == d { digs[1] } else { digs[0] };
            assign_branch15(&mut child, cell, d, other)
        } else {
            assign_branch15_wide(&mut child, cell, d)
        };
        if ok && solve18(child, guesses, out, ctx, mode, depth + 1) {
            return true;
        }
        on_fail18(ctx, cell, &st, mode);
    }
    false
}

#[inline]
fn on_fail18(ctx: &mut Ctx14, cell: usize, st: &State15, mode: u16) {
    if mode & 16 != 0 {
        let bump = ctx.bump;
        for &p in unsafe { super::PEERS.get_unchecked(cell) } {
            let p = p as usize;
            if st.u & unsafe { *BIT.get_unchecked(p) } != 0 {
                if ctx.w[p] == 0.0 && ctx.ntouched < 81 {
                    ctx.touched[ctx.ntouched] = p as u8;
                    ctx.ntouched += 1;
                }
                ctx.w[p] += 0.1 * bump;
            }
        }
    }
    ctx.on_fail(cell);
}

fn solve_puzzle18(p: &[u8; 81], guesses: &mut u64, mode: u16, pen: f32, e2max: f32) -> Option<State> {
    let mut given = [0u128; 9];
    let mut peer_union = [0u128; 9];
    let mut solved_box = [0u16; 9];
    let mut solved = 0u128;
    for c in 0..81 {
        let v = p[c];
        if v >= b'1' && v <= b'9' {
            let d = (v - b'1') as usize;
            let bit = unsafe { *BIT.get_unchecked(c) };
            if solved & bit != 0 || peer_union[d] & bit != 0 {
                return None;
            }
            given[d] |= bit;
            peer_union[d] |= PEER[c];
            solved |= bit;
            solved_box[d] |= unsafe { *BOX_BIT9.get_unchecked(c) as u16 };
        }
    }
    let mut b = [0u128; 9];
    for d in 0..9 {
        b[d] = (ALL & !peer_union[d] & !solved) | given[d];
    }
    let st = State15 {
        b,
        u: ALL & !solved,
        dirty: [0x1ff; 9],
        dirty_all: 0x1ff,
        solved_box,
        band_dirty: 0x1ff,
    };
    let mut out = None;
    CTX14_REUSE.with(|c| {
        let mut ctx = c.borrow_mut();
        ctx.reset(1.0, 1.015, 0.0);
        ctx.biv = 0.2;
        ctx.vord = 0;
        ctx.e3coef = pen;
        ctx.lc_bonus = e2max;
        solve18(st, guesses, &mut out, &mut ctx, mode, 0);
    });
    out.map(|s| State {
        b: s.b,
        u: s.u,
        dirty: [0; 9],
        dirty_all: 0,
        solved_units: [0; 9],
        pairs_dirty: 0,
    })
}

// Fase 18 selection variant: when few bivalue cells exist (<=2),
// also consider trivalue cells with a score penalty (30 scaled
// units). MRV relaxed only where the bivalue choice is poor.
fn solve18sel(
    mut st: State15,
    guesses: &mut u64,
    out: &mut Option<State15>,
    ctx: &mut Ctx14,
) -> bool {
    if !propagate15(&mut st) {
        return false;
    }
    if st.u == 0 {
        *out = Some(st);
        return true;
    }
    let (mut once, mut twice, mut thrice, mut four) = (0u128, 0u128, 0u128, 0u128);
    for d in 0..9 {
        let mm = st.b[d];
        four |= thrice & mm;
        thrice |= twice & mm;
        twice |= once & mm;
        once |= mm;
    }
    let e2 = st.u & twice & !thrice;
    let e3 = st.u & thrice & !four;
    let ne2 = e2.count_ones();
    let (cand, pen) = if ne2 == 0 {
        if e3 != 0 { (e3, 0.0) } else { (st.u, 0.0) }
    } else if ne2 as f32 <= ctx.lc_bonus {
        (e2 | e3, ctx.e3coef)
    } else {
        (e2, 0.0)
    };
    let mut cell = usize::MAX;
    let mut best_score = f32::NEG_INFINITY;
    let mut m = cand;
    while m != 0 {
        let c = m.trailing_zeros() as usize;
        m &= m - 1;
        let peer = unsafe { *PEER.get_unchecked(c) };
        let degree = (peer & st.u).count_ones();
        let bivp = (peer & e2).count_ones();
        let mut score = (degree as f32 * ctx.biv + bivp as f32) + 5.0 * ctx.coef * ctx.w[c];
        if pen != 0.0 && e2 & unsafe { *BIT.get_unchecked(c) } == 0 {
            score -= pen;
        }
        if cell == usize::MAX || score > best_score { // NaN-proof: un score NaN (coef 0 x peso inf) no debe dejar cell=MAX
            best_score = score;
            cell = c;
        }
    }
    let bit = unsafe { *BIT.get_unchecked(cell) };
    let mut digs = [0usize; 9];
    let mut nd = 0usize;
    for d in 0..9 {
        if st.b[d] & bit != 0 {
            digs[nd] = d;
            nd += 1;
        }
    }
    for (i, &d) in digs[..nd].iter().enumerate() {
        *guesses += 1;
        let last = i + 1 == nd;
        if last {
            let ok = if nd == 2 {
                let other = if digs[0] == d { digs[1] } else { digs[0] };
                assign_branch15(&mut st, cell, d, other)
            } else {
                assign_branch15_wide(&mut st, cell, d)
            };
            if ok && solve18sel(st, guesses, out, ctx) {
                return true;
            }
            ctx.on_fail(cell);
            return false;
        }
        let mut child = st;
        let ok = if nd == 2 {
            let other = if digs[0] == d { digs[1] } else { digs[0] };
            assign_branch15(&mut child, cell, d, other)
        } else {
            assign_branch15_wide(&mut child, cell, d)
        };
        if ok && solve18sel(child, guesses, out, ctx) {
            return true;
        }
        ctx.on_fail(cell);
    }
    false
}

fn solve_puzzle18sel(p: &[u8; 81], guesses: &mut u64, pen: f32, e2max: u32, coef: f32, bump: f32, degw: f32) -> Option<State> {
    let mut given = [0u128; 9];
    let mut peer_union = [0u128; 9];
    let mut solved_box = [0u16; 9];
    let mut solved = 0u128;
    for c in 0..81 {
        let v = p[c];
        if v >= b'1' && v <= b'9' {
            let d = (v - b'1') as usize;
            let bit = unsafe { *BIT.get_unchecked(c) };
            if solved & bit != 0 || peer_union[d] & bit != 0 {
                return None;
            }
            given[d] |= bit;
            peer_union[d] |= PEER[c];
            solved |= bit;
            solved_box[d] |= unsafe { *BOX_BIT9.get_unchecked(c) as u16 };
        }
    }
    let mut b = [0u128; 9];
    for d in 0..9 {
        b[d] = (ALL & !peer_union[d] & !solved) | given[d];
    }
    let st = State15 {
        b,
        u: ALL & !solved,
        dirty: [0x1ff; 9],
        dirty_all: 0x1ff,
        solved_box,
        band_dirty: 0x1ff,
    };
    let mut out = None;
    CTX14_REUSE.with(|c| {
        let mut ctx = c.borrow_mut();
        ctx.reset(coef, bump, 0.0);
        ctx.biv = degw;
        ctx.vord = 0;
        ctx.e3coef = pen;
        ctx.lc_bonus = e2max as f32;
        solve18sel(st, guesses, &mut out, &mut ctx);
    });
    out.map(|s| State {
        b: s.b,
        u: s.u,
        dirty: [0; 9],
        dirty_all: 0,
        solved_units: [0; 9],
        pairs_dirty: 0,
    })
}

// ---- Fase 19 experiments (--v19 MODE bits) ----
// 1: band matching to internal fixpoint (only opposite-orientation
//    matrices rechecked after an elimination round).
// 2: admit e4 cells too when e2<=2 (penalty ctx19.pen2).
// 4: hidden scan with bdu = bd (solved bit of d excluded by
//    solved_box mask; other solved cells hold no bd bit).
// 8: singles by cell loop when few singles.
// 16: value order by digit frequency (solved_box popcount desc).
// 32: e2/e3 via 3-way atleast sets (more ops, shorter chains).
// 64: band eliminations combined via triad union per matrix.
// 128: selection weights pre-scaled x5 in ctx (score identical).
// 256: degree approx via unit unresolved counts (27 popcounts/node).
// 512: bivp approx via unit e2 counts.
// 1024: naked singles batched per digit (peer union).
// 2048: admit e3 also when ne2<=4 and <=20 cells remain.
// 4096: penalty reduced by 10 per missing bivalue cell.
// 8192: value order by eliminations desc, only nd>=3.
// 16384: value order by digit frequency asc.
// 32768: refined dirty marking: skip band/hidden dirty when the
//    assignment eliminates nothing / empties no triad; hidden dirty
//    only boxes where elimination actually happened (PEXT boxmask).
struct Ctx19 {
    w: [f32; 81], // 5 * dom/wdeg weight
    bump: f32,    // 5 * bump
    touched: [u8; 81],
    ntouched: usize,
    pen: f32,
    pen2: f32,
    e2max: u32,
    degw: f32,
    bivw: f32,
    coef: f32,
    bump_mul: f32,
    e3w: f32,
    vord: i32,
    umax: u32,
    dmin: u32,
}
impl Ctx19 {
    #[inline]
    fn on_fail(&mut self, cell: usize) {
        if self.w[cell] == 0.0 && self.ntouched < 81 {
            self.touched[self.ntouched] = cell as u8;
            self.ntouched += 1;
        }
        self.w[cell] += self.bump;
        self.bump *= self.bump_mul;
    }
    fn reset(&mut self, pen: f32, pen2: f32, e2max: u32) {
        for i in 0..self.ntouched {
            self.w[self.touched[i] as usize] = 0.0;
        }
        self.ntouched = 0;
        self.bump = 5.0 * self.coef;
        self.pen = pen;
        self.pen2 = pen2;
        self.e2max = e2max;
    }
}
thread_local! {
    static CTX19_REUSE: std::cell::RefCell<Ctx19> =
        std::cell::RefCell::new(Ctx19 { w: [0.0; 81], bump: 5.0, touched: [0; 81], ntouched: 0, pen: 40.0, pen2: 80.0, e2max: 2, degw: 7.0, bivw: 1.0, coef: 1.0, bump_mul: 1.015, e3w: 0.0, vord: 0, umax: 99, dmin: 0 });
}

#[inline(always)]
fn boxmask19(elim: u128) -> u16 {
    // Box presence mask of elim cells: y bit p = elim in column of p
    // within its box rows; x bit at triad start = elim in that box.
    let y = elim | (elim >> 9) | (elim >> 18);
    let x = y | (y >> 1) | (y >> 2);
    pext64(x as u64, 0x1240_0002_4800_0049) as u16
}

/// Triad masks (H,V) containing cell c, for presence checks.
#[inline(always)]
fn triads_of19(c: usize) -> (u128, u128) {
    let r = c / 9;
    let k = c % 9;
    let th = unsafe { *TRIAD_H.get_unchecked((r / 3) * 9 + (r % 3) * 3 + k / 3) };
    let tv = unsafe { *TRIAD_V.get_unchecked((k / 3) * 9 + (r / 3) * 3 + k % 3) };
    (th, tv)
}

#[inline(always)]
#[cold]
fn assign_naked19(st: &mut State15, c: usize, d: usize) -> bool {
    let bit = unsafe { *BIT.get_unchecked(c) };
    if st.u & bit == 0 || st.b[d] & bit == 0 {
        return false;
    }
    st.u &= !bit;
    let peer = unsafe { *PEER.get_unchecked(c) };
    let elim = st.b[d] & peer & st.u;
    st.b[d] &= !peer;
    st.solved_box[d] |= unsafe { *BOX_BIT9.get_unchecked(c) as u16 };
    if elim != 0 {
        st.band_dirty |= 1u16 << d;
        st.dirty[d] |= boxmask19(elim);
    }
    true
}

#[inline(always)]
#[cold]
fn assign_hidden19(st: &mut State15, c: usize, d: usize) -> bool {
    let bit = unsafe { *BIT.get_unchecked(c) };
    if st.u & bit == 0 {
        return st.b[d] & bit != 0;
    }
    if st.b[d] & bit == 0 {
        return false;
    }
    st.u &= !bit;
    let nbit = !bit;
    let (th, tv) = triads_of19(c);
    let mut present = 0u16;
    for dd in 0..9 {
        if st.b[dd] & bit != 0 {
            // Band matrices of dd change only if c was the last
            // candidate of its H or V triad for dd.
            if dd != d
                && ((st.b[dd] & th) & nbit == 0 || (st.b[dd] & tv) & nbit == 0)
            {
                present |= 1u16 << dd;
            }
            st.b[dd] &= nbit;
        }
    }
    let peer = unsafe { *PEER.get_unchecked(c) };
    let elim = st.b[d] & peer & st.u;
    st.b[d] |= bit;
    st.b[d] &= !peer;
    if elim != 0 {
        present |= 1u16 << d;
        st.dirty[d] |= boxmask19(elim);
    }
    st.band_dirty |= present;
    let bb = unsafe { *BOX_BIT9.get_unchecked(c) as u16 };
    st.solved_box[d] |= bb;
    st.dirty_all |= bb;
    true
}

#[inline(always)]
#[cold]
fn assign_branch19(st: &mut State15, c: usize, d: usize, other: usize) -> bool {
    let bit = unsafe { *BIT.get_unchecked(c) };
    if st.u & bit == 0 || st.b[d] & bit == 0 {
        return false;
    }
    st.u &= !bit;
    let nbit = !bit;
    let (th, tv) = triads_of19(c);
    if (st.b[other] & th) & nbit == 0 || (st.b[other] & tv) & nbit == 0 {
        st.band_dirty |= 1u16 << other;
    }
    st.b[d] &= nbit;
    st.b[other] &= nbit;
    let peer = unsafe { *PEER.get_unchecked(c) };
    let elim = st.b[d] & peer & st.u;
    st.b[d] |= bit;
    st.b[d] &= !peer;
    let bb = unsafe { *BOX_BIT9.get_unchecked(c) as u16 };
    st.solved_box[d] |= bb;
    if elim != 0 {
        st.band_dirty |= 1u16 << d;
        st.dirty[d] |= boxmask19(elim);
    }
    st.dirty[d] |= bb;
    st.dirty[other] |= bb;
    true
}

#[inline(always)]
#[cold]
fn assign_branch19_wide(st: &mut State15, c: usize, d: usize) -> bool {
    let bit = unsafe { *BIT.get_unchecked(c) };
    if st.u & bit == 0 {
        return st.b[d] & bit != 0;
    }
    if st.b[d] & bit == 0 {
        return false;
    }
    st.u &= !bit;
    let nbit = !bit;
    let (th, tv) = triads_of19(c);
    let bb = unsafe { *BOX_BIT9.get_unchecked(c) as u16 };
    for dd in 0..9 {
        if st.b[dd] & bit != 0 {
            if dd != d
                && ((st.b[dd] & th) & nbit == 0 || (st.b[dd] & tv) & nbit == 0)
            {
                st.band_dirty |= 1u16 << dd;
            }
            st.b[dd] &= nbit;
            st.dirty[dd] |= bb;
        }
    }
    let peer = unsafe { *PEER.get_unchecked(c) };
    let elim = st.b[d] & peer & st.u;
    st.b[d] |= bit;
    st.b[d] &= !peer;
    st.solved_box[d] |= bb;
    if elim != 0 {
        st.band_dirty |= 1u16 << d;
        st.dirty[d] |= boxmask19(elim);
    }
    true
}

#[cold]
fn band_digit19<const MODE: u16>(st: &mut State15, d: usize) -> Option<bool> {
    let mut bd = st.b[d];
    let mut mats = band_mats14(bd);
    let mut changed = false;
    let mut todo: u16 = 0x3f;
    'rounds: loop {
    let mut next_todo: u16 = 0;
    for k in 0..6 {
        if todo & (1u16 << k) == 0 { continue; }
        let unsup0 = unsafe { *MATCH_UNSUP.get_unchecked(mats[k] as usize) };
        if unsup0 & 0x8000 != 0 {
            return None;
        }
        if MODE & 64 != 0 {
            let mut union = 0u128;
            let mut boxbits = 0u16;
            let mut unsup = unsup0;
            while unsup != 0 {
                let t = unsup.trailing_zeros() as usize;
                unsup &= unsup - 1;
                union |= unsafe { *TRIAD_ALL.get_unchecked(k).get_unchecked(t) };
                boxbits |= unsafe { *TRIAD_BOXBIT.get_unchecked(k).get_unchecked(t) };
                if MODE & 1 != 0 {
                    next_todo |= if k < 3 { 1u16 << (3 + t % 3) } else { 1u16 << (t / 3) };
                }
            }
            let elim = bd & st.u & union;
            if elim != 0 {
                bd &= !elim;
                changed = true;
                st.dirty[d] |= boxbits;
            }
            continue;
        }
        let mut unsup = unsup0;
        while unsup != 0 {
            let t = unsup.trailing_zeros() as usize;
            unsup &= unsup - 1;
            let elim = bd & st.u & unsafe { *TRIAD_ALL.get_unchecked(k).get_unchecked(t) };
            if elim != 0 {
                bd &= !elim;
                changed = true;
                st.dirty[d] |= unsafe { *TRIAD_BOXBIT.get_unchecked(k).get_unchecked(t) };
                if MODE & 1 != 0 {
                    next_todo |= if k < 3 { 1u16 << (3 + t % 3) } else { 1u16 << (t / 3) };
                }
            }
        }
    }
    if MODE & 1 == 0 || next_todo == 0 {
        break 'rounds;
    }
    // Recompute matrices from the reduced board; only opposite
    // orientation matrices can gain unsupported triads.
    mats = band_mats14(bd);
    todo = next_todo;
    }
    st.b[d] = bd;
    if changed && MODE & 1 == 0 {
        st.band_dirty |= 1u16 << d;
    }
    Some(changed)
}


#[cold]
fn propagate19<const MODE: u16>(st: &mut State15) -> bool {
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
            if MODE & 1024 != 0 {
                for d in 0..9 {
                    let sd = singles & st.b[d];
                    if sd == 0 { continue; }
                    let mut peer_union = 0u128;
                    let mut boxes = 0u16;
                    let mut s2 = sd;
                    while s2 != 0 {
                        let c = s2.trailing_zeros() as usize;
                        s2 &= s2 - 1;
                        peer_union |= unsafe { *PEER.get_unchecked(c) };
                        boxes |= unsafe { *BOX_BIT9.get_unchecked(c) as u16 };
                    }
                    if sd & peer_union != 0 { return false; }
                    st.u &= !sd;
                    st.band_dirty |= 1u16 << d;
                    st.b[d] &= !peer_union;
                    st.solved_box[d] |= boxes;
                    // affected boxes: boxes of peers (row/col boxes)
                    let mut aff = 0u16;
                    let mut s3 = sd;
                    while s3 != 0 {
                        let c = s3.trailing_zeros() as usize;
                        s3 &= s3 - 1;
                        aff |= unsafe { *AFFECTED_BOX9.get_unchecked(c) as u16 };
                    }
                    st.dirty[d] |= aff;
                }
                continue;
            }
            if MODE & 8 != 0 && singles.count_ones() <= 3 {
                let mut s = singles;
                while s != 0 {
                    let c = s.trailing_zeros() as usize;
                    s &= s - 1;
                    let bit = unsafe { *BIT.get_unchecked(c) };
                    if st.u & bit == 0 { continue; }
                    let mut d = 0usize;
                    while d < 9 && st.b[d] & bit == 0 { d += 1; }
                    if d == 9 || !assign_naked15(st, c, d) {
                        return false;
                    }
                }
                continue;
            }
            for d in 0..9 {
                let mut s = singles & st.b[d];
                while s != 0 {
                    let c = s.trailing_zeros() as usize;
                    s &= s - 1;
                    if !(if MODE & 32768 != 0 { assign_naked19(st, c, d) } else { assign_naked15(st, c, d) }) {
                        return false;
                    }
                }
            }
            continue;
        }
        if st.u == 0 {
            return true;
        }
        {
            let mut found = [std::mem::MaybeUninit::<u16>::uninit(); 81];
            let mut nf = 0usize;
            let all = st.dirty_all;
            st.dirty_all = 0;
            for d in 0..9 {
                let mut mask = (all | st.dirty[d]) & !st.solved_box[d];
                st.dirty[d] = 0;
                if mask == 0 {
                    continue;
                }
                let bd = st.b[d];
                let bdu = if MODE & 4 != 0 { bd } else { bd & st.u };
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
                        debug_assert!(nf < 81);
                        found[nf].write((m.trailing_zeros() as u16) | ((d as u16) << 8));
                        nf += 1;
                    }
                }
            }
            if nf > 0 {
                for j in 0..nf {
                    let cd = unsafe { found[j].assume_init() };
                    if !(if MODE & 32768 != 0 { assign_hidden19(st, (cd & 0xff) as usize, (cd >> 8) as usize) } else { assign_hidden15(st, (cd & 0xff) as usize, (cd >> 8) as usize) }) {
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
                match band_digit19::<MODE>(st, d) {
                    None => return false,
                    Some(ch) => changed |= ch,
                }
            }
            if changed {
                continue;
            }
        }
        return true;
    }
}


#[cold]
fn solve19<const MODE: u16>(
    mut st: State15,
    guesses: &mut u64,
    out: &mut Option<State15>,
    ctx: &mut Ctx19,
    depth: u32,
) -> bool {
    if !propagate19::<MODE>(&mut st) {
        return false;
    }
    if st.u == 0 {
        *out = Some(st);
        return true;
    }
    let (e2, e3, e4) = if MODE & 32 != 0 {
        // 3-way atleast sets per digit group, then combine.
        let (mut o, mut t, mut u3) = ([0u128; 3], [0u128; 3], [0u128; 3]);
        for g in 0..3 {
            for d in g * 3..g * 3 + 3 {
                let mm = st.b[d];
                u3[g] |= t[g] & mm;
                t[g] |= o[g] & mm;
                o[g] |= mm;
            }
        }
        let a2 = t[0] | t[1] | t[2] | (o[0] & o[1]) | (o[0] & o[2]) | (o[1] & o[2]);
        let a3 = u3[0] | u3[1] | u3[2]
            | (t[0] & o[1]) | (t[0] & o[2]) | (t[1] & o[0])
            | (t[1] & o[2]) | (t[2] & o[0]) | (t[2] & o[1])
            | (o[0] & o[1] & o[2]);
        let a4 = (u3[0] & o[1]) | (u3[0] & o[2]) | (u3[1] & o[0])
            | (u3[1] & o[2]) | (u3[2] & o[0]) | (u3[2] & o[1])
            | (t[0] & t[1]) | (t[0] & t[2]) | (t[1] & t[2])
            | (t[0] & o[1] & o[2]) | (t[1] & o[0] & o[2]) | (t[2] & o[0] & o[1]);
        (st.u & a2 & !a3, st.u & a3 & !a4, st.u & a4)
    } else {
        let (mut once, mut twice, mut thrice, mut four) = (0u128, 0u128, 0u128, 0u128);
        for d in 0..9 {
            let mm = st.b[d];
            four |= thrice & mm;
            thrice |= twice & mm;
            twice |= once & mm;
            once |= mm;
        }
        (st.u & twice & !thrice, st.u & thrice & !four, st.u & four)
    };
    // e4 here is atleast-4; exact-4 needs atleast-5, only used as
    // admission pool when MODE&2 (penalty applies to all of it).
    let ne2 = e2.count_ones();
    let (cand, pen) = if ne2 == 0 {
        if e3 != 0 { (e3, 0.0) } else { (st.u, 0.0) }
    } else if ne2 <= 2 || (ne2 <= ctx.e2max && st.u.count_ones() <= ctx.umax && depth >= ctx.dmin)
        || (MODE & 2048 != 0 && ne2 <= 4 && st.u.count_ones() <= 20)
    {
        let p = if MODE & 4096 != 0 && ne2 < ctx.e2max {
            ctx.pen - 10.0 * (ctx.e2max - ne2) as f32
        } else {
            ctx.pen
        };
        if MODE & 2 != 0 { (e2 | e3 | e4, p) } else { (e2 | e3, p) }
    } else {
        (e2, 0.0)
    };
    let mut unit_u = [0u32; 27];
    let mut unit_e2 = [0u32; 27];
    if MODE & 256 != 0 {
        for i in 0..27 {
            unit_u[i] = (unsafe { *UNIT.get_unchecked(i) } & st.u).count_ones();
        }
    }
    if MODE & 512 != 0 {
        for i in 0..27 {
            unit_e2[i] = (unsafe { *UNIT.get_unchecked(i) } & e2).count_ones();
        }
    }
    let mut cell = usize::MAX;
    let mut best_score = f32::NEG_INFINITY;
    let mut m = cand;
    while m != 0 {
        let c = m.trailing_zeros() as usize;
        m &= m - 1;
        let peer = unsafe { *PEER.get_unchecked(c) };
        let degree = if MODE & 256 != 0 {
            unit_u[ROW_OF[c] as usize] + unit_u[9 + COL_OF[c] as usize]
                + unit_u[18 + BOX_OF[c] as usize]
        } else {
            (peer & st.u).count_ones()
        };
        if pen != 0.0 && e2 & unsafe { *BIT.get_unchecked(c) } == 0 {
            // Exact prefilter: bivp <= ne2, so this e3 cell cannot
            // beat the incumbent if even that bound loses.
            let bound = degree as f32 * ctx.degw + ne2 as f32 * ctx.bivw
                + ctx.w[c] - pen;
            if bound <= best_score {
                continue;
            }
        }
        let bivp = if MODE & 512 != 0 {
            unit_e2[ROW_OF[c] as usize] + unit_e2[9 + COL_OF[c] as usize]
                + unit_e2[18 + BOX_OF[c] as usize]
        } else {
            (peer & e2).count_ones()
        };
        let mut score = degree as f32 * ctx.degw + bivp as f32 * ctx.bivw + ctx.w[c];
        if ctx.e3w != 0.0 {
            score += ctx.e3w * (peer & e3).count_ones() as f32;
        }
        if pen != 0.0 && e2 & unsafe { *BIT.get_unchecked(c) } == 0 {
            score -= if MODE & 2 != 0 && e3 & unsafe { *BIT.get_unchecked(c) } == 0 {
                ctx.pen2
            } else {
                pen
            };
        }
        if cell == usize::MAX || score > best_score { // NaN-proof: un score NaN (coef 0 x peso inf) no debe dejar cell=MAX
            best_score = score;
            cell = c;
        }
    }
    let bit = unsafe { *BIT.get_unchecked(cell) };
    let mut digs = [0usize; 9];
    let mut nd = 0usize;
    for d in 0..9 {
        if st.b[d] & bit != 0 {
            digs[nd] = d;
            nd += 1;
        }
    }
    if (ctx.vord == 4 || ctx.vord == 5) && nd == 2 {
        let c0 = (st.b[digs[0]] & st.u).count_ones();
        let c1 = (st.b[digs[1]] & st.u).count_ones();
        if (ctx.vord == 4 && c0 > c1) || (ctx.vord == 5 && c0 < c1) {
            digs.swap(0, 1);
        }
    }
    if ctx.vord != 0 && nd > 1 && (ctx.vord == 3 || (ctx.vord == 1 && nd == 2) || (ctx.vord == 2 && nd >= 3)) {
        for i in 1..nd {
            let mut j = i;
            while j > 0
                && st.solved_box[digs[j]].count_ones()
                    < st.solved_box[digs[j - 1]].count_ones()
            {
                digs.swap(j, j - 1);
                j -= 1;
            }
        }
    }
    if MODE & 8192 != 0 && nd >= 3 {
        let peer = unsafe { *PEER.get_unchecked(cell) };
        let mut key = [0u32; 9];
        for i in 0..nd {
            key[i] = (st.b[digs[i]] & peer & st.u).count_ones();
        }
        for i in 1..nd {
            let mut j = i;
            while j > 0 && key[j] > key[j - 1] {
                digs.swap(j, j - 1);
                key.swap(j, j - 1);
                j -= 1;
            }
        }
    }
    if MODE & 16384 != 0 && nd > 1 {
        for i in 1..nd {
            let mut j = i;
            while j > 0
                && st.solved_box[digs[j]].count_ones()
                    < st.solved_box[digs[j - 1]].count_ones()
            {
                digs.swap(j, j - 1);
                j -= 1;
            }
        }
    }
    if MODE & 16 != 0 && nd > 1 {
        // Most-placed digit first (insertion sort, nd <= 9).
        for i in 1..nd {
            let mut j = i;
            while j > 0
                && st.solved_box[digs[j]].count_ones()
                    > st.solved_box[digs[j - 1]].count_ones()
            {
                digs.swap(j, j - 1);
                j -= 1;
            }
        }
    }
    for (i, &d) in digs[..nd].iter().enumerate() {
        *guesses += 1;
        let last = i + 1 == nd;
        if last {
            let ok = if nd == 2 {
                let other = if digs[0] == d { digs[1] } else { digs[0] };
                if MODE & 32768 != 0 { assign_branch19(&mut st, cell, d, other) } else { assign_branch15(&mut st, cell, d, other) }
            } else if MODE & 32768 != 0 {
                assign_branch19_wide(&mut st, cell, d)
            } else {
                assign_branch15_wide(&mut st, cell, d)
            };
            if ok && solve19::<MODE>(st, guesses, out, ctx, depth + 1) {
                return true;
            }
            ctx.on_fail(cell);
            return false;
        }
        let mut child = st;
        let ok = if nd == 2 {
            let other = if digs[0] == d { digs[1] } else { digs[0] };
            if MODE & 32768 != 0 { assign_branch19(&mut child, cell, d, other) } else { assign_branch15(&mut child, cell, d, other) }
        } else if MODE & 32768 != 0 {
            assign_branch19_wide(&mut child, cell, d)
        } else {
            assign_branch15_wide(&mut child, cell, d)
        };
        if ok && solve19::<MODE>(child, guesses, out, ctx, depth + 1) {
            return true;
        }
        ctx.on_fail(cell);
    }
    false
}


#[cold]
fn solve_puzzle19(p: &[u8; 81], guesses: &mut u64, mode: u16, pen: f32, pen2: f32, e2max: u32, degw: f32, bivw: f32, coef: f32, bump_mul: f32, e3w: f32, vord: i32, umax: u32, dmin: u32) -> Option<State> {
    let mut given = [0u128; 9];
    let mut peer_union = [0u128; 9];
    let mut solved_box = [0u16; 9];
    let mut solved = 0u128;
    for c in 0..81 {
        let v = p[c];
        if v >= b'1' && v <= b'9' {
            let d = (v - b'1') as usize;
            let bit = unsafe { *BIT.get_unchecked(c) };
            if solved & bit != 0 || peer_union[d] & bit != 0 {
                return None;
            }
            given[d] |= bit;
            peer_union[d] |= PEER[c];
            solved |= bit;
            solved_box[d] |= unsafe { *BOX_BIT9.get_unchecked(c) as u16 };
        }
    }
    let mut b = [0u128; 9];
    for d in 0..9 {
        b[d] = (ALL & !peer_union[d] & !solved) | given[d];
    }
    let st = State15 {
        b,
        u: ALL & !solved,
        dirty: [0x1ff; 9],
        dirty_all: 0x1ff,
        solved_box,
        band_dirty: 0x1ff,
    };
    let mut out = None;
    CTX19_REUSE.with(|c| {
        let mut ctx = c.borrow_mut();
        ctx.degw = degw;
        ctx.bivw = bivw;
        ctx.coef = coef;
        ctx.bump_mul = bump_mul;
        ctx.e3w = e3w;
        ctx.vord = vord;
        ctx.umax = umax;
        ctx.dmin = dmin;
        ctx.reset(pen, pen2, e2max);
        macro_rules! run {
            ($m:expr) => {
                solve19::<$m>(st, guesses, &mut out, &mut ctx, 0)
            };
        }
        match mode {
            0 => run!(0),
            1 => run!(1),
            2 => run!(2),
            4 => run!(4),
            8 => run!(8),
            16 => run!(16),
            32 => run!(32),
            64 => run!(64),
            128 => run!(128),
            65 => run!(65),
            5 => run!(5),
            9 => run!(9),
            3 => run!(3),
            17 => run!(17),
            129 => run!(129),
            255 => run!(255),
            256 => run!(256),
            512 => run!(512),
            768 => run!(768),
            1024 => run!(1024),
            2048 => run!(2048),
            4096 => run!(4096),
            8192 => run!(8192),
            16384 => run!(16384),
            1028 => run!(1028),
            2052 => run!(2052),
            32768 => run!(32768),
            32772 => run!(32772),
            _ => run!(0),
        };
    });
    out.map(|s| State {
        b: s.b,
        u: s.u,
        dirty: [0; 9],
        dirty_all: 0,
        solved_units: [0; 9],
        pairs_dirty: 0,
    })
}


// ---- Fase 16: nogood learning + restarts on the fase 15 core ----
// Soundness: a nogood is a set of branch literals {a1..ak, f} where
// the subtree under ancestor decisions a1..ak with cell=f was explored
// to exhaustion (propagation is sound, nogood pruning is sound by
// induction), so no solution extends that set. Two recording modes:
// (1) Lecoutre et al. IJCAI 2007 reduced nld-nogoods: at a restart
// cutoff, one nogood per negative decision on the last branch
// (a value that failed before the chosen one at some level), i.e.
// ancestors above that level + the failed literal; count bounded by
// branch length. (2) every failed child with length <= cap.
// Exploitation: before trying literal L, if a recorded nogood
// containing L has all other literals in the current decision path,
// L is skipped (unit/conflict check against the path; propagated
// assignments are not consulted, which is weaker but sound).
// Restarts: conflict budget (Luby/geometric/fixed), dom/wdeg weights
// persist across runs, phase saving + per-cell score noise and
// randomized value order only from the second run on, so puzzles
// that never hit the budget follow the fase 15 champion exactly.
// A final unlimited run guarantees completeness.
#[derive(Clone, Copy)]
struct Nogood16 {
    len: u8,
    lits: [u16; 24],
}
#[derive(Clone, Copy)]
struct Frame16 {
    cell: u8,
    chosen: u8,
    failed_mask: u16,
}
struct Cfg16 {
    budget: i64,     // base conflict budget; <=0 = no restarts
    policy: u8,      // 0 luby, 1 geometric x1.5, 2 fixed
    nogood: u8,      // 0 off, 1 lecourt last-branch, 2 all failed, 3 both
    maxlen: usize,
    maxbase: usize,
    noise: f32,      // score noise amplitude from run 2 on
    phase: bool,
    vrand: bool,     // randomized value order from run 2 on
    maxrestarts: u32,
    prunebump: bool, // wdeg bump on nogood-pruned value
    minimize: bool, // deletion-minimize nogoods by propagation test
}
struct Ctx16 {
    w: [f32; 81],
    bump: f32,
    touched: [u8; 81],
    ntouched: usize,
    path: [Frame16; 96],
    depth: usize,
    path_set: [bool; 729],
    nogoods: Vec<Nogood16>,
    index: Vec<Vec<u16>>,
    used_lits: Vec<u16>,
    phase: [i8; 81],
    noise: [f32; 81],
    vrand: [bool; 81],
    rng: u64,
    conflicts: i64,
    budget: i64,
    aborted: bool,
    run: u32,
    cfg: Cfg16,
    // cumulative stats (not reset per puzzle)
    st_restarts: u64,
    st_nogoods: u64,
    st_prunes: u64,
    st_checks: u64,
    st_puzzles_restarted: u64,
    st_aborted_conflicts: u64,
    root: Option<State15>,
    st_min_len: u64,
    st_min_count: u64,
}
thread_local! {
    static CTX16_REUSE: std::cell::RefCell<Ctx16> =
        std::cell::RefCell::new(Ctx16::new());
}
impl Ctx16 {
    fn new() -> Self {
        Ctx16 {
            w: [0.0; 81], bump: 1.0, touched: [0; 81], ntouched: 0,
            path: [Frame16 { cell: 0, chosen: 0, failed_mask: 0 }; 96],
            depth: 0, path_set: [false; 729],
            nogoods: Vec::new(),
            index: (0..729).map(|_| Vec::new()).collect(),
            used_lits: Vec::new(),
            phase: [-1; 81], noise: [0.0; 81], vrand: [false; 81],
            rng: 0x9e3779b97f4a7c15, conflicts: 0, budget: -1,
            aborted: false, run: 0,
            cfg: Cfg16 { budget: 32, policy: 0, nogood: 1, maxlen: 16,
                         maxbase: 512, noise: 5.0, phase: true,
                         vrand: false, maxrestarts: 64, prunebump: false, minimize: false },
            st_restarts: 0, st_nogoods: 0, st_prunes: 0, st_checks: 0,
            st_puzzles_restarted: 0, st_aborted_conflicts: 0,
            root: None, st_min_len: 0, st_min_count: 0,
        }
    }
    fn reset_puzzle(&mut self, cfg: Cfg16, seed: u64) {
        for i in 0..self.ntouched {
            self.w[self.touched[i] as usize] = 0.0;
        }
        self.ntouched = 0;
        self.bump = 1.0;
        self.depth = 0;
        self.nogoods.clear();
        for &l in &self.used_lits {
            self.index[l as usize].clear();
        }
        self.used_lits.clear();
        self.phase = [-1; 81];
        self.noise = [0.0; 81];
        self.vrand = [false; 81];
        self.rng = seed | 1;
        self.conflicts = 0;
        self.aborted = false;
        self.run = 0;
        self.cfg = cfg;
    }
    #[inline]
    fn rand64(&mut self) -> u64 {
        let mut x = self.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        x.wrapping_mul(0x2545f4914f6cdd1d)
    }
    #[inline]
    fn on_fail(&mut self, cell: usize) {
        if self.w[cell] == 0.0 && self.ntouched < 81 {
            self.touched[self.ntouched] = cell as u8;
            self.ntouched += 1;
        }
        self.w[cell] += self.bump;
        self.bump *= 1.015;
        self.conflicts += 1;
    }
    fn contradicts(&self, lits: &[u16]) -> bool {
        let mut st = match self.root { Some(r) => r, None => return false };
        for &l in lits {
            if !assign_branch15_wide(&mut st, (l / 9) as usize, (l % 9) as usize) {
                return true;
            }
        }
        !propagate15(&mut st)
    }
    fn record_nogood(&mut self, lits_in: &[u16]) {
        // Optional deletion minimization: a subset that still
        // contradicts by propagation alone is a sound, shorter nogood.
        let mut min_buf = [0u16; 25];
        let mut min_len: usize;
        let lits_in: &[u16] = if self.cfg.minimize && lits_in.len() > 2 {
            min_buf[..lits_in.len()].copy_from_slice(lits_in);
            min_len = lits_in.len();
            let mut i = 0;
            while i < min_len && min_len > 2 {
                let saved = min_buf[i];
                min_buf.copy_within(i + 1..min_len, i);
                if self.contradicts(&min_buf[..min_len - 1]) {
                    min_len -= 1;
                } else {
                    min_buf.copy_within(i..min_len - 1, i + 1);
                    min_buf[i] = saved;
                    i += 1;
                }
            }
            self.st_min_len += min_len as u64;
            self.st_min_count += 1;
            &min_buf[..min_len]
        } else {
            lits_in
        };
        if lits_in.len() < 2 || lits_in.len() > self.cfg.maxlen.min(24)
            || self.nogoods.len() >= self.cfg.maxbase {
            return;
        }
        let mut lits = [0u16; 24];
        lits[..lits_in.len()].copy_from_slice(lits_in);
        lits[..lits_in.len()].sort_unstable();
        // exact dedup via index of first literal
        let first = lits[0] as usize;
        for &id in &self.index[first] {
            let ng = &self.nogoods[id as usize];
            if ng.len as usize == lits_in.len()
                && ng.lits[..lits_in.len()] == lits[..lits_in.len()] {
                return;
            }
        }
        let id = self.nogoods.len() as u16;
        for &l in &lits[..lits_in.len()] {
            if self.index[l as usize].is_empty() {
                self.used_lits.push(l);
            }
            self.index[l as usize].push(id);
        }
        self.nogoods.push(Nogood16 { len: lits_in.len() as u8, lits });
        self.st_nogoods += 1;
    }
    // Lecoutre reduced nld-nogoods from the current (last) branch.
    fn record_last_branch(&mut self) {
        let depth = self.depth;
        let mut anc: [u16; 96] = [0; 96];
        for i in 0..depth {
            anc[i] = self.path[i].cell as u16 * 9 + self.path[i].chosen as u16;
        }
        for i in 0..depth {
            let fm = self.path[i].failed_mask;
            if fm == 0 || i + 1 > self.cfg.maxlen {
                continue;
            }
            let mut m = fm;
            while m != 0 {
                let f = m.trailing_zeros() as u16;
                m &= m - 1;
                let mut lits: [u16; 25] = [0; 25];
                lits[..i].copy_from_slice(&anc[..i]);
                lits[i] = self.path[i].cell as u16 * 9 + f;
                self.record_nogood(&lits[..i + 1]);
            }
        }
    }
    #[inline]
    fn nogood_blocks(&mut self, lit: u16) -> bool {
        if self.nogoods.is_empty() {
            return false;
        }
        self.st_checks += 1;
        for &id in &self.index[lit as usize] {
            let ng = &self.nogoods[id as usize];
            let mut all = true;
            for &l in &ng.lits[..ng.len as usize] {
                if l != lit && !self.path_set[l as usize] {
                    all = false;
                    break;
                }
            }
            if all {
                self.st_prunes += 1;
                return true;
            }
        }
        false
    }
}
fn luby16(i: u32) -> i64 {
    // Luby sequence 1,1,2,1,1,2,4,... for i>=1
    let mut k = 1u32;
    while (1u32 << k) - 1 < i {
        k += 1;
    }
    if i == (1u32 << k) - 1 {
        return 1i64 << (k - 1);
    }
    luby16(i - (1u32 << (k - 1)) + 1)
}
// returns 1 solved, 0 failed, -1 restart abort
fn solve16(
    mut st: State15,
    guesses: &mut u64,
    out: &mut Option<State15>,
    ctx: &mut Ctx16,
) -> i8 {
    if ctx.budget >= 0 && ctx.conflicts >= ctx.budget {
        if ctx.cfg.nogood & 1 != 0 {
            ctx.record_last_branch();
        }
        ctx.aborted = true;
        return -1;
    }
    if !propagate15(&mut st) {
        return 0;
    }
    if st.u == 0 {
        *out = Some(st);
        return 1;
    }
    let (mut once, mut twice, mut thrice, mut four) = (0u128, 0u128, 0u128, 0u128);
    for d in 0..9 {
        let m = st.b[d];
        four |= thrice & m;
        thrice |= twice & m;
        twice |= once & m;
        once |= m;
    }
    let e2 = st.u & twice & !thrice;
    let e3 = st.u & thrice & !four;
    let cand = if e2 != 0 { e2 } else if e3 != 0 { e3 } else { st.u };
    let mut cell = usize::MAX;
    let mut best_score = f32::NEG_INFINITY;
    let mut m = cand;
    while m != 0 {
        let c = m.trailing_zeros() as usize;
        m &= m - 1;
        let peer = unsafe { *PEER.get_unchecked(c) };
        let degree = (peer & st.u).count_ones();
        let bivp = (peer & e2).count_ones();
        let score = (degree * 5 + bivp) as f32 + 5.0 * ctx.w[c] + ctx.noise[c];
        if cell == usize::MAX || score > best_score { // NaN-proof: un score NaN (coef 0 x peso inf) no debe dejar cell=MAX
            best_score = score;
            cell = c;
        }
    }
    let bit = unsafe { *BIT.get_unchecked(cell) };
    let mut digs = [0usize; 9];
    let mut nd = 0usize;
    for d in 0..9 {
        if st.b[d] & bit != 0 {
            digs[nd] = d;
            nd += 1;
        }
    }
    if ctx.run > 0 {
        if ctx.cfg.phase && ctx.phase[cell] >= 0 {
            let pd = ctx.phase[cell] as usize;
            if let Some(pos) = digs[..nd].iter().position(|&d| d == pd) {
                digs[..nd].rotate_left(pos);
            }
        } else if ctx.cfg.vrand && ctx.vrand[cell] {
            digs[..nd].reverse();
        }
    }
    let mut failed_mask: u16 = 0;
    let mut st_opt = Some(st);
    for (i, &d) in digs[..nd].iter().enumerate() {
        let lit = (cell * 9 + d) as u16;
        if ctx.cfg.nogood != 0 && ctx.nogood_blocks(lit) {
            if ctx.cfg.prunebump {
                ctx.on_fail(cell);
            }
            continue;
        }
        *guesses += 1;
        if ctx.cfg.phase { ctx.phase[cell] = d as i8; }
        let last = i + 1 == nd;
        let mut child = if last { st_opt.take().unwrap() } else { *st_opt.as_ref().unwrap() };
        let ok = if nd == 2 {
            let other = if digs[0] == d { digs[1] } else { digs[0] };
            assign_branch15(&mut child, cell, d, other)
        } else {
            assign_branch15_wide(&mut child, cell, d)
        };
        if !ok {
            // immediate contradiction: failed literal under ancestors
            if ctx.cfg.nogood & 2 != 0 && ctx.depth + 1 <= ctx.cfg.maxlen {
                let mut lits: [u16; 25] = [0; 25];
                for j in 0..ctx.depth {
                    lits[j] = ctx.path[j].cell as u16 * 9 + ctx.path[j].chosen as u16;
                }
                lits[ctx.depth] = lit;
                let n = ctx.depth + 1;
                ctx.record_nogood(&lits[..n]);
            }
            failed_mask |= 1u16 << d;
            ctx.on_fail(cell);
            if last {
                return 0;
            }
            continue;
        }
        if ctx.cfg.nogood != 0 {
            ctx.path[ctx.depth] = Frame16 {
                cell: cell as u8, chosen: d as u8, failed_mask,
            };
            ctx.path_set[lit as usize] = true;
        }
        ctx.depth += 1;
        let r = solve16(child, guesses, out, ctx);
        ctx.depth -= 1;
        if ctx.cfg.nogood != 0 {
            ctx.path_set[lit as usize] = false;
        }
        if r == 1 {
            return 1;
        }
        if r < 0 {
            return -1;
        }
        if ctx.cfg.nogood & 2 != 0 && ctx.depth + 1 <= ctx.cfg.maxlen {
            let mut lits: [u16; 25] = [0; 25];
            for j in 0..ctx.depth {
                lits[j] = ctx.path[j].cell as u16 * 9 + ctx.path[j].chosen as u16;
            }
            lits[ctx.depth] = lit;
            let n = ctx.depth + 1;
            ctx.record_nogood(&lits[..n]);
        }
        failed_mask |= 1u16 << d;
        ctx.on_fail(cell);
        if last {
            return 0;
        }
    }
    0
}
fn solve_puzzle16(p: &[u8; 81], guesses: &mut u64, cfg: Cfg16) -> Option<State> {
    let mut given = [0u128; 9];
    let mut peer_union = [0u128; 9];
    let mut solved_box = [0u16; 9];
    let mut solved = 0u128;
    for c in 0..81 {
        let v = p[c];
        if v >= b'1' && v <= b'9' {
            let d = (v - b'1') as usize;
            let bit = unsafe { *BIT.get_unchecked(c) };
            if solved & bit != 0 || peer_union[d] & bit != 0 {
                return None;
            }
            given[d] |= bit;
            peer_union[d] |= PEER[c];
            solved |= bit;
            solved_box[d] |= unsafe { *BOX_BIT9.get_unchecked(c) as u16 };
        }
    }
    let mut b = [0u128; 9];
    for d in 0..9 {
        b[d] = (ALL & !peer_union[d] & !solved) | given[d];
    }
    let root = State15 {
        b,
        u: ALL & !solved,
        dirty: [0x1ff; 9],
        dirty_all: 0x1ff,
        solved_box,
        band_dirty: 0x1ff,
    };
    // deterministic per-puzzle seed (FNV-1a over the line)
    let mut seed: u64 = 0xcbf29ce484222325;
    for &v in p.iter() {
        seed ^= v as u64;
        seed = seed.wrapping_mul(0x100000001b3);
    }
    let mut out = None;
    CTX16_REUSE.with(|c| {
        let mut ctx = c.borrow_mut();
        ctx.reset_puzzle(cfg, seed);
        ctx.root = Some(root);
        let mut aborted_total: i64 = 0;
        loop {
            ctx.conflicts = 0;
            ctx.aborted = false;
            ctx.depth = 0;
            ctx.budget = if ctx.cfg.budget <= 0 || ctx.run > ctx.cfg.maxrestarts {
                -1
            } else {
                match ctx.cfg.policy {
                    1 => (ctx.cfg.budget as f64 * 1.5f64.powi(ctx.run as i32)) as i64,
                    2 => ctx.cfg.budget,
                    _ => ctx.cfg.budget * luby16(ctx.run + 1),
                }
            };
            let r = solve16(root, guesses, &mut out, &mut ctx);
            if r >= 0 {
                break;
            }
            // restart
            ctx.st_restarts += 1;
            if ctx.run == 0 {
                ctx.st_puzzles_restarted += 1;
            }
            aborted_total += ctx.conflicts;
            ctx.st_aborted_conflicts += ctx.conflicts as u64;
            ctx.run += 1;
            if aborted_total > 8192 {
                ctx.cfg.budget = -1; // final unlimited run
            }
            // randomize for the next run: score noise + value order
            let amp = ctx.cfg.noise;
            for cell in 0..81 {
                let r = ctx.rand64();
                ctx.noise[cell] = if amp > 0.0 {
                    ((r >> 40) as f32 / (1u64 << 24) as f32 - 0.5) * 2.0 * amp
                } else {
                    0.0
                };
                ctx.vrand[cell] = r & 1 == 1;
            }
        }
    });
    out.map(|s| State {
        b: s.b,
        u: s.u,
        dirty: [0; 9],
        dirty_all: 0,
        solved_units: [0; 9],
        pairs_dirty: 0,
    })
}
pub fn print_stats16() {
    CTX16_REUSE.with(|c| {
        let ctx = c.borrow();
        eprintln!(
            "v16stats restarts={} puzzles_restarted={} nogoods={} prunes={} checks={} aborted_conflicts={} min_avg_len={:.2}",
            ctx.st_restarts, ctx.st_puzzles_restarted, ctx.st_nogoods,
            ctx.st_prunes, ctx.st_checks, ctx.st_aborted_conflicts,
            if ctx.st_min_count>0 { ctx.st_min_len as f64/ctx.st_min_count as f64 } else { 0.0 }
        );
    });
}

// ---- Fase 14 mode 10: candidate-mask state. Maintains per-cell
// candidate masks, a pending naked-singles mask and an exactly-2 mask
// incrementally on every elimination, so propagate needs no
// once/twice board scan. Same inference/guesses as mode 0. ----
#[derive(Clone, Copy)]
struct State14Q {
    b: [u128; 9],
    u: u128,
    dirty: [u32; 9],
    dirty_all: u32,
    solved_packed: [u32; 9],
    band_dirty: u16,
    mask: [u16; 81],
    singles: u128,
    e2: u128,
}

#[inline(always)]
fn elim_cells_q(st: &mut State14Q, d: usize, mut elim: u128) -> bool {
    let nd = !(1u16 << d);
    while elim != 0 {
        let x = elim.trailing_zeros() as usize;
        elim &= elim - 1;
        let m = st.mask[x] & nd;
        st.mask[x] = m;
        if m == 0 {
            return false;
        }
        let bit = unsafe { *BIT.get_unchecked(x) };
        if m & (m - 1) == 0 {
            st.singles |= bit;
            st.e2 &= !bit;
        } else {
            let m2 = m & (m - 1);
            if m2 & (m2 - 1) == 0 {
                st.e2 |= bit;
            } else {
                st.e2 &= !bit;
            }
        }
    }
    true
}

#[inline(always)]
fn assign_naked_q(st: &mut State14Q, c: usize, d: usize) -> bool {
    let bit = unsafe { *BIT.get_unchecked(c) };
    if st.u & bit == 0 {
        return st.b[d] & bit != 0;
    }
    st.u &= !bit;
    st.singles &= !bit;
    st.e2 &= !bit;
    st.band_dirty |= 1u16 << d;
    let peer = unsafe { *PEER.get_unchecked(c) };
    let elim = st.b[d] & peer & st.u;
    st.b[d] &= !peer;
    st.solved_packed[d] = (st.solved_packed[d] + (1 << 16))
        | unsafe { *BOX_BIT9.get_unchecked(c) };
    st.dirty[d] |= unsafe { *AFFECTED_BOX9.get_unchecked(c) as u16 } as u32;
    st.mask[c] = 1u16 << d;
    elim_cells_q(st, d, elim)
}

#[inline(always)]
fn assign_hidden_q(st: &mut State14Q, c: usize, d: usize) -> bool {
    let bit = unsafe { *BIT.get_unchecked(c) };
    if st.u & bit == 0 {
        return st.b[d] & bit != 0;
    }
    let present = st.mask[c];
    if present >> d & 1 == 0 {
        return false;
    }
    st.u &= !bit;
    st.singles &= !bit;
    st.e2 &= !bit;
    let nbit = !bit;
    for dd in 0..9 {
        st.b[dd] &= nbit;
    }
    st.band_dirty |= present;
    st.b[d] |= bit;
    let peer = unsafe { *PEER.get_unchecked(c) };
    let elim = st.b[d] & peer & st.u;
    st.b[d] &= !peer;
    let bb = unsafe { *BOX_BIT9.get_unchecked(c) };
    st.solved_packed[d] = (st.solved_packed[d] + (1 << 16)) | bb;
    st.dirty_all |= bb;
    st.dirty[d] |= unsafe { *AFFECTED_BOX9.get_unchecked(c) };
    st.mask[c] = 1u16 << d;
    elim_cells_q(st, d, elim)
}

#[inline(always)]
fn assign_branch_q(st: &mut State14Q, c: usize, d: usize, other: usize) -> bool {
    let bit = unsafe { *BIT.get_unchecked(c) };
    if st.u & bit == 0 || st.b[d] & bit == 0 {
        return false;
    }
    st.u &= !bit;
    st.singles &= !bit;
    st.e2 &= !bit;
    let nbit = !bit;
    st.b[d] &= nbit;
    st.b[other] &= nbit;
    st.band_dirty |= (1u16 << d) | (1u16 << other);
    st.b[d] |= bit;
    let peer = unsafe { *PEER.get_unchecked(c) };
    let elim = st.b[d] & peer & st.u;
    st.b[d] &= !peer;
    let bb = unsafe { *BOX_BIT9.get_unchecked(c) };
    st.solved_packed[d] = (st.solved_packed[d] + (1 << 16)) | bb;
    st.dirty[d] |= bb | unsafe { *AFFECTED_BOX9.get_unchecked(c) };
    st.dirty[other] |= bb;
    st.mask[c] = 1u16 << d;
    elim_cells_q(st, d, elim)
}

#[inline(always)]
fn assign_wide_q(st: &mut State14Q, c: usize, d: usize) -> bool {
    let bit = unsafe { *BIT.get_unchecked(c) };
    if st.u & bit == 0 {
        return st.b[d] & bit != 0;
    }
    let present = st.mask[c];
    if present >> d & 1 == 0 {
        return false;
    }
    st.u &= !bit;
    st.singles &= !bit;
    st.e2 &= !bit;
    let nbit = !bit;
    for dd in 0..9 {
        st.b[dd] &= nbit;
    }
    st.band_dirty |= present;
    st.b[d] |= bit;
    let peer = unsafe { *PEER.get_unchecked(c) };
    let elim = st.b[d] & peer & st.u;
    st.b[d] &= !peer;
    let bb = unsafe { *BOX_BIT9.get_unchecked(c) };
    st.solved_packed[d] = (st.solved_packed[d] + (1 << 16)) | bb;
    let mut pm = present;
    while pm != 0 {
        let dd = pm.trailing_zeros() as usize;
        pm &= pm - 1;
        st.dirty[dd] |= bb;
    }
    st.dirty[d] |= unsafe { *AFFECTED_BOX9.get_unchecked(c) };
    st.mask[c] = 1u16 << d;
    elim_cells_q(st, d, elim)
}

#[inline]
fn band_digit_q(st: &mut State14Q, d: usize) -> Option<bool> {
    let mut bd = st.b[d];
    let mats = band_mats10(bd);
    let mut changed = false;
    for h in 0..3 {
        let mat = mats[h];
        let sup = unsafe { *MATCH_SUP.get_unchecked(mat as usize) };
        if sup == 0 {
            return None;
        }
        let mut unsup = mat & !sup;
        while unsup != 0 {
            let t = unsup.trailing_zeros() as usize;
            unsup &= unsup - 1;
            let elim = bd & st.u & unsafe { *TRIAD_H.get_unchecked(h * 9 + t) };
            if elim != 0 {
                bd &= !elim;
                changed = true;
                st.b[d] = bd;
                st.dirty[d] |= 1u32 << (h * 3 + t % 3);
                if !elim_cells_q(st, d, elim) {
                    return None;
                }
            }
        }
    }
    for s_ in 0..3 {
        let mat = mats[3 + s_];
        let sup = unsafe { *MATCH_SUP.get_unchecked(mat as usize) };
        if sup == 0 {
            return None;
        }
        let mut unsup = mat & !sup;
        while unsup != 0 {
            let t = unsup.trailing_zeros() as usize;
            unsup &= unsup - 1;
            let elim = bd & st.u & unsafe { *TRIAD_V.get_unchecked(s_ * 9 + t) };
            if elim != 0 {
                bd &= !elim;
                changed = true;
                st.b[d] = bd;
                st.dirty[d] |= 1u32 << ((t / 3) * 3 + s_);
                if !elim_cells_q(st, d, elim) {
                    return None;
                }
            }
        }
    }
    st.b[d] = bd;
    if changed {
        st.band_dirty |= 1u16 << d;
    }
    Some(changed)
}

#[inline]
fn propagate_q(st: &mut State14Q) -> bool {
    loop {
        while st.singles != 0 {
            let c = st.singles.trailing_zeros() as usize;
            let bit = unsafe { *BIT.get_unchecked(c) };
            st.singles &= !bit;
            if st.u & bit == 0 {
                continue;
            }
            let m = st.mask[c];
            if m == 0 || m & (m - 1) != 0 {
                return false;
            }
            let d = m.trailing_zeros() as usize;
            if !assign_naked_q(st, c, d) {
                return false;
            }
        }
        if st.u == 0 {
            return true;
        }
        {
            let mut found = [0u16; 81];
            let mut nf = 0usize;
            let all = st.dirty_all;
            st.dirty_all = 0;
            for d in 0..9 {
                let mut mask = (all | st.dirty[d]) & !st.solved_packed[d];
                st.dirty[d] = 0;
                let bd = st.b[d];
                let bdu = bd & st.u;
                while mask != 0 {
                    let i = mask.trailing_zeros() as usize;
                    mask &= mask - 1;
                    let bx = unsafe { *BOX.get_unchecked(i) };
                    let m = bdu & bx;
                    if m == 0 {
                        if bd & bx == 0 {
                            return false;
                        }
                    } else if m & (m - 1) == 0 {
                        found[nf] = (m.trailing_zeros() as u16) | ((d as u16) << 8);
                        nf += 1;
                    }
                }
            }
            if nf > 0 {
                for j in 0..nf {
                    let cd = found[j];
                    if !assign_hidden_q(st, (cd & 0xff) as usize, (cd >> 8) as usize) {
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
                if st.solved_packed[d] >> 16 == 9 {
                    continue;
                }
                match band_digit_q(st, d) {
                    None => return false,
                    Some(ch) => changed |= ch,
                }
            }
            if changed {
                continue;
            }
        }
        return true;
    }
}

fn solve_q(
    mut st: State14Q,
    guesses: &mut u64,
    out: &mut Option<State14Q>,
    ctx: &mut Ctx14,
) -> bool {
    if !propagate_q(&mut st) {
        return false;
    }
    if st.u == 0 {
        *out = Some(st);
        return true;
    }
    let cand = if st.e2 != 0 {
        st.e2
    } else {
        let mut e3 = 0u128;
        let mut m = st.u;
        while m != 0 {
            let c = m.trailing_zeros() as usize;
            m &= m - 1;
            if st.mask[c].count_ones() == 3 {
                e3 |= unsafe { *BIT.get_unchecked(c) };
            }
        }
        if e3 != 0 { e3 } else { st.u }
    };
    let mut cell = usize::MAX;
    let mut best_score = f32::NEG_INFINITY;
    let mut m = cand;
    while m != 0 {
        let c = m.trailing_zeros() as usize;
        m &= m - 1;
        let degree = (unsafe { *PEER.get_unchecked(c) } & st.u).count_ones() as f32;
        let mut score = degree + ctx.coef * ctx.w[c];
        if ctx.lc == c as i32 {
            score += ctx.lc_bonus;
        }
        if cell == usize::MAX || score > best_score { // NaN-proof: un score NaN (coef 0 x peso inf) no debe dejar cell=MAX
            best_score = score;
            cell = c;
        }
    }
    let mut digs = [0usize; 9];
    let mut nd = 0usize;
    let mut mm = st.mask[cell];
    while mm != 0 {
        let d = mm.trailing_zeros() as usize;
        mm &= mm - 1;
        digs[nd] = d;
        nd += 1;
    }
    for &d in &digs[..nd] {
        *guesses += 1;
        let mut child = st;
        let ok = if nd == 2 {
            let other = if digs[0] == d { digs[1] } else { digs[0] };
            assign_branch_q(&mut child, cell, d, other)
        } else {
            assign_wide_q(&mut child, cell, d)
        };
        if ok && solve_q(child, guesses, out, ctx) {
            return true;
        }
        ctx.on_fail(cell);
    }
    false
}

fn solve_puzzle14q(
    p: &[u8; 81],
    guesses: &mut u64,
    coef: f32,
    bump_mul: f32,
    lc_bonus: f32,
) -> Option<State> {
    let mut given = [0u128; 9];
    let mut peer_union = [0u128; 9];
    let mut solved_packed = [0u32; 9];
    let mut solved = 0u128;
    let mut mask = [0u16; 81];
    for c in 0..81 {
        let v = p[c];
        if v >= b'1' && v <= b'9' {
            let d = (v - b'1') as usize;
            let bit = unsafe { *BIT.get_unchecked(c) };
            if solved & bit != 0 || peer_union[d] & bit != 0 {
                return None;
            }
            given[d] |= bit;
            peer_union[d] |= PEER[c];
            solved |= bit;
            solved_packed[d] = (solved_packed[d] + (1 << 16)) | BOX_BIT9[c];
            mask[c] = 1u16 << d;
        }
    }
    let mut b = [0u128; 9];
    for d in 0..9 {
        b[d] = (ALL & !peer_union[d] & !solved) | given[d];
    }
    let u = ALL & !solved;
    for d in 0..9 {
        let mut bits = b[d] & u;
        while bits != 0 {
            let c = bits.trailing_zeros() as usize;
            bits &= bits - 1;
            mask[c] |= 1u16 << d;
        }
    }
    let mut singles = 0u128;
    let mut e2 = 0u128;
    let mut m = u;
    while m != 0 {
        let c = m.trailing_zeros() as usize;
        m &= m - 1;
        match mask[c].count_ones() {
            0 => return None,
            1 => singles |= unsafe { *BIT.get_unchecked(c) },
            2 => e2 |= unsafe { *BIT.get_unchecked(c) },
            _ => {}
        }
    }
    let st = State14Q {
        b,
        u,
        dirty: [0x1ff; 9],
        dirty_all: 0x1ff,
        solved_packed,
        band_dirty: 0x1ff,
        mask,
        singles,
        e2,
    };
    let mut out = None;
    let mut ctx = Ctx14::new(coef, bump_mul, lc_bonus);
    solve_q(st, guesses, &mut out, &mut ctx);
    out.map(|s| State {
        b: s.b,
        u: s.u,
        dirty: [0; 9],
        dirty_all: 0,
        solved_units: [0; 9],
        pairs_dirty: 0,
    })
}

// ---- Fase 10 champion, preserved verbatim for --v10 A/B ----
#[inline(always)]
fn mark10_f10(st: &mut State, d: usize, mut cells: u128) {
    let mut m = 0u32;
    while cells != 0 {
        let c = cells.trailing_zeros() as usize;
        cells &= cells - 1;
        m |= unsafe { *BOX_BIT.get_unchecked(c) };
    }
    st.dirty[d] |= m;
}

#[inline(always)]
fn assign10_f10(st: &mut State, c: usize, d: usize) -> bool {
    let bit = 1u128 << c;
    if st.u & bit == 0 {
        return st.b[d] & bit != 0;
    }
    if st.b[d] & bit == 0 {
        return false;
    }
    st.u &= !bit;
    let nbit = !bit;
    for dd in 0..9 {
        st.b[dd] &= nbit;
    }
    st.b[d] |= bit;
    st.b[d] &= !unsafe { *PEER.get_unchecked(c) };
    st.solved_units[d] |= unsafe { *UNITS_OF.get_unchecked(c) };
    st.dirty_all |= unsafe { *BOX_BIT.get_unchecked(c) };
    st.dirty[d] |= unsafe { *AFFECTED_BOX.get_unchecked(c) };
    true
}

/// Naked-single assignment: the cell's only candidate is d, so no other
/// board holds the bit and no other digit's hidden scan is affected.
#[inline(always)]
fn assign_naked10_f10(st: &mut State, c: usize, d: usize) -> bool {
    let bit = 1u128 << c;
    if st.u & bit == 0 || st.b[d] & bit == 0 {
        return false;
    }
    st.u &= !bit;
    st.b[d] &= !unsafe { *PEER.get_unchecked(c) };
    st.solved_units[d] |= unsafe { *UNITS_OF.get_unchecked(c) };
    st.dirty[d] |= unsafe { *AFFECTED_BOX.get_unchecked(c) };
    true
}

#[inline]
fn band_digit10_f10(st: &mut State, d: usize) -> Option<bool> {
    let mut bd = st.b[d];
    let mats = band_mats10(bd);
    let mut changed = false;
    for h in 0..3 {
        let mat = mats[h];
        let sup = unsafe { *MATCH_SUP.get_unchecked(mat as usize) };
        if sup == 0 {
            return None;
        }
        let mut unsup = mat & !sup;
        while unsup != 0 {
            let t = unsup.trailing_zeros() as usize;
            unsup &= unsup - 1;
            let elim = bd & st.u & unsafe { *TRIAD_H.get_unchecked(h * 9 + t) };
            if elim != 0 {
                bd &= !elim;
                changed = true;
                st.b[d] = bd;
                mark10_f10(st, d, elim);
            }
        }
    }
    for s in 0..3 {
        let mat = mats[3 + s];
        let sup = unsafe { *MATCH_SUP.get_unchecked(mat as usize) };
        if sup == 0 {
            return None;
        }
        let mut unsup = mat & !sup;
        while unsup != 0 {
            let t = unsup.trailing_zeros() as usize;
            unsup &= unsup - 1;
            let elim = bd & st.u & unsafe { *TRIAD_V.get_unchecked(s * 9 + t) };
            if elim != 0 {
                bd &= !elim;
                changed = true;
                st.b[d] = bd;
                mark10_f10(st, d, elim);
            }
        }
    }
    st.b[d] = bd;
    Some(changed)
}

#[inline]
fn propagate10_f10(st: &mut State) -> bool {
    loop {
        // Solved bits stay in exactly one board, so once/twice over b[d]
        // directly equals the unresolved version on unresolved cells.
        let (mut o1, mut t1, mut o2, mut t2) = (0u128, 0u128, 0u128, 0u128);
        for d in 0..5 {
            let m = st.b[d];
            t1 |= o1 & m;
            o1 |= m;
        }
        for d in 5..9 {
            let m = st.b[d];
            t2 |= o2 & m;
            o2 |= m;
        }
        let once = o1 | o2;
        let twice = t1 | t2 | (o1 & o2);
        if st.u & !once != 0 {
            return false;
        }
        let singles = st.u & once & !twice;
        if singles != 0 {
            for d in 0..9 {
                let mut s = singles & st.b[d];
                while s != 0 {
                    let c = s.trailing_zeros() as usize;
                    s &= s - 1;
                    if !assign_naked10_f10(st, c, d) {
                        return false;
                    }
                }
            }
            continue;
        }
        if st.u == 0 {
            return true;
        }
        // Hidden singles in boxes only, dirty (box,digit) pairs.
        {
            let mut found = [(0u8, 0u8); 81];
            let mut nf = 0usize;
            let all = st.dirty_all;
            st.dirty_all = 0;
            for d in 0..9 {
                let mut mask = (all | st.dirty[d]) & !st.solved_units[d] & 0x7fc0000;
                st.dirty[d] = 0;
                let bd = st.b[d];
                let bdu = bd & st.u;
                while mask != 0 {
                    let i = mask.trailing_zeros() as usize;
                    mask &= mask - 1;
                    let m = bdu & unsafe { *UNIT.get_unchecked(i) };
                    if m == 0 {
                        if bd & unsafe { *UNIT.get_unchecked(i) } == 0 {
                            return false;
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
                    if !assign10_f10(st, c as usize, d as usize) {
                        return false;
                    }
                }
                continue;
            }
        }
        // Band matching full scan.
        {
            let mut changed = false;
            for d in 0..9 {
                if st.solved_units[d] == ALL_UNITS {
                    continue;
                }
                match band_digit10_f10(st, d) {
                    None => return false,
                    Some(ch) => changed |= ch,
                }
            }
            if changed {
                continue;
            }
        }
        return true;
    }
}

fn solve10_f10(mut st: State, guesses: &mut u64, out: &mut Option<State>) -> bool {
    if !propagate10_f10(&mut st) {
        return false;
    }
    if st.u == 0 {
        *out = Some(st);
        return true;
    }
    let (mut once, mut twice, mut thrice, mut four) = (0u128, 0u128, 0u128, 0u128);
    for d in 0..9 {
        let m = st.b[d];
        four |= thrice & m;
        thrice |= twice & m;
        twice |= once & m;
        once |= m;
    }
    let e2 = st.u & twice & !thrice;
    let e3 = st.u & thrice & !four;
    let cand = if e2 != 0 { e2 } else if e3 != 0 { e3 } else { st.u };
    let mut cell = usize::MAX;
    let mut best_score = -1i64;
    let mut m = cand;
    while m != 0 {
        let c = m.trailing_zeros() as usize;
        m &= m - 1;
        let degree = (unsafe { *PEER.get_unchecked(c) } & st.u).count_ones() as i64;
        if degree > best_score {
            best_score = degree;
            cell = c;
        }
    }
    let bit = 1u128 << cell;
    for d in 0..9 {
        if st.b[d] & bit != 0 {
            *guesses += 1;
            let mut child = st;
            if assign10_f10(&mut child, cell, d) && solve10_f10(child, guesses, out) {
                return true;
            }
        }
    }
    false
}

fn solve_puzzle10_f10(p: &[u8; 81], guesses: &mut u64) -> Option<State> {
    // Direct root construction: b[d] = ALL minus peers of d's givens,
    // minus other givens, plus d's given bits.
    let mut given = [0u128; 9];
    let mut peer_union = [0u128; 9];
    let mut solved_units = [0u32; 9];
    let mut solved = 0u128;
    for c in 0..81 {
        let v = p[c];
        if v >= b'1' && v <= b'9' {
            let d = (v - b'1') as usize;
            let bit = 1u128 << c;
            if solved & bit != 0 || peer_union[d] & bit != 0 {
                return None; // duplicate given / same digit in a unit
            }
            given[d] |= bit;
            peer_union[d] |= PEER[c];
            solved |= bit;
            solved_units[d] |= UNITS_OF[c];
        }
    }
    let mut b = [0u128; 9];
    for d in 0..9 {
        b[d] = (ALL & !peer_union[d] & !solved) | given[d];
    }
    let st = State {
        b,
        u: ALL & !solved,
        dirty: [0x7fc0000; 9],
        dirty_all: 0x7fc0000,
        solved_units,
        pairs_dirty: ALL_UNITS,
    };
    let mut out = None;
    solve10_f10(st, guesses, &mut out);
    out
}

    /// Fase 9 options from the CLI (see main). locked_depth/pairs_depth
    /// -2 = mode default.
    #[derive(Clone, Copy)]
    pub struct Opts {
        pub logic: bool,
        pub v9: bool,
        pub v10: bool,
        pub band_depth: i32,
        pub band_kind: u8,
        pub band_mode: u8,
        pub locked_depth: i32,
        pub hidden_kind: u8,
        pub pairs_depth: i32,
        pub branch: u8,
        pub dorder: u8,
        pub pair_kind: u8,
        pub triad_depth: i32,
        pub v10exact: bool,
        pub v12probe: i32,
        pub v12probeu: u32,
        pub v12scc: i32,
        pub v12wdeg: i32,
        pub v12twdeg: i32,
        pub v12val: bool,
        pub v12bump: i32,
        pub v12probeafter: i32,
        pub v12probemode: i32,
        pub v12sccafter: i32,
        pub v11: bool,
        pub v12logic: bool,
        pub v12: bool,
        pub v13probe: i32,
        pub v13rounds: i32,
        pub v13budget: i32,
        pub v13mindeg: i32,
        pub v13minu: i32,
        pub v13maxu: i32,
        pub v13after: i32,
        pub v13order: i32,
        pub v13minw: i32,
        pub v13vord: i32,
        pub v13nmode: i32,
        pub v13scc: i32,
        pub v13logic: bool,
        pub v13: bool,
        pub v13exp: bool,
        pub v14mode: u8,
        pub v14wcoef: f32,
        pub v14bump: f32,
        pub v14lc: f32,
        pub v14biv: f32,
        pub v14vord: u8,
        pub v14e3: f32,
        pub v14: bool,
        pub v15: bool,
        pub v16: bool,
        pub v16budget: i64,
        pub v16policy: u8,
        pub v16nogood: u8,
        pub v16maxlen: usize,
        pub v16maxbase: usize,
        pub v16noise: f32,
        pub v16phase: bool,
        pub v16vrand: bool,
        pub v16maxrestarts: u32,
        pub v16prunebump: bool,
        pub v16min: bool,
        pub v18: i32,
        pub v18pen: f32,
        pub v18e2: i32,
        pub v18sel: bool,
        pub v18coef: i32,
        pub v18bump: i32,
        pub v18deg: i32,
        pub v19: i32,
        pub v19pen: i32,
        pub v19pen2: i32,
        pub v19e2: i32,
        pub v19deg: i32,
        pub v19biv: i32,
        pub v19coef: i32,
        pub v19bump: i32,
        pub v19e3w: i32,
        pub v19vord: i32,
        pub v19umax: i32,
        pub v19dmin: i32,
        pub v18champ: bool,
    }

    pub fn solve_line(p: &[u8], guesses: &mut u64, opts: &Opts, out: Option<&mut String>) -> bool {
        let mut owned = [0u8; 81];
        let cells: &[u8; 81] = if p.len() == 81 {
            p.try_into().unwrap()
        } else {
            let mut idx = 0usize;
            for &ch in p {
                if idx >= 81 { break; }
                match ch {
                    b'1'..=b'9' | b'0' | b'.' => { owned[idx] = ch; idx += 1; }
                    _ => {}
                }
            }
            if idx != 81 { return false; }
            &owned
        };
        // Fase 14 early dispatch: default champion path without
        // building the legacy cfg structs per puzzle.
        let v12exp = opts.v12probe >= 0 || opts.v12probeafter >= 0 || opts.v12scc >= 0
            || opts.v12sccafter >= 0 || opts.v12wdeg != 0 || opts.v12twdeg != 0 || opts.v12val;
        // Fase 19 experiments (--v19 MODE bits); --v18champ forces
        // the fase 18 champion selection below.
        if opts.v19 >= 0 && !opts.v15 && !opts.v18champ {
            let sol = match solve_puzzle19(cells, guesses, opts.v19 as u16,
                opts.v19pen as f32, opts.v19pen2 as f32, opts.v19e2 as u32,
                opts.v19deg as f32 / 100.0, opts.v19biv as f32 / 100.0,
                opts.v19coef as f32 / 100.0, opts.v19bump as f32 / 1000.0,
                opts.v19e3w as f32 / 100.0, opts.v19vord, opts.v19umax as u32, opts.v19dmin as u32) {
                Some(sol) => sol,
                None => return false,
            };
            if let Some(out) = out {
                out.clear();
                for c in 0..81 {
                    let bit = 1u128 << c;
                    for d in 0..9 {
                        if sol.b[d] & bit != 0 { out.push((b'1' + d as u8) as char); break; }
                    }
                }
            }
            return true;
        }
        // Fase 18 experiments on fase 15 core (--v18 MODE bits).
        if opts.v18sel && !opts.v15 {
            let sol = match solve_puzzle18sel(cells, guesses, opts.v18pen, opts.v18e2 as u32, opts.v18coef as f32 / 100.0, opts.v18bump as f32 / 1000.0, opts.v18deg as f32) {
                Some(sol) => sol,
                None => return false,
            };
            if let Some(out) = out {
                out.clear();
                for c in 0..81 {
                    let bit = 1u128 << c;
                    for d in 0..9 {
                        if sol.b[d] & bit != 0 { out.push((b'1' + d as u8) as char); break; }
                    }
                }
            }
            return true;
        }
        if opts.v18 >= 0 && !opts.v15 {
            let sol = match solve_puzzle18(cells, guesses, opts.v18 as u16, opts.v18pen, opts.v18e2 as f32) {
                Some(sol) => sol,
                None => return false,
            };
            if let Some(out) = out {
                out.clear();
                for c in 0..81 {
                    let bit = 1u128 << c;
                    for d in 0..9 {
                        if sol.b[d] & bit != 0 { out.push((b'1' + d as u8) as char); break; }
                    }
                }
            }
            return true;
        }
        // Fase 16 experiment: nogoods + restarts on fase 15 core.
        if opts.v16 && !opts.v15 {
            let cfg16 = Cfg16 {
                budget: opts.v16budget, policy: opts.v16policy,
                nogood: opts.v16nogood, maxlen: opts.v16maxlen,
                maxbase: opts.v16maxbase, noise: opts.v16noise,
                phase: opts.v16phase, vrand: opts.v16vrand,
                maxrestarts: opts.v16maxrestarts,
                prunebump: opts.v16prunebump, minimize: opts.v16min,
            };
            let sol = match solve_puzzle16(cells, guesses, cfg16) {
                Some(sol) => sol,
                None => return false,
            };
            if let Some(out) = out {
                out.clear();
                for c in 0..81 {
                    let bit = 1u128 << c;
                    for d in 0..9 {
                        if sol.b[d] & bit != 0 { out.push((b'1' + d as u8) as char); break; }
                    }
                }
            }
            return true;
        }
        // Fase 18 champion (default): fase 15 core + selection with
        // degree weight 7 and trivalue cells admitted with penalty 40
        // when at most 2 bivalue cells exist. --v15 reproduces the
        // fase 15 champion; --v14 (or any fase 14 tuning flag)
        // reproduces fase 14.
        if opts.v10 && !opts.v10exact && !opts.v11 && !opts.v12
            && !opts.v12logic && !v12exp && !opts.v13 && !opts.v13exp && !opts.v13logic
            && !opts.logic && !opts.v14 && opts.v14mode == 0
            && opts.v14biv == 0.2 && opts.v14lc == 0.0 && opts.v14e3 == 0.0
            && opts.v14vord == 0
        {
            let sol = match if opts.v15 {
                solve_puzzle15(cells, guesses, opts.v14wcoef, opts.v14bump)
            } else {
                solve_puzzle18sel(cells, guesses, 40.0, 2,
                    opts.v14wcoef, opts.v14bump, 7.0)
            } {
                Some(sol) => sol,
                None => return false,
            };
            if let Some(out) = out {
                out.clear();
                for c in 0..81 {
                    let bit = 1u128 << c;
                    for d in 0..9 {
                        if sol.b[d] & bit != 0 { out.push((b'1' + d as u8) as char); break; }
                    }
                }
            }
            return true;
        }
        if opts.v10 && !opts.v10exact && !opts.v11 && !opts.v12
            && !opts.v12logic && !v12exp && !opts.v13 && !opts.v13exp && !opts.v13logic
            && !opts.logic
        {
            let sol = match solve_puzzle14(cells, guesses, opts.v14mode,
                opts.v14wcoef, opts.v14bump,
                opts.v14lc, opts.v14biv, opts.v14vord, opts.v14e3) {
                Some(sol) => sol,
                None => return false,
            };
            if let Some(out) = out {
                out.clear();
                for c in 0..81 {
                    let bit = 1u128 << c;
                    for d in 0..9 {
                        if sol.b[d] & bit != 0 { out.push((b'1' + d as u8) as char); break; }
                    }
                }
            }
            return true;
        }
        // Fase 8 default: locked pointing to depth 1, no pairs (measured
        // faster than the prototype default with naked pairs at root).
        // --v8logic: full locked + pairs at every node/root, fewest guesses
        // (10,5/124,5 in prototype measurements) at lower rate.
        // Fase 9 (--v9): band matching grafted on this core; tuning flags
        // override depth/kind/mode and locked/hidden/pairs interaction.
        let mut cfg = if opts.logic {
            Cfg { hidden: true, hidden_kind: 0, locked_depth: 999, locked_kind: 3,
                  pairs_depth: 0, pairs_kind: 3, pairs_iters: 999,
                  branch: 2, dorder: 0, dirty: true,
                  band_depth: -1, band_kind: 3, band_mode: 1, triad_depth: 999 }
        } else {
            Cfg { hidden: true, hidden_kind: 0, locked_depth: 1, locked_kind: 1,
                  pairs_depth: -1, pairs_kind: 1, pairs_iters: 999,
                  branch: 2, dorder: 0, dirty: true,
                  band_depth: -1, band_kind: 3, band_mode: 1, triad_depth: 999 }
        };
        if opts.v9 {
            cfg.band_depth = opts.band_depth;
            cfg.band_kind = opts.band_kind;
            cfg.band_mode = opts.band_mode;
            cfg.hidden_kind = opts.hidden_kind;
            cfg.branch = opts.branch;
            cfg.dorder = opts.dorder;
            cfg.triad_depth = opts.triad_depth;
            if opts.locked_depth != -2 {
                cfg.locked_depth = opts.locked_depth;
                cfg.locked_kind = 3;
            } else {
                // Band matching subsumes locked pointing/claiming.
                cfg.locked_depth = -1;
            }
            if opts.pairs_depth != -2 {
                cfg.pairs_depth = opts.pairs_depth;
                cfg.pairs_kind = opts.pair_kind;
            }
        }
        // Fase 12 champion: dom/wdeg cell weights (coef 1.0, bump x1.015
        // per conflict) on the fase 11 core. --v11 reproduces fase 11;
        // --v12logic probes every branch cell (fewest guesses).
        let mut cfg12 = Cfg12 {
            probe_depth: opts.v12probe,
            probe_min_u: opts.v12probeu,
            scc_depth: opts.v12scc,
            wdeg_coef: opts.v12wdeg as f32 / 1000.0,
            twdeg_coef: opts.v12twdeg as f32 / 1000.0,
            val_order: opts.v12val,
            bump_mul: opts.v12bump as f32 / 1000.0,
            probe_after: opts.v12probeafter as i64,
            probe_mode: opts.v12probemode as u8,
            scc_after: opts.v12sccafter as i64,
        };
        // Fase 13 champion (default): fase 12 semantics with dirty
        // reuse -- bivalue branch assign touches only the 2 boards
        // present, hidden assign marks band dirty only for digits
        // present in the cell, band eliminations mark their triad's
        // single box. Probing stays behind --v13probe/--v13logic
        // (it lowers guesses but never paid in speed); --v12
        // reproduces the fase 12 champion.
        let mut cfg13 = Cfg13 {
            probe_depth: opts.v13probe,
            probe_rounds: opts.v13rounds.max(1) as u32,
            probe_budget: opts.v13budget,
            probe_min_deg: opts.v13mindeg as i64,
            probe_min_u: opts.v13minu.max(0) as u32,
            probe_max_u: opts.v13maxu.max(0) as u32,
            probe_after: opts.v13after as i64,
            val_order: opts.v13order as u8,
            narrow: true,
            branch_narrow: true,
            probe_min_w: opts.v13minw as f32 / 1000.0,
            vord: opts.v13vord as u8,
            narrow_mode: opts.v13nmode as u8,
            band_box: true,
            scc_depth: opts.v13scc,
        };
        if opts.v13logic {
            cfg13.probe_depth = 99;
            cfg13.probe_rounds = 999;
            cfg13.val_order = 1;
        }
        let v12 = cfg12.probe_depth >= 0 || cfg12.probe_after >= 0 || cfg12.scc_depth >= 0 || cfg12.scc_after >= 0
            || cfg12.wdeg_coef != 0.0 || cfg12.twdeg_coef != 0.0 || cfg12.val_order;
        let v13 = !opts.v12 && !opts.v11 && !opts.v10exact && opts.v10
            && !opts.v12logic && !v12;
        let default12 = !opts.v11 && opts.v10 && !v12 && !opts.v12logic && !v13;
        if default12 {
            cfg12.wdeg_coef = 1.0;
            cfg12.bump_mul = 1.015;
        }
        if opts.v12logic {
            cfg12.probe_depth = 99;
        }
        let v12 = v12 || default12 || opts.v12logic;
        let v14 = v13 && !opts.v13 && !opts.v13exp && !opts.v13logic;
        let sol = match if opts.v10exact { solve_puzzle10_f10(cells, guesses) } else if v14 { solve_puzzle14(cells, guesses, opts.v14mode, opts.v14wcoef, opts.v14bump, opts.v14lc, opts.v14biv, opts.v14vord, opts.v14e3) } else if v13 { solve_puzzle13(cells, guesses, &cfg13) } else if v12 { solve_puzzle12(cells, guesses, &cfg12) } else if opts.v10 { solve_puzzle10(cells, guesses) } else { solve_puzzle(cells, &cfg, guesses) } {
            Some(sol) => sol,
            None => return false,
        };
        if let Some(out) = out {
            out.clear();
            for c in 0..81 {
                let bit = 1u128 << c;
                for d in 0..9 {
                    if sol.b[d] & bit != 0 { out.push((b'1' + d as u8) as char); break; }
                }
            }
        }
        true
    }
}

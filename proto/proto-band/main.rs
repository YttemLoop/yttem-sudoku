// proto-band: sudoku solver prototype built from published concepts:
// triad variables (digit x box-row / box-column intersections), band
// configurations (6 row<->box permutations per digit per band), and
// unit propagation. Original implementation; no solver code copied.
//
// State (copied per search node, no undo trail):
//   cand[81] u16       candidate digit bits 0..8, bit 9 = placed
//   cnt[9*9] u8        per box-digit: cells still containing the digit
//   unit_placed[9]     digits already placed in each box
//   mat_h[3*9] u16     per horizontal band+digit: 3x3 triad-presence
//                      matrix (bit dr*3+bc = digit possible in that triad)
//   mat_v[3*9] u16     same for vertical stacks (bit dc*3+br)
//   dirty / dirty_box  matrices / boxes changed since last scan
//
// Propagation is queue-driven:
//   - naked singles from candidate masks,
//   - hidden singles in boxes when a box-digit count drops to 1
//     (with band matching below, row/column hidden singles are
//     redundant: a digit forced to one cell of a row is also forced
//     to that cell within its box once matching eliminations apply),
//   - band/stack matching: the triad-presence matrix of a band+digit
//     must contain a perfect matching (one of the 6 permutations);
//     triads belonging to no matching lose the digit. This subsumes
//     pointing/claiming locked candidates.
//   - hidden pairs in dirty boxes.
//
// Branching (env BRANCH): 0=MRV cell, 1=bivalued box-digit,
// 2=triad (default), 3=band configuration. Triad branching picks a
// digit confined to exactly two triads of a row/column and locks it
// into one triad or the other. Env TIE selects the triad choice:
//   8  = smallest candidate-cell count over both triads
//   12 = first in band,digit,row scan order
//   28 = first in band,row,digit order (then stack,col,digit)
//   40 = first in group,band/stack,line,digit order (default)
// The first-candidate orders are much stronger on the benchmark sets
// than the score rule, but are order-sensitive (see report).
// Env toggles: BAND=0, BOXSUB=0, HIDDEN=0 disable propagation parts.
//
// Usage: proto-band [-r N] [--print] < puzzles
// Lines of 81 chars, '#' lines ignored. Stats on stderr.

use std::io::Read;
use std::time::Instant;

const PLACED: u16 = 0x200;
const DIGITS: u16 = 0x1ff;

const fn build_units() -> [[u8; 9]; 27] {
    let mut u = [[0u8; 9]; 27];
    let mut r = 0;
    while r < 9 {
        let mut c = 0;
        while c < 9 {
            u[r][c] = (r * 9 + c) as u8;
            u[9 + c][r] = (r * 9 + c) as u8;
            c += 1;
        }
        r += 1;
    }
    let mut b = 0;
    while b < 9 {
        let (br, bc) = (b / 3, b % 3);
        let mut i = 0;
        while i < 9 {
            u[18 + b][i] = ((br * 3 + i / 3) * 9 + bc * 3 + i % 3) as u8;
            i += 1;
        }
        b += 1;
    }
    u
}
const UNITS: [[u8; 9]; 27] = build_units();

const fn build_peers() -> [[u8; 20]; 81] {
    let mut p = [[0u8; 20]; 81];
    let mut cell = 0;
    while cell < 81 {
        let (r, c) = (cell / 9, cell % 9);
        let mut n = 0;
        let mut i = 0;
        while i < 9 {
            if i != c {
                p[cell][n] = (r * 9 + i) as u8;
                n += 1;
            }
            if i != r {
                p[cell][n] = (i * 9 + c) as u8;
                n += 1;
            }
            i += 1;
        }
        let (br, bc) = (r / 3 * 3, c / 3 * 3);
        let mut dr = 0;
        while dr < 3 {
            let mut dc = 0;
            while dc < 3 {
                let (rr, cc) = (br + dr, bc + dc);
                if rr != r && cc != c {
                    p[cell][n] = (rr * 9 + cc) as u8;
                    n += 1;
                }
                dc += 1;
            }
            dr += 1;
        }
        cell += 1;
    }
    p
}
const PEERS: [[u8; 20]; 81] = build_peers();

// Box-digit count base offset per cell (box * 9).
const fn build_cnt_idx() -> [u16; 81] {
    let mut u = [0u16; 81];
    let mut cell = 0;
    while cell < 81 {
        let (r, c) = (cell / 9, cell % 9);
        u[cell] = (((r / 3) * 3 + c / 3) * 9) as u16;
        cell += 1;
    }
    u
}
const CNT_IDX: [u16; 81] = build_cnt_idx();

// Triad mates: [h1, h2, v1, v2] other cells of the horizontal/vertical triad.
const fn build_mates() -> [[u8; 4]; 81] {
    let mut m = [[0u8; 4]; 81];
    let mut cell = 0;
    while cell < 81 {
        let (r, c) = (cell / 9, cell % 9);
        let mut n = 0;
        let mut dc = 0;
        while dc < 3 {
            let cc = (c / 3) * 3 + dc;
            if cc != c {
                m[cell][n] = (r * 9 + cc) as u8;
                n += 1;
            }
            dc += 1;
        }
        let mut dr = 0;
        while dr < 3 {
            let rr = (r / 3) * 3 + dr;
            if rr != r {
                m[cell][n] = (rr * 9 + c) as u8;
                n += 1;
            }
            dr += 1;
        }
        cell += 1;
    }
    m
}
const MATES: [[u8; 4]; 81] = build_mates();

// Triad-matrix base index (band*9 / stack*9) and triad bit per cell.
const fn build_mat_info() -> ([u8; 81], [u16; 81], [u8; 81], [u16; 81]) {
    let mut hb = [0u8; 81];
    let mut hbit = [0u16; 81];
    let mut vb = [0u8; 81];
    let mut vbit = [0u16; 81];
    let mut cell = 0;
    while cell < 81 {
        let (r, c) = (cell / 9, cell % 9);
        hb[cell] = ((r / 3) * 9) as u8;
        hbit[cell] = 1u16 << ((r % 3) * 3 + c / 3);
        vb[cell] = ((c / 3) * 9) as u8;
        vbit[cell] = 1u16 << ((c % 3) * 3 + r / 3);
        cell += 1;
    }
    (hb, hbit, vb, vbit)
}
const MAT_H_BASE: [u8; 81] = build_mat_info().0;
const MAT_H_BIT: [u16; 81] = build_mat_info().1;
const MAT_V_BASE: [u8; 81] = build_mat_info().2;
const MAT_V_BIT: [u16; 81] = build_mat_info().3;

const fn build_box_bit() -> [u16; 81] {
    let mut u = [0u16; 81];
    let mut cell = 0;
    while cell < 81 {
        let (r, c) = (cell / 9, cell % 9);
        u[cell] = 1u16 << ((r / 3) * 3 + c / 3);
        cell += 1;
    }
    u
}
const CELL_BOX_BIT: [u16; 81] = build_box_bit();

// Cells that lose the digit when it is locked into triad (row, box-col)
// resp. (col, box-row): rest of the line plus rest of the box.
const fn build_lock_h() -> [[u8; 12]; 27] {
    let mut t = [[0u8; 12]; 27];
    let mut r = 0;
    while r < 9 {
        let mut bc = 0;
        while bc < 3 {
            let mut n = 0;
            let mut c = 0;
            while c < 9 {
                if c / 3 != bc {
                    t[r * 3 + bc][n] = (r * 9 + c) as u8;
                    n += 1;
                }
                c += 1;
            }
            let mut dr = 0;
            while dr < 3 {
                let rr = (r / 3) * 3 + dr;
                if rr != r {
                    let mut dc = 0;
                    while dc < 3 {
                        t[r * 3 + bc][n] = (rr * 9 + bc * 3 + dc) as u8;
                        n += 1;
                        dc += 1;
                    }
                }
                dr += 1;
            }
            bc += 1;
        }
        r += 1;
    }
    t
}
const LOCK_H_CELLS: [[u8; 12]; 27] = build_lock_h();

const fn build_lock_v() -> [[u8; 12]; 27] {
    let mut t = [[0u8; 12]; 27];
    let mut c = 0;
    while c < 9 {
        let mut br = 0;
        while br < 3 {
            let mut n = 0;
            let mut r = 0;
            while r < 9 {
                if r / 3 != br {
                    t[c * 3 + br][n] = (r * 9 + c) as u8;
                    n += 1;
                }
                r += 1;
            }
            let mut dc = 0;
            while dc < 3 {
                let cc = (c / 3) * 3 + dc;
                if cc != c {
                    let mut dr = 0;
                    while dr < 3 {
                        t[c * 3 + br][n] = ((br * 3 + dr) * 9 + cc) as u8;
                        n += 1;
                        dr += 1;
                    }
                }
                dc += 1;
            }
            br += 1;
        }
        c += 1;
    }
    t
}
const LOCK_V_CELLS: [[u8; 12]; 27] = build_lock_v();

// The 6 permutations of 0,1,2 (row -> box-column within a band).
const PERMS: [[usize; 3]; 6] = [
    [0, 1, 2],
    [0, 2, 1],
    [1, 0, 2],
    [1, 2, 0],
    [2, 0, 1],
    [2, 1, 0],
];

// For a 9-bit triad-presence matrix: union of triads in some perfect
// matching, and the number of perfect matchings.
const fn build_match() -> ([u16; 512], [u8; 512]) {
    let mut sup = [0u16; 512];
    let mut cnt = [0u8; 512];
    let mut mask = 0usize;
    while mask < 512 {
        let mut s = 0u16;
        let mut n = 0u8;
        let mut pi = 0;
        while pi < 6 {
            let p = PERMS[pi];
            let bits = (1u16 << p[0]) | (1u16 << (3 + p[1])) | (1u16 << (6 + p[2]));
            if mask as u16 & bits == bits {
                s |= bits;
                n += 1;
            }
            pi += 1;
        }
        sup[mask] = s;
        cnt[mask] = n;
        mask += 1;
    }
    (sup, cnt)
}
const MATCH_SUP: [u16; 512] = build_match().0;
const MATCH_CNT: [u8; 512] = build_match().1;

#[derive(Clone, Copy)]
struct State {
    cand: [u16; 81],
    cnt: [u8; 81],
    unit_placed: [u16; 9],
    mat_h: [u16; 27],
    mat_v: [u16; 27],
    dirty: u64,     // bits 0..27 mat_h, 27..54 mat_v changed since band scan
    dirty_box: u16, // boxes changed since hidden-pair scan
    placed: u8,
}

impl State {
    fn new() -> Self {
        State {
            cand: [DIGITS; 81],
            cnt: [9; 81],
            unit_placed: [0; 9],
            mat_h: [0x1ff; 27],
            mat_v: [0x1ff; 27],
            dirty: (1u64 << 54) - 1,
            dirty_box: 0x1ff,
            placed: 0,
        }
    }
}

struct Queue {
    // Encoded cell<<4 | digit, deduplicated by cell. Upper bound per
    // propagation: one naked push per cell + one hidden trigger per
    // box-digit.
    buf: [std::mem::MaybeUninit<u16>; 384],
    inq: [u64; 2],
    head: usize,
    tail: usize,
}
impl Queue {
    fn new() -> Self {
        Queue {
            buf: [std::mem::MaybeUninit::uninit(); 384],
            inq: [0; 2],
            head: 0,
            tail: 0,
        }
    }
    #[inline]
    fn push(&mut self, cell: u8, digit: u8) {
        // A second forced digit for a queued cell surfaces as a
        // contradiction when the first is placed, so dedupe is safe.
        let word = (cell >> 6) as usize;
        let bit = 1u64 << (cell & 63);
        if self.inq[word] & bit == 0 {
            self.inq[word] |= bit;
            unsafe {
                self.buf
                    .get_unchecked_mut(self.tail)
                    .write(((cell as u16) << 4) | digit as u16);
            }
            self.tail += 1;
        }
    }
    #[inline]
    fn pop(&mut self) -> Option<(u8, u8)> {
        if self.head < self.tail {
            let v = unsafe { self.buf.get_unchecked(self.head).assume_init() };
            self.head += 1;
            let cell = (v >> 4) as u8;
            self.inq[(cell >> 6) as usize] &= !(1u64 << (cell & 63));
            Some((cell, (v & 0xf) as u8))
        } else {
            None
        }
    }
}

#[derive(Clone, Copy)]
enum Action {
    Place(u8, u8),
    LockH(u8, u8, u8),      // row, box-col, digit
    LockV(u8, u8, u8),      // col, box-row, digit
    BandH(u8, u8, [u8; 3]), // band, digit, perm
    BandV(u8, u8, [u8; 3]), // stack, digit, perm
}

struct Solver {
    guesses: u64,
    nodes: u64,
    band_scans: u64,
    branch: u8,
    tie: u8,
    band: bool,
    boxsub: bool,
    hidden: bool,
}

impl Solver {
    // Book-keeping after digit d was removed from cell's candidates
    // (cand already updated): box-digit count, hidden-single trigger,
    // triad-presence matrices. False on contradiction.
    // Indices come from const tables / digits < 9, in range by
    // construction; unchecked access avoids bounds checks here.
    #[inline]
    fn after_removal(&mut self, st: &mut State, q: &mut Queue, cell: usize, d: u8) -> bool {
        let bit = 1u16 << d;
        unsafe {
            if self.boxsub {
                st.dirty_box |= *CELL_BOX_BIT.get_unchecked(cell);
            }
            let box_base = *CNT_IDX.get_unchecked(cell) as usize;
            let idx = box_base + d as usize;
            let v = *st.cnt.get_unchecked(idx) - 1;
            *st.cnt.get_unchecked_mut(idx) = v;
            if v == 0 {
                return false;
            }
            if v == 1 && self.hidden {
                let b = box_base / 9;
                if *st.unit_placed.get_unchecked(b) & bit == 0 {
                    for &cc in UNITS.get_unchecked(18 + b).iter() {
                        let cv = *st.cand.get_unchecked(cc as usize);
                        if cv & bit != 0 && cv & PLACED == 0 {
                            q.push(cc, d);
                            break;
                        }
                    }
                }
            }
            let mates = MATES.get_unchecked(cell);
            if (*st.cand.get_unchecked(*mates.get_unchecked(0) as usize)
                | *st.cand.get_unchecked(*mates.get_unchecked(1) as usize))
                & bit
                == 0
            {
                let idx = *MAT_H_BASE.get_unchecked(cell) as usize + d as usize;
                let mb = *MAT_H_BIT.get_unchecked(cell);
                if *st.mat_h.get_unchecked(idx) & mb != 0 {
                    *st.mat_h.get_unchecked_mut(idx) &= !mb;
                    st.dirty |= 1u64 << idx;
                }
            }
            if (*st.cand.get_unchecked(*mates.get_unchecked(2) as usize)
                | *st.cand.get_unchecked(*mates.get_unchecked(3) as usize))
                & bit
                == 0
            {
                let idx = *MAT_V_BASE.get_unchecked(cell) as usize + d as usize;
                let mb = *MAT_V_BIT.get_unchecked(cell);
                if *st.mat_v.get_unchecked(idx) & mb != 0 {
                    *st.mat_v.get_unchecked_mut(idx) &= !mb;
                    st.dirty |= 1u64 << (27 + idx);
                }
            }
        }
        true
    }

    #[inline]
    fn elim(&mut self, st: &mut State, q: &mut Queue, cell: usize, d: u8) -> Option<bool> {
        let bit = 1u16 << d;
        let cur = unsafe { *st.cand.get_unchecked(cell) };
        if cur & bit == 0 {
            return Some(false);
        }
        if cur & PLACED != 0 {
            return None;
        }
        let nc = cur & !bit;
        if nc == 0 {
            return None;
        }
        unsafe {
            *st.cand.get_unchecked_mut(cell) = nc;
        }
        if nc & (nc - 1) == 0 {
            q.push(cell as u8, nc.trailing_zeros() as u8);
        }
        if !self.after_removal(st, q, cell, d) {
            return None;
        }
        Some(true)
    }

    #[inline]
    fn place(&mut self, st: &mut State, q: &mut Queue, cell: usize, d: u8) -> bool {
        let bit = 1u16 << d;
        let cur = unsafe { *st.cand.get_unchecked(cell) };
        if cur & PLACED != 0 {
            return cur & bit != 0;
        }
        if cur & bit == 0 {
            return false;
        }
        let old = cur & DIGITS;
        unsafe {
            *st.cand.get_unchecked_mut(cell) = bit | PLACED;
            *st.unit_placed
                .get_unchecked_mut(*CNT_IDX.get_unchecked(cell) as usize / 9) |= bit;
        }
        st.placed += 1;
        let mut others = old & !bit;
        while others != 0 {
            let d2 = others.trailing_zeros() as u8;
            others &= others - 1;
            if !self.after_removal(st, q, cell, d2) {
                return false;
            }
        }
        for &p in unsafe { PEERS.get_unchecked(cell) }.iter() {
            if unsafe { *st.cand.get_unchecked(p as usize) } & bit != 0
                && self.elim(st, q, p as usize, d).is_none()
            {
                return false;
            }
        }
        true
    }

    fn lock_h(&mut self, st: &mut State, q: &mut Queue, r: usize, bc: usize, d: u8) -> Option<bool> {
        let mut changed = false;
        for &cell in LOCK_H_CELLS[r * 3 + bc].iter() {
            changed |= self.elim(st, q, cell as usize, d)?;
        }
        Some(changed)
    }

    fn lock_v(&mut self, st: &mut State, q: &mut Queue, c: usize, br: usize, d: u8) -> Option<bool> {
        let mut changed = false;
        for &cell in LOCK_V_CELLS[c * 3 + br].iter() {
            changed |= self.elim(st, q, cell as usize, d)?;
        }
        Some(changed)
    }

    fn apply(&mut self, st: &mut State, q: &mut Queue, a: Action) -> bool {
        match a {
            Action::Place(cell, d) => self.place(st, q, cell as usize, d),
            Action::LockH(r, bc, d) => self.lock_h(st, q, r as usize, bc as usize, d).is_some(),
            Action::LockV(c, br, d) => self.lock_v(st, q, c as usize, br as usize, d).is_some(),
            Action::BandH(band, d, perm) => {
                for dr in 0..3 {
                    if self
                        .lock_h(st, q, band as usize * 3 + dr, perm[dr] as usize, d)
                        .is_none()
                    {
                        return false;
                    }
                }
                true
            }
            Action::BandV(stack, d, perm) => {
                for dc in 0..3 {
                    if self
                        .lock_v(st, q, stack as usize * 3 + dc, perm[dc] as usize, d)
                        .is_none()
                    {
                        return false;
                    }
                }
                true
            }
        }
    }

    // Band/stack matching propagation over maintained triad matrices,
    // only those changed since the last scan (dirty bitmask).
    fn band_scan(&mut self, st: &mut State, q: &mut Queue) -> Option<bool> {
        self.band_scans += 1;
        let mut changed = false;
        while st.dirty != 0 {
            let idx = st.dirty.trailing_zeros() as usize;
            st.dirty &= st.dirty - 1;
            if idx < 27 {
                let (band, d) = (idx / 9, (idx % 9) as u8);
                let mat = st.mat_h[idx] & 0x1ff;
                let sup = MATCH_SUP[mat as usize];
                if sup == 0 {
                    return None;
                }
                let mut unsup = mat & !sup;
                while unsup != 0 {
                    let t = unsup.trailing_zeros() as usize;
                    unsup &= unsup - 1;
                    let (r, bc) = (band * 3 + t / 3, t % 3);
                    for dc in 0..3 {
                        changed |= self.elim(st, q, r * 9 + bc * 3 + dc, d)?;
                    }
                }
            } else {
                let idx = idx - 27;
                let (stack, d) = (idx / 9, (idx % 9) as u8);
                let mat = st.mat_v[idx] & 0x1ff;
                let sup = MATCH_SUP[mat as usize];
                if sup == 0 {
                    return None;
                }
                let mut unsup = mat & !sup;
                while unsup != 0 {
                    let t = unsup.trailing_zeros() as usize;
                    unsup &= unsup - 1;
                    let (c, br) = (stack * 3 + t / 3, t % 3);
                    for dr in 0..3 {
                        changed |= self.elim(st, q, (br * 3 + dr) * 9 + c, d)?;
                    }
                }
            }
        }
        Some(changed)
    }

    // Hidden pairs inside dirty boxes: two digits with the same two
    // candidate cells lose all other digits from those cells.
    fn boxsub_scan(&mut self, st: &mut State, q: &mut Queue) -> Option<bool> {
        let mut changed = false;
        while st.dirty_box != 0 {
            let b = st.dirty_box.trailing_zeros() as usize;
            st.dirty_box &= st.dirty_box - 1;
            let cells = UNITS[18 + b];
            let mut m = [0u16; 9];
            for i in 0..9 {
                m[i] = st.cand[cells[i] as usize];
            }
            let mut hdig = [0u8; 9];
            let mut hdm = [0u16; 9];
            let mut nh = 0;
            for d in 0..9u8 {
                if st.cnt[b * 9 + d as usize] == 2 && st.unit_placed[b] & (1u16 << d) == 0 {
                    let bit = 1u16 << d;
                    let mut dm = 0u16;
                    for i in 0..9 {
                        if m[i] & PLACED == 0 && m[i] & bit != 0 {
                            dm |= 1 << i;
                        }
                    }
                    if dm.count_ones() == 2 {
                        hdig[nh] = d;
                        hdm[nh] = dm;
                        nh += 1;
                    }
                }
            }
            for i in 0..nh {
                for j in i + 1..nh {
                    if hdm[i] == hdm[j] {
                        let keep = (1u16 << hdig[i]) | (1u16 << hdig[j]);
                        for k in 0..9 {
                            if hdm[i] & (1 << k) != 0 {
                                let mut others =
                                    (st.cand[cells[k] as usize] & DIGITS) & !keep;
                                while others != 0 {
                                    let d = others.trailing_zeros() as u8;
                                    others &= others - 1;
                                    changed |= self.elim(st, q, cells[k] as usize, d)?;
                                }
                            }
                        }
                    }
                }
            }
        }
        Some(changed)
    }

    fn propagate(&mut self, st: &mut State, q: &mut Queue) -> bool {
        loop {
            while let Some((cell, d)) = q.pop() {
                if !self.place(st, q, cell as usize, d) {
                    return false;
                }
            }
            if st.placed == 81 {
                return true;
            }
            if self.band {
                match self.band_scan(st, q) {
                    None => return false,
                    Some(true) => continue,
                    Some(false) => {}
                }
            }
            if self.boxsub {
                match self.boxsub_scan(st, q) {
                    None => return false,
                    Some(true) => continue,
                    Some(false) => {}
                }
            }
            return true;
        }
    }

    fn branch_actions(&self, st: &State, out: &mut [Action; 9]) -> usize {
        match self.branch {
            1 => self.branch_bivalued(st, out).unwrap_or_else(|| self.branch_mrv(st, out)),
            2 => self
                .branch_triad(st, out)
                .unwrap_or_else(|| self.branch_bivalued(st, out).unwrap_or_else(|| self.branch_mrv(st, out))),
            3 => self.branch_band(st, out).unwrap_or_else(|| self.branch_mrv(st, out)),
            _ => self.branch_mrv(st, out),
        }
    }

    fn branch_mrv(&self, st: &State, out: &mut [Action; 9]) -> usize {
        let mut best = usize::MAX;
        let mut best_pc = 10u32;
        for cell in 0..81 {
            let cv = st.cand[cell];
            if cv & PLACED == 0 {
                let pc = (cv & DIGITS).count_ones();
                if pc < best_pc {
                    best_pc = pc;
                    best = cell;
                    if pc == 2 {
                        break;
                    }
                }
            }
        }
        let mut mask = st.cand[best] & DIGITS;
        let mut n = 0;
        while mask != 0 {
            let d = mask.trailing_zeros() as u8;
            mask &= mask - 1;
            out[n] = Action::Place(best as u8, d);
            n += 1;
        }
        n
    }

    // Digit with exactly two placements in a box: branch on the cells.
    fn branch_bivalued(&self, st: &State, out: &mut [Action; 9]) -> Option<usize> {
        for b in 0..9 {
            for d in 0..9u8 {
                if st.cnt[b * 9 + d as usize] != 2 || st.unit_placed[b] & (1u16 << d) != 0 {
                    continue;
                }
                let bit = 1u16 << d;
                let mut found = [0u8; 2];
                let mut k = 0;
                for &cc in UNITS[18 + b].iter() {
                    if st.cand[cc as usize] & bit != 0 {
                        found[k] = cc;
                        k += 1;
                    }
                }
                out[0] = Action::Place(found[0], d);
                out[1] = Action::Place(found[1], d);
                return Some(2);
            }
        }
        None
    }

    // Digit in exactly two triads of a row/column: lock into one or other.
    fn branch_triad(&self, st: &State, out: &mut [Action; 9]) -> Option<usize> {
        match self.tie {
            28 | 40 => self.branch_triad_ordered(st, out),
            12 => self.branch_triad_first(st, out),
            _ => self.branch_triad_scored(st, out),
        }
    }

    // First candidate in band,digit,row order, then stack,digit,col.
    fn branch_triad_first(&self, st: &State, out: &mut [Action; 9]) -> Option<usize> {
        for band in 0..3 {
            for d in 0..9u8 {
                let mat = st.mat_h[band * 9 + d as usize];
                for dr in 0..3 {
                    let row_bits = (mat >> (dr * 3)) & 0x7;
                    if row_bits.count_ones() == 2 {
                        let (b0, b1) = pair_bits(row_bits);
                        let r = (band * 3 + dr) as u8;
                        out[0] = Action::LockH(r, b0 as u8, d);
                        out[1] = Action::LockH(r, b1 as u8, d);
                        return Some(2);
                    }
                }
            }
        }
        for stack in 0..3 {
            for d in 0..9u8 {
                let mat = st.mat_v[stack * 9 + d as usize];
                for dc in 0..3 {
                    let col_bits = (mat >> (dc * 3)) & 0x7;
                    if col_bits.count_ones() == 2 {
                        let (b0, b1) = pair_bits(col_bits);
                        let c = (stack * 3 + dc) as u8;
                        out[0] = Action::LockV(c, b0 as u8, d);
                        out[1] = Action::LockV(c, b1 as u8, d);
                        return Some(2);
                    }
                }
            }
        }
        None
    }

    // First candidate in line-before-digit scan orders:
    // tie=28: band,row,digit then stack,col,digit.
    // tie=40: group, band rows then stack cols, line, digit.
    fn branch_triad_ordered(&self, st: &State, out: &mut [Action; 9]) -> Option<usize> {
        fn band_first(st: &State, band: usize, out: &mut [Action; 9]) -> bool {
            for dr in 0..3 {
                for d in 0..9u8 {
                    let mat = st.mat_h[band * 9 + d as usize];
                    let row_bits = (mat >> (dr * 3)) & 0x7;
                    if row_bits.count_ones() == 2 {
                        let (b0, b1) = pair_bits(row_bits);
                        let r = (band * 3 + dr) as u8;
                        out[0] = Action::LockH(r, b0 as u8, d);
                        out[1] = Action::LockH(r, b1 as u8, d);
                        return true;
                    }
                }
            }
            false
        }
        fn stack_first(st: &State, stack: usize, out: &mut [Action; 9]) -> bool {
            for dc in 0..3 {
                for d in 0..9u8 {
                    let mat = st.mat_v[stack * 9 + d as usize];
                    let col_bits = (mat >> (dc * 3)) & 0x7;
                    if col_bits.count_ones() == 2 {
                        let (b0, b1) = pair_bits(col_bits);
                        let c = (stack * 3 + dc) as u8;
                        out[0] = Action::LockV(c, b0 as u8, d);
                        out[1] = Action::LockV(c, b1 as u8, d);
                        return true;
                    }
                }
            }
            false
        }
        if self.tie == 28 {
            for band in 0..3 {
                if band_first(st, band, out) {
                    return Some(2);
                }
            }
            for stack in 0..3 {
                if stack_first(st, stack, out) {
                    return Some(2);
                }
            }
        } else {
            for grp in 0..3 {
                if band_first(st, grp, out) || stack_first(st, grp, out) {
                    return Some(2);
                }
            }
        }
        None
    }

    // Candidate with smallest total candidate cells over both triads.
    fn branch_triad_scored(&self, st: &State, out: &mut [Action; 9]) -> Option<usize> {
        let mut best: Option<(u32, Action, Action)> = None;
        let consider = |score: u32, a: Action, b: Action, best: &mut Option<(u32, Action, Action)>| {
            if best.map_or(true, |(bs, _, _)| score < bs) {
                *best = Some((score, a, b));
            }
        };
        for band in 0..3 {
            for d in 0..9u8 {
                let mat = st.mat_h[band * 9 + d as usize];
                let bit = 1u16 << d;
                for dr in 0..3 {
                    let row_bits = (mat >> (dr * 3)) & 0x7;
                    if row_bits.count_ones() == 2 {
                        let r = band * 3 + dr;
                        let (b0, b1) = pair_bits(row_bits);
                        let score = [b0, b1]
                            .iter()
                            .map(|&bc| {
                                (0..3)
                                    .filter(|&dc| st.cand[r * 9 + bc * 3 + dc] & bit != 0)
                                    .count()
                            })
                            .sum::<usize>() as u32;
                        consider(
                            score,
                            Action::LockH(r as u8, b0 as u8, d),
                            Action::LockH(r as u8, b1 as u8, d),
                            &mut best,
                        );
                    }
                }
            }
        }
        for stack in 0..3 {
            for d in 0..9u8 {
                let mat = st.mat_v[stack * 9 + d as usize];
                let bit = 1u16 << d;
                for dc in 0..3 {
                    let col_bits = (mat >> (dc * 3)) & 0x7;
                    if col_bits.count_ones() == 2 {
                        let c = stack * 3 + dc;
                        let (b0, b1) = pair_bits(col_bits);
                        let score = [b0, b1]
                            .iter()
                            .map(|&br| {
                                (0..3)
                                    .filter(|&dr| st.cand[(br * 3 + dr) * 9 + c] & bit != 0)
                                    .count()
                            })
                            .sum::<usize>() as u32;
                        consider(
                            score,
                            Action::LockV(c as u8, b0 as u8, d),
                            Action::LockV(c as u8, b1 as u8, d),
                            &mut best,
                        );
                    }
                }
            }
        }
        best.map(|(_, a, b)| {
            out[0] = a;
            out[1] = b;
            2
        })
    }

    // Band/stack digit with fewest valid configurations (>= 2):
    // branch over the configurations.
    fn branch_band(&self, st: &State, out: &mut [Action; 9]) -> Option<usize> {
        let mut best: Option<(u8, Action, [usize; 6], usize)> = None;
        for band in 0..3 {
            for d in 0..9u8 {
                let mat = st.mat_h[band * 9 + d as usize];
                let cnt = MATCH_CNT[(mat & 0x1ff) as usize];
                if cnt >= 2 && best.map_or(true, |(bc, _, _, _)| cnt < bc) {
                    let (idxs, n) = valid_perms(mat);
                    best = Some((cnt, Action::BandH(band as u8, d, [0; 3]), idxs, n));
                }
            }
        }
        for stack in 0..3 {
            for d in 0..9u8 {
                let mat = st.mat_v[stack * 9 + d as usize];
                let cnt = MATCH_CNT[(mat & 0x1ff) as usize];
                if cnt >= 2 && best.map_or(true, |(bc, _, _, _)| cnt < bc) {
                    let (idxs, n) = valid_perms(mat);
                    best = Some((cnt, Action::BandV(stack as u8, d, [0; 3]), idxs, n));
                }
            }
        }
        best.map(|(_, template, idxs, n)| {
            for i in 0..n {
                let p = PERMS[idxs[i]];
                let perm = [p[0] as u8, p[1] as u8, p[2] as u8];
                out[i] = match template {
                    Action::BandH(band, d, _) => Action::BandH(band, d, perm),
                    Action::BandV(stack, d, _) => Action::BandV(stack, d, perm),
                    _ => unreachable!(),
                };
            }
            n
        })
    }

    fn solve_action(&mut self, parent: &State, action: Action) -> Option<State> {
        let mut st = *parent;
        let mut q = Queue::new();
        if !self.apply(&mut st, &mut q, action) {
            return None;
        }
        self.solve_inner(&mut st, &mut q)
    }

    fn solve_inner(&mut self, st: &mut State, q: &mut Queue) -> Option<State> {
        self.nodes += 1;
        if !self.propagate(st, q) {
            return None;
        }
        if st.placed == 81 {
            return Some(*st);
        }
        let mut actions = [Action::Place(0, 0); 9];
        let n = self.branch_actions(st, &mut actions);
        for i in 0..n {
            self.guesses += 1;
            if let Some(sol) = self.solve_action(st, actions[i]) {
                return Some(sol);
            }
        }
        None
    }
}

// (first, second) set-bit positions of a 3-bit mask with 2 bits set.
fn pair_bits(bits: u16) -> (usize, usize) {
    match bits {
        0b011 => (0, 1),
        0b101 => (0, 2),
        _ => (1, 2),
    }
}

fn valid_perms(mat: u16) -> ([usize; 6], usize) {
    let mut idxs = [0usize; 6];
    let mut n = 0;
    for (pi, p) in PERMS.iter().enumerate() {
        let bits = (1u16 << p[0]) | (1u16 << (3 + p[1])) | (1u16 << (6 + p[2]));
        if mat & bits == bits {
            idxs[n] = pi;
            n += 1;
        }
    }
    (idxs, n)
}

// Build the initial state directly from givens: candidate masks,
// box-digit counts, triad matrices, initial single queue.
fn init_state(g: &[i8; 81]) -> Option<(State, Queue)> {
    let mut st = State::new();
    for cell in 0..81 {
        if g[cell] >= 0 {
            let d = g[cell] as u8;
            let bit = 1u16 << d;
            if st.cand[cell] & PLACED != 0 || st.cand[cell] & bit == 0 {
                return None;
            }
            st.cand[cell] = bit | PLACED;
            st.placed += 1;
            st.unit_placed[CNT_IDX[cell] as usize / 9] |= bit;
            for &p in PEERS[cell].iter() {
                let pc = st.cand[p as usize];
                if pc & PLACED != 0 && pc & bit != 0 {
                    return None;
                }
                st.cand[p as usize] = pc & !bit;
            }
        }
    }
    let mut seg_h = [0u16; 27];
    let mut seg_v = [0u16; 27];
    st.cnt = [0; 81];
    for cell in 0..81 {
        let mask = st.cand[cell] & DIGITS;
        if mask == 0 {
            return None;
        }
        let (r, c) = (cell / 9, cell % 9);
        seg_h[r * 3 + c / 3] |= mask;
        seg_v[c * 3 + r / 3] |= mask;
        let base = CNT_IDX[cell] as usize;
        let mut m = mask;
        while m != 0 {
            let d = m.trailing_zeros() as usize;
            m &= m - 1;
            st.cnt[base + d] += 1;
        }
    }
    st.mat_h = [0; 27];
    st.mat_v = [0; 27];
    for t in 0..27 {
        let (r, bc) = (t / 3, t % 3);
        let mut m = seg_h[t];
        while m != 0 {
            let d = m.trailing_zeros() as usize;
            m &= m - 1;
            st.mat_h[(r / 3) * 9 + d] |= 1u16 << ((r % 3) * 3 + bc);
        }
        let (c, br) = (t / 3, t % 3);
        let mut m = seg_v[t];
        while m != 0 {
            let d = m.trailing_zeros() as usize;
            m &= m - 1;
            st.mat_v[(c / 3) * 9 + d] |= 1u16 << ((c % 3) * 3 + br);
        }
    }
    let mut q = Queue::new();
    for cell in 0..81 {
        let cv = st.cand[cell];
        if cv & PLACED == 0 && (cv & DIGITS).count_ones() == 1 {
            q.push(cell as u8, (cv & DIGITS).trailing_zeros() as u8);
        }
    }
    for b in 0..9 {
        for d in 0..9u8 {
            if st.cnt[b * 9 + d as usize] == 1 && st.unit_placed[b] & (1u16 << d) == 0 {
                for &cc in UNITS[18 + b].iter() {
                    let cv = st.cand[cc as usize];
                    if cv & (1u16 << d) != 0 && cv & PLACED == 0 {
                        q.push(cc, d);
                        break;
                    }
                }
            }
        }
    }
    Some((st, q))
}

fn parse_puzzle(line: &str) -> Option<[i8; 81]> {
    let bytes = line.as_bytes();
    if bytes.len() < 81 {
        return None;
    }
    let mut g = [0i8; 81];
    for i in 0..81 {
        g[i] = match bytes[i] {
            b'1'..=b'9' => (bytes[i] - b'1') as i8,
            b'.' | b'0' => -1,
            _ => return None,
        };
    }
    Some(g)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut repeats: u64 = 1;
    let mut print = false;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--print" => print = true,
            "-r" => {
                i += 1;
                repeats = args.get(i).and_then(|s| s.parse().ok()).unwrap_or(1);
            }
            s if s.starts_with("-r") => {
                repeats = s[2..].parse().unwrap_or(1);
            }
            _ => {}
        }
        i += 1;
    }

    let env_u8 = |name: &str, default: u8| -> u8 {
        std::env::var(name)
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(default)
    };
    let mut solver = Solver {
        guesses: 0,
        nodes: 0,
        band_scans: 0,
        branch: env_u8("BRANCH", 2),
        tie: env_u8("TIE", 40),
        band: env_u8("BAND", 1) != 0,
        boxsub: env_u8("BOXSUB", 1) != 0,
        hidden: env_u8("HIDDEN", 1) != 0,
    };

    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).unwrap();
    let puzzles: Vec<[i8; 81]> = input
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(parse_puzzle)
        .collect();

    let start = Instant::now();
    let mut solved: u64 = 0;
    let mut out = String::new();
    for rep in 0..repeats {
        for g in &puzzles {
            let sol = match init_state(g) {
                Some((mut st, mut q)) => solver.solve_inner(&mut st, &mut q),
                None => None,
            };
            if let Some(sol) = sol {
                solved += 1;
                if print && rep == 0 {
                    for cell in 0..81 {
                        let d = (sol.cand[cell] & DIGITS).trailing_zeros() as u8;
                        out.push((b'1' + d) as char);
                    }
                    out.push('\n');
                }
            }
        }
    }
    let elapsed = start.elapsed().as_secs_f64();
    if print {
        print!("{}", out);
    }
    let total = puzzles.len() as u64 * repeats;
    eprintln!(
        "puzzles={} solved={} guesses={} time={:.3}s rate={:.0}/s us_per={:.2} guesses_per={:.1} nodes={} band_scans={}",
        total,
        solved,
        solver.guesses,
        elapsed,
        total as f64 / elapsed,
        elapsed * 1e6 / total as f64,
        solver.guesses as f64 / total as f64,
        solver.nodes,
        solver.band_scans
    );
}

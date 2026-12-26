#!/usr/bin/env python3
"""Replica Python del campeon fase 30 (f31: extensiones de cribado)

Base: replica fase 29/30 de proto-f30/replica.py; campeon 30 =
Cfg(degw_eligible=1, bivw_eligible=2, wcoef_eligible=5). Extensiones
f31 tras Cfg: gate elegible parametrizable (elig_ne2/elig_nu), gate
de score independiente del de orden (score_ne2/score_nu), coeficientes
por sub-regimen de raiz (sub_nu + *_sub), pesos por literal
(wlit_coef/wlit_mode), seleccion min_deg/max_bivp solo en elegible
via sel_eligible+sel_gate_*, switch a triada tras presupuesto.

Replica Python del campeon fase 29 (guesses exactos, sin velocidad).

Propagacion a punto fijo: naked singles + hidden singles de caja +
matching de banda (subsume locked y hidden de linea). La seleccion y
el orden de valores replican solve20 modo 16384 con gate25/cand29,
incluido el orden de bumps dom/wdeg de la cola-recursion (pending en
orden inverso) y aritmetica f32 en score/pesos. cfg31() replica el campeon fase 31: verificada guess a guess
contra el binario del repo con --v31champ (totales 1572/1551/957
en f32-train/f32-holdout/extreme, identicos).

Variantes de diagnostico tras Cfg: seleccion, orden de valores,
switch tras presupuesto de guesses, pairs/triada tras presupuesto,
desempate estructural, admision e3, coeficientes.
"""
import struct
from dataclasses import dataclass, field

ALL = (1 << 81) - 1
PEER = []
UNITS = []
for r in range(9):
    UNITS.append(sum(1 << (r * 9 + c) for c in range(9)))
for c in range(9):
    UNITS.append(sum(1 << (r * 9 + c) for r in range(9)))
BOXES = []
for br in range(3):
    for bc in range(3):
        m = 0
        for dr in range(3):
            for dc in range(3):
                m |= 1 << ((br * 3 + dr) * 9 + bc * 3 + dc)
        BOXES.append(m)
UNITS += BOXES
for c in range(81):
    r, col = divmod(c, 9)
    m = UNITS[r] | UNITS[9 + col] | BOXES[(r // 3) * 3 + col // 3]
    PEER.append(m & ~(1 << c))

# Triadas: 6 grupos (3 bandas H + 3 stacks V), 9 triadas por grupo.
# Grupo h<3: triada (dr, bc) = fila 3h+dr, columnas 3bc..3bc+2, indice dr*3+bc.
# Grupo 3+s: triada (br, dc) = columna 3s+dc, filas 3br..3br+2, indice br*3+dc.
TRIAD = []
for h in range(3):
    g = []
    for dr in range(3):
        for bc in range(3):
            m = 0
            for dc in range(3):
                m |= 1 << ((3 * h + dr) * 9 + 3 * bc + dc)
            g.append(m)
    TRIAD.append(g)
for s in range(3):
    g = []
    for br in range(3):
        for dc in range(3):
            m = 0
            for dr in range(3):
                m |= 1 << ((3 * br + dr) * 9 + 3 * s + dc)
            g.append(m)
    TRIAD.append(g)

import itertools
PERMS = list(itertools.permutations(range(3)))


def band_unsupported(mat):
    """mat: 9 bits presencia triada (fila=dr, col=bc). Devuelve mascara
    de triadas sin soporte en ningun matching perfecto, o None si no hay."""
    sup = 0
    for p in PERMS:
        if all(mat >> (dr * 3 + p[dr]) & 1 for dr in range(3)):
            for dr in range(3):
                sup |= 1 << (dr * 3 + p[dr])
    if sup == 0:
        return None
    return mat & ~sup


UNSUP = [band_unsupported(m) for m in range(512)]


def f32(x):
    return struct.unpack('f', struct.pack('f', x))[0]


@dataclass
class Cfg:
    # seleccion: champ|first|min_deg|max_bivp|deg_biv_now|w_heavy|struct_tie|eps_tie
    sel: str = 'champ'
    eps: float = 3.5
    # orden valores bivaluado: champ29|label|label_desc|houses_desc|freq_asc|freq_desc|peer_desc|peer_asc|houses_freq
    vord: str = 'champ29'
    gate29: bool = True
    gate25: bool = True
    wcoef: float = 5.0
    wcoef_hard: float = 3.0
    bivw: float = 0.75
    degw: float = 7.0
    bump_mul: float = 1.010
    pen_e3: float = 40.0
    e3_admit_ne2: int = 2          # admitir e3 si ne2<=esto (campeon 2)
    e3_eligible_pen: float = -1.0  # si >=0, en elegible admitir e3 con esta pen
    # switch tras presupuesto (solo elegible si switch_eligible)
    cap: int = -1                  # guesses locales > cap activa switch
    switch_eligible: bool = True
    switch_sel: str = ''           # seleccion tras cap
    switch_vord: str = ''          # orden tras cap
    switch_pairs: str = ''         # ''|hidden|naked|both tras cap (cada nodo)
    switch_triad: bool = False     # ramificar por triada tras cap
    pairs: str = ''                # pairs siempre: ''|hidden|naked|both
    triad: bool = False            # triada siempre
    bivw_eligible: float = -999.0
    wcoef_eligible: float = -999.0
    degw_eligible: float = -999.0
    sel_gate_ne2: int = 4
    sel_gate_nu: int = 56
    sel_eligible: str = ''         # seleccion solo en regimen cand29
    vord_eligible: str = ''        # orden solo en regimen cand29
    root_stats: dict = field(default_factory=dict)
    # --- extensiones fase 31 ---
    elig_ne2: int = 4              # gate elegible (orden+score si no hay score_*)
    elig_nu: int = 56
    score_ne2: int = -1            # >=0: gate de score independiente
    score_nu: int = -1
    sub_nu: int = -1               # >=0: sub-regimen raiz nu<=sub_nu en elegible
    degw_sub: float = -999.0
    bivw_sub: float = -999.0
    wcoef_sub: float = -999.0
    vord_sub: str = ''             # orden de valores solo en sub-regimen
    sel_sub: str = ''              # seleccion solo en sub-regimen
    e3_sub_pen: float = -1.0       # admitir e3 con esta pen solo en sub-regimen
    wlit_coef: float = 0.0         # >0: pesos por literal (celda,digito)
    wlit_mode: str = 'sum'         # sum|max|min de los digitos de la celda
    bump_eligible: float = -1.0    # bump_mul en elegible
    pen_e3_eligible2: float = -1.0 # alias no usado
    # --- extensiones fase 32 ---
    degw_mid: float = -999.0       # regimen medio: elegible y no sub (nu 51-56)
    bivw_mid: float = -999.0
    wcoef_mid: float = -999.0
    vord_mid: str = ''
    e3_mid_pen: float = -1.0
    sub2_nu: int = -1              # sub-sub-regimen raiz nu<=sub2_nu
    degw_sub2: float = -999.0
    bivw_sub2: float = -999.0
    wcoef_sub2: float = -999.0
    vord_sub2: str = ''
    e3_sub2_pen: float = -1.0
    sub_ne2min: int = 0            # sub exige ne2 en [min,max]
    sub_ne2max: int = 99
    mid_ne2min: int = 0            # mid exige ne2>=esto (si no, elegible base)
    bump_sub: float = -1.0
    bump_mid: float = -1.0
    lin_w: tuple = (1.0,0.0,0.0,0.0)  # houses, peer_cand, biv_peer, freq; orden desc
    budget: int = -1  # >0: abortar si guesses supera (restart)
    probe_max_depth: int = 99
    probe_max_guesses: int = 9999
    probe_hdiff_max: int = 99
    pairs_max_depth: int = 99
    triad_max_depth: int = 99
    pairs_eligible_only: bool = False
    triad_eligible_only: bool = False
    triad_regime: str = ''  # ''|sub|mid
    regate_after_pairs: bool = False
    pairs_regime: str = ''  # ''|sub|mid
    probe_regime: str = ''
    pairs_nu_max: int = 99
    probe_nu_max: int = 99
    root_nu: int = 99
    alt_candnu_max: float = -1.0
    alt_deg_max: float = -1.0
    alt_bivp_min: float = -1.0
    alt_ne2nu_min: float = -1.0
    alt_degw_sub: float = -999.0
    alt_degw_mid: float = -999.0
    alt_vord_sub: str = ''
    alt_vord_mid: str = ''
    pairs_alt_only: bool = False
    probe_alt_only: bool = False


class BudgetExceeded(Exception):
    pass


class Solver:
    def __init__(self, cfg=None):
        self.cfg = cfg or Cfg()

    def solve(self, puzzle):
        cfg = self.cfg
        b = [ALL] * 9
        u = ALL
        solved_box = [0] * 9
        for c, ch in enumerate(puzzle):
            if ch.isdigit() and ch != '0':
                d = ord(ch) - 49
                bit = 1 << c
                if not (b[d] & bit) or not (u & bit):
                    return None, 0
                for dd in range(9):
                    if dd != d:
                        b[dd] &= ~bit
                b[d] &= ~(PEER[c])
                b[d] |= bit
                u &= ~bit
                solved_box[d] |= 1 << ((c // 27) * 3 + (c % 9) // 3)
        self.w = [0.0] * 81
        self.wlit = [[0.0] * 9 for _ in range(81)]
        self.bump = 1.0
        self.guesses = 0
        self.hard25 = False
        self.cand29 = False
        self.selgate = False
        self.scoregate = False
        self.subgate = False
        self.midgate = False
        self.sub2gate = False
        self.altgate = False
        self.root_done = False
        out = self.search(b, u, solved_box, 0)
        if out is None:
            return None, self.guesses
        sol = ['?'] * 81
        for d in range(9):
            m = out[d]
            while m:
                bit = m & -m
                sol[bit.bit_length() - 1] = str(d + 1)
                m ^= bit
        return ''.join(sol), self.guesses

    def on_fail(self, cell, digit=None):
        self.w[cell] = f32(self.w[cell] + self.bump)
        if digit is not None and self.cfg.wlit_coef:
            self.wlit[cell][digit] = f32(self.wlit[cell][digit] + self.bump)
        self.bump = f32(self.bump * f32(self.cfg.bump_mul))

    def propagate(self, b, u, solved_box):
        """Punto fijo. Devuelve (b,u,solved_box) o None."""
        b = b[:]
        solved_box = solved_box[:]
        while True:
            once = twice = 0
            for d in range(9):
                twice |= once & b[d]
                once |= b[d]
            if u & ~once:
                return None
            singles = u & once & ~twice
            if singles:
                # asignar todos los singles del lote
                assign = []
                m = singles
                while m:
                    bit = m & -m
                    c = bit.bit_length() - 1
                    m ^= bit
                    for d in range(9):
                        if b[d] & bit:
                            assign.append((c, d))
                            break
                for c, d in assign:
                    bit = 1 << c
                    if not (u & bit):
                        # ya asignada en el lote: conflicto si otro digito
                        if not (b[d] & bit):
                            return None
                        continue
                    if not (b[d] & bit):
                        return None
                    # conflicto: peer ya resuelto con d
                    if b[d] & PEER[c] & ~u:
                        return None
                    for dd in range(9):
                        if dd != d:
                            b[dd] &= ~bit
                    b[d] &= ~PEER[c]
                    b[d] |= bit
                    u &= ~bit
                    solved_box[d] |= 1 << ((c // 27) * 3 + (c % 9) // 3)
                continue
            if u == 0:
                return b, u, solved_box
            # hidden singles de caja
            found = []
            for d in range(9):
                if solved_box[d] == 0x1ff:
                    continue
                bdu = b[d] & u
                for bx in range(9):
                    if solved_box[d] >> bx & 1:
                        continue
                    m = bdu & BOXES[bx]
                    if m == 0:
                        if b[d] & BOXES[bx] == 0:
                            return None
                    elif m & (m - 1) == 0:
                        found.append((m.bit_length() - 1, d))
            if found:
                for c, d in found:
                    bit = 1 << c
                    if not (u & bit):
                        if not (b[d] & bit):
                            return None
                        continue
                    if not (b[d] & bit):
                        return None
                    if b[d] & PEER[c] & ~u:
                        return None
                    for dd in range(9):
                        if dd != d:
                            b[dd] &= ~bit
                    b[d] &= ~PEER[c]
                    b[d] |= bit
                    u &= ~bit
                    solved_box[d] |= 1 << ((c // 27) * 3 + (c % 9) // 3)
                continue
            # matching de banda
            changed = False
            for d in range(9):
                if solved_box[d] == 0x1ff:
                    continue
                bd = b[d]
                for g in range(6):
                    mat = 0
                    for t in range(9):
                        if bd & TRIAD[g][t]:
                            mat |= 1 << t
                    unsup = UNSUP[mat]
                    if unsup is None:
                        return None
                    while unsup:
                        bit = unsup & -unsup
                        t = bit.bit_length() - 1
                        unsup ^= bit
                        elim = bd & u & TRIAD[g][t]
                        if elim:
                            bd &= ~elim
                            changed = True
                b[d] = bd
            if changed:
                continue
            return b, u, solved_box

    def pairs_elim(self, b, u, kind):
        """Hidden/naked pairs en 27 unidades. Devuelve (b, changed)."""
        b = b[:]
        changed = False
        if kind in ('hidden', 'both', 'boxhidden', 'rhidden'):
            units = BOXES if kind == 'boxhidden' else UNITS[:18] if kind == 'rhidden' else UNITS
            for unit in units:
                uu = unit & u
                if not uu:
                    continue
                place = [b[d] & uu for d in range(9)]
                cand = [d for d in range(9) if (place[d]).bit_count() == 2]
                for i in range(len(cand)):
                    for j in range(i + 1, len(cand)):
                        d1, d2 = cand[i], cand[j]
                        if place[d1] != place[d2]:
                            continue
                        for dd in range(9):
                            if dd in (d1, d2):
                                continue
                            elim = b[dd] & place[d1]
                            if elim:
                                b[dd] &= ~elim
                                changed = True
        if kind in ('naked', 'both'):
            # celdas e2 con firma
            once = twice = thrice = 0
            for d in range(9):
                thrice |= twice & b[d]
                twice |= once & b[d]
                once |= b[d]
            e2 = u & twice & ~thrice
            cells = []
            m = e2
            while m:
                bit = m & -m
                c = bit.bit_length() - 1
                m ^= bit
                sig = tuple(d for d in range(9) if b[d] & bit)
                cells.append((c, sig))
            for i in range(len(cells)):
                for j in range(i + 1, len(cells)):
                    ci, si = cells[i]
                    cj, sj = cells[j]
                    if si != sj:
                        continue
                    shared = PEER[ci] >> cj & 1
                    if not shared:
                        continue
                    # unidades comunes: celdas peer de ambas
                    others = PEER[ci] & PEER[cj] & u
                    # ojo: peer comun != misma unidad necesariamente;
                    # restringir a unidades que contienen ambas
                    others = 0
                    for unit in UNITS:
                        if unit >> ci & 1 and unit >> cj & 1:
                            others |= unit & u
                    others &= ~((1 << ci) | (1 << cj))
                    for d in si:
                        elim = b[d] & others
                        if elim:
                            b[d] &= ~elim
                            changed = True
        return b, changed

    def find_triad(self, b, u):
        """Branch 9 fase 9: digito en exactamente dos triadas de una
        fila/columna; hijos eliminan una de ellas. Menor total de
        candidatas; desempate por orden de barrido (banda,digito,fila;
        stack,digito,columna)."""
        best = None
        for h in range(3):
            for d in range(9):
                mat = 0
                for t in range(9):
                    if b[d] & TRIAD[h][t]:
                        mat |= 1 << t
                for dr in range(3):
                    row_bits = (mat >> (dr * 3)) & 0x7
                    if (row_bits).bit_count() == 2:
                        b0 = (row_bits & -row_bits).bit_length() - 1
                        rb = row_bits & (row_bits - 1)
                        b1 = (rb & -rb).bit_length() - 1
                        ta = TRIAD[h][dr * 3 + b0]
                        tb = TRIAD[h][dr * 3 + b1]
                        ea = b[d] & u & tb
                        eb = b[d] & u & ta
                        score = (ea | eb).bit_count()
                        if best is None or score < best[0]:
                            best = (score, d, ea, eb)
        for s in range(3):
            for d in range(9):
                mat = 0
                for t in range(9):
                    if b[d] & TRIAD[3 + s][t]:
                        mat |= 1 << t
                for dc in range(3):
                    col_bits = ((mat >> dc) & 1) | (((mat >> (3 + dc)) & 1) << 1) \
                        | (((mat >> (6 + dc)) & 1) << 2)
                    if (col_bits).bit_count() == 2:
                        b0 = (col_bits & -col_bits).bit_length() - 1
                        rb = col_bits & (col_bits - 1)
                        b1 = (rb & -rb).bit_length() - 1
                        ta = TRIAD[3 + s][b0 * 3 + dc]
                        tb = TRIAD[3 + s][b1 * 3 + dc]
                        ea = b[d] & u & tb
                        eb = b[d] & u & ta
                        score = (ea | eb).bit_count()
                        if best is None or score < best[0]:
                            best = (score, d, ea, eb)
        if best is None:
            return None
        return best[1], best[2], best[3]

    def search(self, b, u, solved_box, depth):
        cfg = self.cfg
        pending = []
        while True:
            r = self.propagate(b, u, solved_box)
            if r is None:
                for cell, digit in reversed(pending):
                    self.on_fail(cell, digit)
                return None
            b, u, solved_box = r
            if u == 0:
                return b
            once = twice = thrice = four = 0
            for d in range(9):
                four |= thrice & b[d]
                thrice |= twice & b[d]
                twice |= once & b[d]
                once |= b[d]
            e2 = u & twice & ~thrice
            e3 = u & thrice & ~four
            ne2 = (e2).bit_count()
            nu = (u).bit_count()
            if depth == 0 and not self.root_done:
                self.root_done = True
                self.hard25 = cfg.gate25 and ne2 <= 2 and nu >= 55
                self.cand29 = cfg.gate29 and ne2 >= cfg.elig_ne2 and nu <= cfg.elig_nu
                self.selgate = ne2 >= cfg.sel_gate_ne2 and nu <= cfg.sel_gate_nu
                if cfg.score_ne2 >= 0:
                    self.scoregate = ne2 >= cfg.score_ne2 and nu <= cfg.score_nu
                else:
                    self.scoregate = self.cand29
                self.subgate = self.cand29 and cfg.sub_nu >= 0 and nu <= cfg.sub_nu \
                    and cfg.sub_ne2min <= ne2 <= cfg.sub_ne2max
                self.midgate = self.cand29 and not self.subgate and ne2 >= cfg.mid_ne2min
                self.sub2gate = self.subgate and cfg.sub2_nu >= 0 and nu <= cfg.sub2_nu
                if self.subgate and cfg.bump_sub > 0:
                    cfg.bump_mul = cfg.bump_sub
                if self.midgate and cfg.bump_mid > 0:
                    cfg.bump_mul = cfg.bump_mid
                if self.cand29 and (cfg.alt_candnu_max > 0 or cfg.alt_deg_max > 0 or cfg.alt_bivp_min > 0 or cfg.alt_ne2nu_min > 0):
                    cand_tot = sum((b[d] & u).bit_count() for d in range(9))
                    self.altgate = True
                    if cfg.alt_candnu_max > 0 and cand_tot / nu > cfg.alt_candnu_max:
                        self.altgate = False
                    if cfg.alt_deg_max > 0 or cfg.alt_bivp_min > 0:
                        degs = []; bivps = []
                        mm = e2
                        while mm:
                            bit = mm & -mm; cc = bit.bit_length() - 1; mm ^= bit
                            degs.append((PEER[cc] & u).bit_count())
                            bivps.append((PEER[cc] & e2).bit_count())
                        if cfg.alt_deg_max > 0 and degs and sum(degs) / len(degs) > cfg.alt_deg_max:
                            self.altgate = False
                        if cfg.alt_bivp_min > 0 and bivps and sum(bivps) / len(bivps) < cfg.alt_bivp_min:
                            self.altgate = False
                    if cfg.alt_ne2nu_min > 0 and ne2 / nu < cfg.alt_ne2nu_min:
                        self.altgate = False
                if self.cand29 and cfg.bump_eligible > 0:
                    cfg.bump_mul = cfg.bump_eligible
                self.root_nu = nu
                cfg.root_stats.update(ne2=ne2, nu=nu,
                                      hard25=self.hard25, cand29=self.cand29)
            switched = cfg.cap >= 0 and self.guesses > cfg.cap and \
                (self.cand29 or not cfg.switch_eligible)
            # pairs
            pk = cfg.pairs or (cfg.switch_pairs if switched else '')
            if depth > cfg.pairs_max_depth or (cfg.pairs_eligible_only and not self.cand29):
                pk = ''
            if cfg.pairs_regime == 'sub' and not self.subgate: pk = ''
            if cfg.pairs_regime == 'mid' and not self.midgate: pk = ''
            if self.root_nu > cfg.pairs_nu_max: pk = ''
            if cfg.pairs_alt_only and not self.altgate: pk = ''
            if pk:
                b2, changed = self.pairs_elim(b, u, pk)
                if changed:
                    b = b2
                    if cfg.regate_after_pairs and depth == 0:
                        self.root_done = False
                    continue
            # triada
            triad_ok = cfg.triad and depth <= cfg.triad_max_depth and \
                (not cfg.triad_eligible_only or self.cand29) and \
                (cfg.triad_regime != 'sub' or self.subgate) and \
                (cfg.triad_regime != 'mid' or self.midgate)
            if triad_ok or (switched and cfg.switch_triad):
                ft = self.find_triad(b, u)
                if ft is not None:
                    d, ea, eb = ft
                    for elim in (ea, eb):
                        self.guesses += 1
                        if cfg.budget > 0 and self.guesses > cfg.budget:
                            raise BudgetExceeded
                        child = b[:]
                        child[d] &= ~elim
                        out = self.search(child, u, solved_box, depth + 1)
                        if out is not None:
                            return out
                    for cell, digit in reversed(pending):
                        self.on_fail(cell, digit)
                    return None
            admit = ne2 <= cfg.e3_admit_ne2
            pen = cfg.pen_e3
            if self.cand29 and cfg.e3_eligible_pen >= 0:
                admit = True
                pen = cfg.e3_eligible_pen
            if self.subgate and cfg.e3_sub_pen >= 0:
                admit = True
                pen = cfg.e3_sub_pen
            if self.midgate and cfg.e3_mid_pen >= 0:
                admit = True
                pen = cfg.e3_mid_pen
            if self.sub2gate and cfg.e3_sub2_pen >= 0:
                admit = True
                pen = cfg.e3_sub2_pen
            if ne2 == 0:
                cand, pen = (e3, 0.0) if e3 else (u, 0.0)
            elif admit:
                cand = e2 | e3
            else:
                cand, pen = e2, 0.0
            sel = cfg.switch_sel if (switched and cfg.switch_sel) else \
                (cfg.sel_eligible if (self.selgate and cfg.sel_eligible) else cfg.sel)
            if self.subgate and cfg.sel_sub:
                sel = cfg.sel_sub
            wcoef = cfg.wcoef_hard if self.hard25 else cfg.wcoef
            houses = [(b[d] & u).bit_count() for d in range(9)]
            cell = self.select(b, u, e2, cand, pen, sel, wcoef, houses)
            bit = 1 << cell
            digs = [d for d in range(9) if b[d] & bit]
            vord = cfg.switch_vord if (switched and cfg.switch_vord) else \
                (cfg.vord_eligible if (self.cand29 and cfg.vord_eligible) else cfg.vord)
            if self.subgate and cfg.vord_sub:
                vord = cfg.vord_sub
            if self.midgate and cfg.vord_mid:
                vord = cfg.vord_mid
            if self.sub2gate and cfg.vord_sub2:
                vord = cfg.vord_sub2
            if self.altgate:
                if self.subgate and cfg.alt_vord_sub: vord = cfg.alt_vord_sub
                if self.midgate and cfg.alt_vord_mid: vord = cfg.alt_vord_mid
            digs = self.order_values(b, u, solved_box, cell, digs, depth, vord, houses)
            nd = len(digs)
            for i, d in enumerate(digs):
                self.guesses += 1
                if cfg.budget > 0 and self.guesses > cfg.budget:
                    raise BudgetExceeded
                last = i + 1 == nd
                if last:
                    ok = self.assign_inplace(b, u, solved_box, cell, d)
                    if ok is None:
                        self.on_fail(cell, d)
                        for pc, pd in reversed(pending):
                            self.on_fail(pc, pd)
                        return None
                    b, u, solved_box = ok
                    pending.append((cell, d))
                    depth += 1
                    break
                child = self.assign_inplace(b, u, solved_box, cell, d)
                if child is not None:
                    out = self.search(child[0], child[1], child[2], depth + 1)
                    if out is not None:
                        return out
                self.on_fail(cell, d)
            else:
                return None

    def assign_inplace(self, b, u, solved_box, cell, d):
        bit = 1 << cell
        if not (b[d] & bit):
            return None
        if b[d] & PEER[cell] & ~u:
            return None
        b = b[:]
        solved_box = solved_box[:]
        for dd in range(9):
            if dd != d:
                b[dd] &= ~bit
        b[d] &= ~PEER[cell]
        b[d] |= bit
        u &= ~bit
        solved_box[d] |= 1 << ((cell // 27) * 3 + (cell % 9) // 3)
        return b, u, solved_box

    def select(self, b, u, e2, cand, pen, sel, wcoef, houses):
        cfg = self.cfg
        cells = []
        m = cand
        while m:
            bit = m & -m
            cells.append(bit.bit_length() - 1)
            m ^= bit
        if sel == 'first':
            return cells[0]
        best = None
        best_score = None
        scored = []
        for c in cells:
            degree = (PEER[c] & u).bit_count()
            bivp = (PEER[c] & e2).bit_count()
            is_e3 = not (e2 >> c & 1)
            if sel == 'min_deg':
                score = -degree
            elif sel == 'max_bivp':
                score = bivp * 100 + degree
            elif sel == 'deg_biv_now':
                score = f32(f32(degree * cfg.degw) + f32(bivp * cfg.bivw)
                            - (pen if pen and is_e3 else 0.0))
            elif sel == 'w_heavy':
                score = f32(f32(degree * cfg.degw) + f32(bivp * cfg.bivw)
                            + f32(15.0 * self.w[c])
                            - (pen if pen and is_e3 else 0.0))
            else:  # champ / struct_tie / eps_tie
                degw = cfg.degw_eligible if (self.scoregate and cfg.degw_eligible > -900) else cfg.degw
                wc = cfg.wcoef_eligible if (self.scoregate and cfg.wcoef_eligible > -900) else wcoef
                bw = cfg.bivw_eligible if (self.scoregate and cfg.bivw_eligible > -900) else cfg.bivw
                if self.subgate:
                    if cfg.degw_sub > -900: degw = cfg.degw_sub
                    if cfg.bivw_sub > -900: bw = cfg.bivw_sub
                    if cfg.wcoef_sub > -900: wc = cfg.wcoef_sub
                if self.midgate:
                    if cfg.degw_mid > -900: degw = cfg.degw_mid
                    if cfg.bivw_mid > -900: bw = cfg.bivw_mid
                    if cfg.wcoef_mid > -900: wc = cfg.wcoef_mid
                if self.altgate:
                    if self.subgate and cfg.alt_degw_sub > -900: degw = cfg.alt_degw_sub
                    if self.midgate and cfg.alt_degw_mid > -900: degw = cfg.alt_degw_mid
                if self.sub2gate:
                    if cfg.degw_sub2 > -900: degw = cfg.degw_sub2
                    if cfg.bivw_sub2 > -900: bw = cfg.bivw_sub2
                    if cfg.wcoef_sub2 > -900: wc = cfg.wcoef_sub2
                base = f32(f32(f32(degree * degw) + f32(wc * self.w[c]))
                           - (pen if pen and is_e3 else 0.0))
                score = f32(base + f32(bivp * bw))
                if cfg.wlit_coef and self.cand29:
                    digs_c = [d for d in range(9) if b[d] >> c & 1]
                    vals = [self.wlit[c][d] for d in digs_c]
                    agg = (sum(vals) if cfg.wlit_mode == 'sum' else
                           max(vals) if cfg.wlit_mode == 'max' else min(vals))
                    score = f32(score + f32(cfg.wlit_coef * agg))
            scored.append((score, c, degree, bivp))
            if best_score is None or score > best_score:
                best_score = score
                best = c
        if sel in ('struct_tie', 'eps_tie'):
            eps = 0.0 if sel == 'struct_tie' else cfg.eps
            near = [s for s in scored if s[0] >= best_score - eps]
            if len(near) > 1:
                def struct_key(s):
                    score, c, degree, bivp = s
                    digs = [d for d in range(9) if b[d] >> c & 1]
                    # invariante a isomorfismos: casas de sus digitos
                    # (asc), bivp (desc), grado (desc)
                    return (sum(houses[d] for d in digs), -bivp, -degree)
                near.sort(key=struct_key)
                return near[0][1]
        return best

    def order_values(self, b, u, solved_box, cell, digs, depth, vord, houses):
        if len(digs) != 2:
            if vord == 'label_desc':
                return digs[::-1]
            return digs
        d0, d1 = digs
        peer_u = PEER[cell] & u
        if vord == 'champ29':
            if self.cand29:
                return [d1, d0] if houses[d1] < houses[d0] else digs
            if self.hard25 and depth < 2:
                f0 = (solved_box[d0]).bit_count()
                f1 = (solved_box[d1]).bit_count()
                return [d1, d0] if f1 < f0 else digs
            return digs
        if vord == 'label':
            return digs
        if vord == 'label_desc':
            return [d1, d0]
        if vord == 'houses_asc':
            return [d1, d0] if houses[d1] < houses[d0] else digs
        if vord == 'houses_desc':
            return [d1, d0] if houses[d1] > houses[d0] else digs
        if vord == 'houses_freq':
            # casas asc, empate: frecuencia asc, luego etiqueta
            key = lambda d: (houses[d], (solved_box[d]).bit_count(), d)
            return sorted(digs, key=key)
        if vord == 'freq_asc':
            f0 = (solved_box[d0]).bit_count()
            f1 = (solved_box[d1]).bit_count()
            return [d1, d0] if f1 < f0 else digs
        if vord == 'freq_desc':
            f0 = (solved_box[d0]).bit_count()
            f1 = (solved_box[d1]).bit_count()
            return [d1, d0] if f1 > f0 else digs
        if vord == 'peer_desc':
            p0 = (b[d0] & peer_u).bit_count()
            p1 = (b[d1] & peer_u).bit_count()
            return [d1, d0] if p1 > p0 else digs
        if vord == 'peer_asc':
            p0 = (b[d0] & peer_u).bit_count()
            p1 = (b[d1] & peer_u).bit_count()
            return [d1, d0] if p1 < p0 else digs
        if vord.startswith('hdiff_'):
            # hdiff_<big>_<small><K>: orden houses_<big> si |diff|>=K,
            # si no houses_<small> (o label/freq)
            parts = vord.split('_')
            big, smallk = parts[1], parts[2]
            k = int(''.join(ch for ch in smallk if ch.isdigit()))
            small = ''.join(ch for ch in smallk if not ch.isdigit())
            diff = houses[d1] - houses[d0]
            mode = big if abs(diff) >= k else small
            if mode == 'asc':
                return [d1, d0] if diff < 0 else digs
            if mode == 'desc':
                return [d1, d0] if diff > 0 else digs
            if mode == 'label':
                return digs
            if mode == 'freq':
                f0 = (solved_box[d0]).bit_count()
                f1 = (solved_box[d1]).bit_count()
                return [d1, d0] if f1 < f0 else digs
            return digs
        if vord == 'lin':
            wh, wp, wb, wf = self.cfg.lin_w
            once = twice = thrice = 0
            for dd in range(9):
                thrice |= twice & b[dd]; twice |= once & b[dd]; once |= b[dd]
            e2m = u & twice & ~thrice
            def sc(d):
                return (wh*houses[d] + wp*(b[d]&peer_u).bit_count()
                        + wb*(b[d]&peer_u&e2m).bit_count()
                        + wf*(solved_box[d]).bit_count())
            return [d1, d0] if sc(d1) > sc(d0) else digs
        if vord.startswith('probe_') and ((self.cfg.probe_regime == 'sub' and not self.subgate)
                or (self.cfg.probe_regime == 'mid' and not self.midgate)
                or self.root_nu > self.cfg.probe_nu_max
                or (self.cfg.probe_alt_only and not self.altgate)
                or depth > self.cfg.probe_max_depth
                or self.guesses > self.cfg.probe_max_guesses
                or abs(houses[d1]-houses[d0]) > self.cfg.probe_hdiff_max):
            # fallback: orden campeon del regimen
            if self.subgate:
                return [d1, d0] if houses[d1] > houses[d0] else digs
            return [d1, d0] if houses[d1] < houses[d0] else digs
        if vord.startswith('probe_'):
            # probing un paso: asignar cada digito y propagar.
            # gain = celdas resueltas; elim = candidatos eliminados.
            # fallo de propagacion = ese digito es erroneo (va ultimo
            # en *_desc de gain / primero en *_asc: se codifica gain=-999)
            scores = []
            for d in digs:
                child = self.assign_inplace(b, u, solved_box, cell, d)
                if child is None:
                    scores.append(-999.0); continue
                if vord.startswith('probe1_'):
                    b2, u2 = child[0], child[1]
                    if 'gain' in vord:
                        once = twice = 0
                        for dd in range(9):
                            twice |= once & b2[dd]; once |= b2[dd]
                        scores.append(float((u2 & once & ~twice).bit_count()))
                    else:
                        before = sum((b[dd] & u).bit_count() for dd in range(9))
                        after = sum((b2[dd] & u2).bit_count() for dd in range(9))
                        scores.append(float(before - after))
                    continue
                r = self.propagate(child[0], child[1], child[2])
                if r is None:
                    scores.append(-999.0); continue
                b2, u2, _ = r
                if 'gain' in vord:
                    scores.append(float((u & ~u2).bit_count()))
                elif 'elim' in vord:
                    before = sum((b[dd] & u).bit_count() for dd in range(9))
                    after = sum((b2[dd] & u2).bit_count() for dd in range(9))
                    scores.append(float(before - after))
                elif 'e2' in vord:
                    once = twice = thrice = 0
                    for dd in range(9):
                        thrice |= twice & b2[dd]; twice |= once & b2[dd]; once |= b2[dd]
                    scores.append(float((u2 & twice & ~thrice).bit_count()))
                else:
                    scores.append(0.0)
            if vord.endswith('_desc'):
                return [d1, d0] if scores[1] > scores[0] else digs
            return [d1, d0] if scores[1] < scores[0] else digs
        if vord in ('houses_peer', 'peer_houses'):
            # score digito: casas + peers candidatos (desc = menos
            # restrictivo) o peers primero
            p0 = (b[d0] & peer_u).bit_count()
            p1 = (b[d1] & peer_u).bit_count()
            if vord == 'houses_peer':
                s0, s1 = houses[d0] + p0, houses[d1] + p1
            else:
                s0, s1 = p0 * 10 + houses[d0], p1 * 10 + houses[d1]
            return [d1, d0] if s1 > s0 else digs
        return digs


def load(path, limit=None):
    out = []
    for line in open(path):
        line = line.strip()
        if len(line) == 81 and all(c.isdigit() or c == '.' for c in line):
            out.append(line)
            if limit and len(out) >= limit:
                break
    return out


def evaluate(puzzles, cfg=None):
    tot = 0
    per = []
    for p in puzzles:
        sol, g = Solver(cfg).solve(p)
        assert sol is not None, p
        per.append(g)
        tot += g
    return tot / len(puzzles), per


def cfg31(**kw):
    """Campeon fase 31 exacto (defecto del binario)."""
    base = dict(degw_eligible=1.0, bivw_eligible=2.0, wcoef_eligible=5.0,
                elig_ne2=3, elig_nu=56, sub_nu=50, degw_sub=0.0,
                bivw_sub=2.0, vord_sub='houses_desc', e3_sub_pen=10.0)
    base.update(kw)
    return Cfg(**base)


def evaluate_restart(puzzles, stages):
    """stages: [(cfg, cap), ...] ultimo cap=-1. Solo reinicia si el
    puzzle es elegible (cand29) en la primera etapa; si no, champ.
    Guesses totales = suma de etapas abortadas + final."""
    tot=0; per=[]
    for p in puzzles:
        gtot=0
        for i,(cfg,cap) in enumerate(stages):
            cfg.budget=cap
            try:
                sol,g=Solver(cfg).solve(p)
                gtot+=g; break
            except BudgetExceeded:
                gtot+=cap+1
                if i==0 and not cfg.root_stats.get('cand29'):
                    # no elegible: resolver sin presupuesto con cfg champ
                    cfg.budget=-1
                    sol,g=Solver(cfg).solve(p); gtot=g; break
                continue
        per.append(gtot); tot+=gtot
    return tot/len(puzzles), per

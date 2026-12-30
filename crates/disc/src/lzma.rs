//! Décompression LZMA, sans en-tête : réglages fixes (lc 3, lp 0, pb 2).

struct Range<'a> { src: &'a [u8], at: usize, range: u32, code: u32 }

impl Range<'_> {
    #[inline(always)]
    fn fill(&mut self) {
        if self.range < 1 << 24 {
            self.range <<= 8;
            self.code = self.code << 8 | self.src.get(self.at).copied().unwrap_or(0) as u32;
            self.at += 1;
        }
    }
    #[inline(always)]
    fn bit(&mut self, p: &mut u16) -> usize {
        let bound = (self.range >> 11) * *p as u32;
        let b = if self.code < bound {
            self.range = bound;
            *p += (2048 - *p) >> 5;
            0
        } else {
            self.range -= bound;
            self.code -= bound;
            *p -= *p >> 5;
            1
        };
        self.fill();
        b
    }
    fn direct(&mut self, n: u32) -> usize {
        let mut v = 0;
        for _ in 0..n {
            self.range >>= 1;
            let b = self.code >= self.range;
            if b { self.code -= self.range }
            self.fill();
            v = v << 1 | b as usize;
        }
        v
    }
    fn tree(&mut self, p: &mut [u16], n: u32) -> usize {
        let mut m = 1;
        for _ in 0..n { m = m << 1 | self.bit(&mut p[m]) }
        m - (1 << n)
    }
    fn reverse(&mut self, p: &mut [u16], n: u32) -> usize {
        let (mut m, mut v) = (1, 0);
        for i in 0..n {
            let b = self.bit(&mut p[m]);
            m = m << 1 | b;
            v |= b << i;
        }
        v
    }
}

struct Length { choice: [u16; 2], low: [[u16; 8]; 4], mid: [[u16; 8]; 4], high: [u16; 256] }
impl Length {
    fn new() -> Self { Self { choice: [1024; 2], low: [[1024; 8]; 4], mid: [[1024; 8]; 4], high: [1024; 256] } }
    fn read(&mut self, r: &mut Range, pos: usize) -> usize {
        if r.bit(&mut self.choice[0]) == 0 { 2 + r.tree(&mut self.low[pos], 3) }
        else if r.bit(&mut self.choice[1]) == 0 { 10 + r.tree(&mut self.mid[pos], 3) }
        else { 18 + r.tree(&mut self.high, 8) }
    }
}

/// Remplit `out` en entier, ou rien si les données sont abîmées.
pub fn decode(src: &[u8], out: &mut [u8]) -> Option<()> {
    if src.len() < 5 { return None }
    let mut r = Range { src, at: 5, range: !0, code: u32::from_be_bytes([src[1], src[2], src[3], src[4]]) };
    let mut lit = vec![[1024u16; 0x300]; 8];
    let (mut is_match, mut rep0long) = ([[1024u16; 4]; 12], [[1024u16; 4]; 12]);
    let (mut is_rep, mut rep0, mut rep1, mut rep2) = ([1024u16; 12], [1024u16; 12], [1024u16; 12], [1024u16; 12]);
    let (mut slot, mut special, mut align) = ([[1024u16; 64]; 4], [1024u16; 128], [1024u16; 16]);
    let (mut len, mut rep_len) = (Length::new(), Length::new());
    let (mut at, mut state, mut reps) = (0, 0usize, [0usize; 4]);
    while at < out.len() {
        let pos = at & 3;
        if r.bit(&mut is_match[state][pos]) == 0 {
            let before = if at > 0 { out[at - 1] } else { 0 };
            let p = &mut lit[before as usize >> 5];
            let mut m = 1;
            if state >= 7 {
                // Après une copie, l'octet qui aurait suivi aide à deviner.
                let mut hint = *out.get(at.checked_sub(reps[0] + 1)?)? as usize;
                while m < 0x100 {
                    let h = hint >> 7 & 1;
                    hint <<= 1;
                    let b = r.bit(&mut p[(1 + h) << 8 | m]);
                    m = m << 1 | b;
                    if b != h { break }
                }
            }
            while m < 0x100 { m = m << 1 | r.bit(&mut p[m]) }
            out[at] = m as u8;
            at += 1;
            state = match state { 0..=3 => 0, 4..=9 => state - 3, _ => state - 6 };
            continue;
        }
        let n = if r.bit(&mut is_rep[state]) == 0 {
            let n = len.read(&mut r, pos);
            reps = [0, reps[0], reps[1], reps[2]];
            state = if state < 7 { 7 } else { 10 };
            let s = r.tree(&mut slot[(n - 2).min(3)], 6);
            reps[0] = if s < 4 {
                s
            } else {
                let bits = (s >> 1) as u32 - 1;
                let base = (2 | s & 1) << bits;
                if s < 14 { base + r.reverse(&mut special[base - s..], bits) } else { base + (r.direct(bits - 4) << 4) + r.reverse(&mut align, 4) }
            };
            n
        } else {
            if r.bit(&mut rep0[state]) == 0 {
                if r.bit(&mut rep0long[state][pos]) == 0 {
                    state = if state < 7 { 9 } else { 11 };
                    out[at] = *out.get(at.checked_sub(reps[0] + 1)?)?;
                    at += 1;
                    continue;
                }
            } else {
                let k = if r.bit(&mut rep1[state]) == 0 { 1 } else if r.bit(&mut rep2[state]) == 0 { 2 } else { 3 };
                reps[..=k].rotate_right(1);
            }
            state = if state < 7 { 8 } else { 11 };
            rep_len.read(&mut r, pos)
        };
        let from = at.checked_sub(reps[0].checked_add(1)?)?;
        let n = n.min(out.len() - at);
        for i in 0..n { out[at + i] = out[from + i] }
        at += n;
    }
    Some(())
}

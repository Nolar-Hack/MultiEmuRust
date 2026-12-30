//! Décompression FLAC, pour les pistes audio : 16 bits, deux voies.

struct Bits<'a> { b: &'a [u8], at: usize }
impl Bits<'_> {
    fn take(&mut self, n: usize) -> u32 {
        let mut v = 0u64;
        let (byte, skip) = (self.at / 8, self.at % 8);
        for i in 0..(skip + n).div_ceil(8) { v = v << 8 | self.b.get(byte + i).copied().unwrap_or(0) as u64 }
        self.at += n;
        let extra = (skip + n).div_ceil(8) * 8 - skip - n;
        (v >> extra & ((1u64 << n) - 1)) as u32
    }
    fn signed(&mut self, n: usize) -> i32 {
        if n == 0 { return 0 }
        ((self.take(n) << (32 - n)) as i32) >> (32 - n)
    }
    fn unary(&mut self) -> Option<u32> {
        let mut n = 0;
        while self.take(1) == 0 {
            n += 1;
            if self.at > self.b.len() * 8 { return None }
        }
        Some(n)
    }
}

/// Remplit `out`, l'octet fort de chaque échantillon d'abord.
pub fn decode(src: &[u8], out: &mut [u8]) -> Option<()> {
    let mut b = Bits { b: src, at: 0 };
    let mut done = 0;
    while done < out.len() {
        if b.take(14) != 0x3FFE { return None }
        b.take(2);
        let (size, rate, side) = (b.take(4), b.take(4), b.take(4));
        b.take(4);
        // Le numéro du bloc, écrit sur un nombre variable d'octets.
        let lead = b.take(8) as u8;
        b.take(lead.leading_ones().saturating_sub(1) as usize * 8);
        let n = match size { 1 => 192, 2..=5 => 576 << (size - 2), 6 => b.take(8) + 1, 7 => b.take(16) + 1, 8.. => 256 << (size - 8), _ => return None } as usize;
        match rate { 12 => { b.take(8); } 13 | 14 => { b.take(16); } _ => {} }
        b.take(8);
        if !matches!(side, 1 | 8..=10) || n > 1 << 16 { return None }
        let l = channel(&mut b, n, if side == 9 { 17 } else { 16 })?;
        let r = channel(&mut b, n, if side == 8 || side == 10 { 17 } else { 16 })?;
        b.at = b.at.div_ceil(8) * 8 + 16;
        for (l, r) in l.into_iter().zip(r) {
            let (l, r) = match side {
                8 => (l, l - r),
                9 => (l + r, r),
                10 => { let m = l << 1 | r & 1; ((m + r) >> 1, (m - r) >> 1) }
                _ => (l, r),
            };
            let o = out.get_mut(done..done + 4)?;
            o[..2].copy_from_slice(&(l as i16).to_be_bytes());
            o[2..].copy_from_slice(&(r as i16).to_be_bytes());
            done += 4;
        }
    }
    Some(())
}

fn channel(b: &mut Bits, n: usize, mut bits: usize) -> Option<Vec<i32>> {
    b.take(1);
    let kind = b.take(6) as usize;
    let waste = if b.take(1) != 0 { b.unary()? as usize + 1 } else { 0 };
    bits = bits.checked_sub(waste)?;
    let mut v = Vec::with_capacity(n);
    match kind {
        0 => { let s = b.signed(bits); v.resize(n, s) }
        1 => (0..n).for_each(|_| v.push(b.signed(bits))),
        8..=12 => {
            let order = kind - 8;
            (0..order.min(n)).for_each(|_| v.push(b.signed(bits)));
            static FIXED: [&[i64]; 5] = [&[], &[1], &[2, -1], &[3, -3, 1], &[4, -6, 4, -1]];
            residual(b, &mut v, n, order)?;
            predict(&mut v, FIXED[order], 0);
        }
        32.. => {
            let order = kind - 31;
            (0..order.min(n)).for_each(|_| v.push(b.signed(bits)));
            let precision = b.take(4) as usize + 1;
            let shift = b.signed(5);
            let k: Vec<i64> = (0..order).map(|_| b.signed(precision) as i64).collect();
            residual(b, &mut v, n, order)?;
            predict(&mut v, &k, shift.max(0));
        }
        _ => return None,
    }
    if waste > 0 { v.iter_mut().for_each(|s| *s <<= waste) }
    Some(v)
}

fn predict(v: &mut [i32], k: &[i64], shift: i32) {
    for i in k.len()..v.len() {
        let p: i64 = k.iter().enumerate().map(|(j, k)| k * v[i - 1 - j] as i64).sum();
        v[i] = v[i].wrapping_add((p >> shift) as i32);
    }
}

fn residual(b: &mut Bits, v: &mut Vec<i32>, n: usize, order: usize) -> Option<()> {
    let wide = match b.take(2) { 0 => 4, 1 => 5, _ => return None };
    let parts = b.take(4);
    for p in 0..1usize << parts {
        let count = (n >> parts).checked_sub(if p == 0 { order } else { 0 })?;
        let k = b.take(wide) as usize;
        if k == (1 << wide) - 1 {
            let raw = b.take(5) as usize;
            (0..count).for_each(|_| v.push(b.signed(raw)));
        } else {
            for _ in 0..count {
                let u = b.unary()? << k | b.take(k);
                v.push((u >> 1) as i32 ^ -((u & 1) as i32));
            }
        }
    }
    (v.len() == n).then_some(())
}

//! Décompression « deflate », celle des fichiers zip.

struct Bits<'a> { d: &'a [u8], at: usize, bit: u32, n: u32 }
impl Bits<'_> {
    fn need(&mut self, n: u32) {
        while self.n < n {
            self.bit |= (self.d.get(self.at).copied().unwrap_or(0) as u32) << self.n;
            self.at += 1;
            self.n += 8;
        }
    }
    fn take(&mut self, n: u32) -> u32 {
        if n == 0 { return 0 }
        self.need(n);
        let v = self.bit & ((1 << n) - 1);
        self.bit >>= n;
        self.n -= n;
        v
    }
}
struct Tree { count: [u16; 16], symbol: Vec<u16> }
impl Tree {
    fn new(len: &[u8]) -> Self {
        let mut count = [0u16; 16];
        for l in len { count[*l as usize] += 1 }
        count[0] = 0;
        let mut at = [0u16; 16];
        for i in 1..16 { at[i] = at[i - 1] + count[i - 1] }
        let mut symbol = vec![0; len.len()];
        for (s, l) in len.iter().enumerate().filter(|x| *x.1 != 0) { symbol[at[*l as usize] as usize] = s as u16; at[*l as usize] += 1 }
        Self { count, symbol }
    }
    fn read(&self, b: &mut Bits) -> Option<u32> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for n in 1..16 {
            code |= b.take(1) as i32;
            let c = self.count[n] as i32;
            if code - c < first { return self.symbol.get((index + code - first) as usize).map(|s| *s as u32) }
            index += c;
            first = (first + c) << 1;
            code <<= 1;
        }
        None
    }
}

/// Rend les données et ce qui a été lu de la source.
pub fn inflate(d: &[u8]) -> (Vec<u8>, usize) {
    let (mut b, mut out) = (Bits { d, at: 0, bit: 0, n: 0 }, vec![]);
    static BASE: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
    static FAR: [u16; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
    loop {
        if b.at > d.len() + 4 { break }
        let last = b.take(1);
        let (lit, dist) = match b.take(2) {
            0 => {
                (b.bit, b.n) = (0, 0);
                let Some(h) = d.get(b.at..b.at + 4) else { break };
                let n = h[0] as usize | (h[1] as usize) << 8;
                b.at += 4;
                out.extend_from_slice(d.get(b.at..(b.at + n).min(d.len())).unwrap_or(&[]));
                b.at += n;
                if last != 0 { break }
                continue;
            }
            1 => {
                let l: Vec<u8> = (0..288).map(|i| match i { 0..144 => 8, 144..256 => 9, 256..280 => 7, _ => 8 }).collect();
                (Tree::new(&l), Tree::new(&[5; 30]))
            }
            2 => {
                let (nl, nd, nc) = (b.take(5) as usize + 257, b.take(5) as usize + 1, b.take(4) as usize + 4);
                let mut l = [0u8; 19];
                for i in [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15].into_iter().take(nc) { l[i] = b.take(3) as u8 }
                let (t, mut len) = (Tree::new(&l), vec![]);
                while len.len() < nl + nd {
                    let Some(s) = t.read(&mut b) else { return (out, b.at) };
                    match s {
                        0..16 => len.push(s as u8),
                        16 => { let p = len.last().copied().unwrap_or(0); let n = b.take(2) + 3; (0..n).for_each(|_| len.push(p)) }
                        17 => { let n = b.take(3) + 3; (0..n).for_each(|_| len.push(0)) }
                        _ => { let n = b.take(7) + 11; (0..n).for_each(|_| len.push(0)) }
                    }
                }
                (Tree::new(&len[..nl]), Tree::new(&len[nl..nl + nd]))
            }
            _ => break,
        };
        loop {
            let Some(s) = lit.read(&mut b) else { return (out, b.at) };
            if s < 256 { out.push(s as u8); continue }
            if s == 256 { break }
            let s = s as usize - 257;
            if s >= 29 { return (out, b.at) }
            let more = if s < 8 || s == 28 { 0 } else { (s as u32 - 4) / 4 };
            let n = BASE[s] as usize + b.take(more) as usize;
            let Some(k) = dist.read(&mut b).filter(|k| *k < 30) else { return (out, b.at) };
            let far = FAR[k as usize] as usize + b.take(if k < 4 { 0 } else { k / 2 - 1 }) as usize;
            if far > out.len() { return (out, b.at) }
            for _ in 0..n { out.push(out[out.len() - far]) }
        }
        if last != 0 || b.at > d.len() + 8 { break }
    }
    (out, b.at - (b.n / 8) as usize)
}

#[test]
fn unpacks_a_fixed_block() {
    // « aaaaaaaaaa » serré par zlib, sans son enveloppe.
    assert_eq!(inflate(&[0x4B, 0x4C, 0x84, 0x01, 0x00]).0, b"aaaaaaaaaa");
}

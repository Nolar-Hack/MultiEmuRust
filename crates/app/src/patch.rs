//! Traductions et modifications de jeux : fichiers IPS, UPS et BPS, appliqués
//! en mémoire. Le jeu d'origine n'est jamais modifié.

const MAX: usize = 64 << 20;

pub fn apply(rom: &[u8], patch: &[u8]) -> Result<Vec<u8>, String> {
    let r = if patch.starts_with(b"PATCH") {
        ips(rom, patch)
    } else if patch.starts_with(b"BPS1") {
        checked(rom, patch, bps)
    } else if patch.starts_with(b"UPS1") {
        checked(rom, patch, ups)
    } else {
        return Err("format inconnu : IPS, UPS ou BPS attendu".into());
    };
    // Beaucoup de fichiers sont faits pour un jeu précédé de 512 octets de copieur.
    r.ok_or("fichier abîmé, ou prévu pour une autre version du jeu".into())
}

fn ips(rom: &[u8], p: &[u8]) -> Option<Vec<u8>> {
    let mut out = rom.to_vec();
    let mut at = 5;
    let num = |a: usize, n: usize| p.get(a..a + n).map(|b| b.iter().fold(0usize, |v, b| v << 8 | *b as usize));
    while p.get(at..at + 3)? != b"EOF" {
        let (to, len) = (num(at, 3)?, num(at + 3, 2)?);
        at += 5;
        let run = if len == 0 {
            let (n, v) = (num(at, 2)?, *p.get(at + 2)?);
            at += 3;
            vec![v; n]
        } else {
            at += len;
            p.get(at - len..at)?.to_vec()
        };
        if out.len() < to + run.len() {
            out.resize(to + run.len(), 0);
        }
        out[to..to + run.len()].copy_from_slice(&run);
    }
    // Longueur finale facultative.
    if let Some(n) = num(at + 3, 3).filter(|_| p.len() == at + 6) {
        out.truncate(n);
    }
    Some(out)
}

fn crc(d: &[u8]) -> u32 {
    let mut c = flate2::Crc::new();
    c.update(d);
    c.sum()
}

/// UPS et BPS finissent par les sommes de contrôle du jeu, du résultat et du fichier.
fn checked(rom: &[u8], p: &[u8], run: fn(&[u8], &[u8]) -> Option<Vec<u8>>) -> Option<Vec<u8>> {
    let end = p.len().checked_sub(12)?;
    let sum = |i: usize| p.get(end + i * 4..end + i * 4 + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    if crc(rom) != sum(0)? {
        return None;
    }
    let out = run(rom, &p[4..end])?;
    (crc(&out) == sum(1)?).then_some(out)
}

struct Reader<'a> { d: &'a [u8], at: usize }
impl Reader<'_> {
    fn byte(&mut self) -> Option<u8> {
        self.at += 1;
        self.d.get(self.at - 1).copied()
    }
    /// Nombre à longueur variable, propre à ces deux formats.
    fn num(&mut self) -> Option<usize> {
        let (mut v, mut shift) = (0usize, 1usize);
        loop {
            let b = self.byte()? as usize;
            v = v.checked_add((b & 0x7F).checked_mul(shift)?)?;
            if b & 0x80 != 0 {
                return Some(v);
            }
            shift = shift.checked_mul(128)?;
            v = v.checked_add(shift)?;
        }
    }
}

fn ups(rom: &[u8], p: &[u8]) -> Option<Vec<u8>> {
    let mut r = Reader { d: p, at: 0 };
    let (_, size) = (r.num()?, r.num()?);
    if size > MAX {
        return None;
    }
    let mut out = rom.to_vec();
    out.resize(size.max(rom.len()), 0);
    let mut at = 0;
    while r.at < p.len() {
        at += r.num()?;
        loop {
            let b = r.byte()?;
            if let Some(o) = out.get_mut(at) {
                *o ^= b;
            }
            at += 1;
            if b == 0 {
                break;
            }
        }
    }
    out.truncate(size);
    Some(out)
}

fn bps(rom: &[u8], p: &[u8]) -> Option<Vec<u8>> {
    let mut r = Reader { d: p, at: 0 };
    let (_, size, notes) = (r.num()?, r.num()?, r.num()?);
    if size > MAX {
        return None;
    }
    r.at += notes;
    let mut out = Vec::with_capacity(size);
    let (mut from, mut back) = (0isize, 0isize);
    let step = |v: usize| if v & 1 != 0 { -((v >> 1) as isize) } else { (v >> 1) as isize };
    while r.at < p.len() {
        let v = r.num()?;
        let len = (v >> 2) + 1;
        if out.len() + len > size {
            return None;
        }
        match v & 3 {
            0 => out.extend_from_slice(rom.get(out.len()..out.len() + len)?),
            1 => for _ in 0..len { out.push(r.byte()?) },
            2 => {
                from += step(r.num()?);
                let a = usize::try_from(from).ok()?;
                out.extend_from_slice(rom.get(a..a + len)?);
                from += len as isize;
            }
            _ => {
                back += step(r.num()?);
                for _ in 0..len {
                    // Peut relire ce qui vient d'être écrit : octet par octet.
                    out.push(*out.get(usize::try_from(back).ok()?)?);
                    back += 1;
                }
            }
        }
    }
    (out.len() == size).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_ips() {
        let p = [b"PATCH".as_slice(), &[0, 0, 1, 0, 2, 9, 8], &[0, 0, 5, 0, 0, 0, 3, 7], b"EOF"].concat();
        assert_eq!(apply(&[0; 6], &p).unwrap(), [0, 9, 8, 0, 0, 7, 7, 7]);
        assert!(apply(&[0; 6], &p[..9]).is_err() && apply(&[0; 6], b"autre").is_err());
    }

    fn sealed(head: &[u8], body: &[u8], rom: &[u8], want: &[u8]) -> Vec<u8> {
        let mut p = [head, body, &crc(rom).to_le_bytes(), &crc(want).to_le_bytes()].concat();
        let c = crc(&p);
        p.extend(c.to_le_bytes());
        p
    }

    #[test]
    fn applies_ups_and_bps() {
        let (rom, want) = ([1u8, 2, 3, 4], [1u8, 2, 7, 4]);
        // Tailles 4 et 4, sauter deux octets, 3 ^ 7, fin de suite.
        let p = sealed(b"UPS1", &[0x84, 0x84, 0x82, 4, 0], &rom, &want);
        assert_eq!(apply(&rom, &p).unwrap(), want);
        assert!(apply(&[9; 4], &p).is_err());
        // Copier deux octets, en écrire un, recopier le dernier du jeu, puis répéter le résultat.
        let want = [1u8, 2, 7, 4, 1, 2];
        let p = sealed(b"BPS1", &[0x84, 0x86, 0x80, 0x84, 0x81, 7, 0x82, 0x86, 0x87, 0x80], &rom, &want);
        assert_eq!(apply(&rom, &p).unwrap(), want);
    }
}

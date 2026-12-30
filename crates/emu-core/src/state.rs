//! Sauvegardes d'état : une seule fonction `persist` lit ou écrit selon le mode,
//! ce qui empêche les deux sens de diverger.

pub struct StateIo {
    data: Vec<u8>,
    pos: usize,
    loading: bool,
    failed: bool,
}

impl StateIo {
    pub fn save(tag: &[u8; 8], what: &mut impl Persist) -> Vec<u8> {
        // La place est prise d'un coup : d'une fois sur l'autre, la taille change peu.
        thread_local!(static LAST: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });
        let mut data = Vec::with_capacity(LAST.get() + 256);
        data.extend_from_slice(tag);
        let mut s = StateIo { data, pos: 0, loading: false, failed: false };
        what.persist(&mut s);
        let sum = checksum(&s.data);
        s.data.extend(sum.to_le_bytes());
        LAST.set(s.data.len());
        s.data
    }

    /// En cas d'erreur `what` peut être partiellement modifié : l'appelant
    /// charge dans une copie ou restaure un état connu.
    pub fn load(tag: &[u8; 8], data: &[u8], what: &mut impl Persist) -> Result<(), String> {
        if !data.starts_with(tag) {
            return Err("sauvegarde d'état d'une autre console ou d'une autre version".into());
        }
        // Un cœur fait confiance à ce qu'il relit : un état abîmé s'arrête ici.
        let intact = data.split_last_chunk::<8>().filter(|(d, sum)| checksum(d).to_le_bytes() == **sum);
        let Some((data, _)) = intact else {
            return Err("sauvegarde d'état abîmée".into());
        };
        let mut s = StateIo { data: data.to_vec(), pos: tag.len(), loading: true, failed: false };
        what.persist(&mut s);
        if s.failed || s.pos != s.data.len() {
            return Err("sauvegarde d'état abîmée".into());
        }
        Ok(())
    }

    /// Une sauvegarde d'une version plus ancienne peut s'arrêter plus tôt.
    pub fn over(&self) -> bool {
        self.loading && self.pos == self.data.len()
    }

    pub fn loading(&self) -> bool {
        self.loading
    }

    pub fn bytes(&mut self, b: &mut [u8]) {
        if !self.loading {
            self.data.extend_from_slice(b);
        } else if let Some(src) = self.data.get(self.pos..self.pos + b.len()) {
            b.copy_from_slice(src);
            self.pos += b.len();
        } else {
            self.failed = true;
        }
    }
}

/// Détecte un fichier abîmé ou tronqué. Rapide : le rembobinage l'appelle sans cesse.
fn checksum(d: &[u8]) -> u64 {
    const K: u64 = 0x9E37_79B9_7F4A_7C15;
    let mix = |h: u64, v: u64| (h ^ v).wrapping_mul(K).rotate_left(29);
    let (words, rest) = d.as_chunks::<8>();
    let h = words.iter().fold(d.len() as u64, |h, w| mix(h, u64::from_le_bytes(*w)));
    mix(rest.iter().fold(h, |h, b| mix(h, *b as u64)), K)
}

pub trait Persist {
    fn persist(&mut self, s: &mut StateIo);
    /// Toute une suite. Les grandes mémoires en octets passent d'un bloc.
    fn persist_all(all: &mut [Self], s: &mut StateIo) where Self: Sized {
        all.iter_mut().for_each(|x| x.persist(s));
    }
}

impl Persist for u8 {
    fn persist(&mut self, s: &mut StateIo) {
        s.bytes(std::slice::from_mut(self));
    }
    fn persist_all(all: &mut [Self], s: &mut StateIo) {
        s.bytes(all);
    }
}
impl Persist for u16 {
    fn persist(&mut self, s: &mut StateIo) {
        let mut b = self.to_le_bytes();
        s.bytes(&mut b);
        *self = Self::from_le_bytes(b);
    }
    fn persist_all(all: &mut [Self], s: &mut StateIo) {
        let mut b = [0; 1024];
        for part in all.chunks_mut(512) {
            let b = &mut b[..part.len() * 2];
            b.as_chunks_mut::<2>().0.iter_mut().zip(&*part).for_each(|(b, v)| *b = v.to_le_bytes());
            s.bytes(b);
            part.iter_mut().zip(b.as_chunks::<2>().0).for_each(|(v, b)| *v = Self::from_le_bytes(*b));
        }
    }
}

macro_rules! ints {
    ($($t:ty)*) => {$(
        impl Persist for $t {
            fn persist(&mut self, s: &mut StateIo) {
                let mut b = self.to_le_bytes();
                s.bytes(&mut b);
                *self = <$t>::from_le_bytes(b);
            }
        }
    )*};
}
ints!(u32 u64 u128 i8 i16 i32 i64 f32 f64);

impl Persist for usize {
    fn persist(&mut self, s: &mut StateIo) {
        let mut v = *self as u64;
        v.persist(s);
        *self = v as usize;
    }
}

impl Persist for bool {
    fn persist(&mut self, s: &mut StateIo) {
        let mut v = *self as u8;
        v.persist(s);
        *self = v != 0;
    }
}

impl<T: Persist> Persist for Box<T> {
    fn persist(&mut self, s: &mut StateIo) { (**self).persist(s) }
}
impl<T: Persist, const N: usize> Persist for [T; N] {
    fn persist(&mut self, s: &mut StateIo) {
        T::persist_all(self, s);
    }
}

/// La longueur est fixée par la construction du cœur, elle n'est pas stockée.
impl<T: Persist> Persist for Vec<T> {
    fn persist(&mut self, s: &mut StateIo) {
        T::persist_all(self, s);
    }
}

/// `persist!(Type { champ, champ })` : liste les champs à sauvegarder.
#[macro_export]
macro_rules! persist {
    ($t:ty { $($f:ident),* $(,)? }) => {
        impl $crate::Persist for $t {
            fn persist(&mut self, s: &mut $crate::StateIo) {
                $( $crate::Persist::persist(&mut self.$f, s); )*
            }
        }
    };
}

//! Un système dont on ne sait pas utiliser l'encodeur.
use crate::Packet;
pub const PRESENT: bool = false;
pub const AHEAD: usize = 0;
pub struct Video;
impl Video {
    pub fn new(_: usize, _: usize, _: f64, _: u32) -> Result<Self, String> { Err("Les clips ne marchent que sous Android et Windows.".into()) }
    pub fn feed(&mut self, _: i64, _: bool, _: &mut dyn FnMut(&mut [u8], usize, usize), _: &mut Vec<Packet>) -> Result<bool, String> { Ok(false) }
}
pub fn aac(_: &[[i16; 2]], _: u32, _: u32) -> Result<Vec<Vec<u8>>, String> { Ok(vec![]) }

/// Rien à régler ici.
pub fn settle() {}

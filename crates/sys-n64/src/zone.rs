//! Zone de mémoire où l'on écrit des instructions de l'appareil (ARM 64 bits), puis où on les exécute.

unsafe extern "C" {
    fn mmap(a: *mut u8, n: usize, prot: i32, flags: i32, fd: i32, off: i64) -> *mut u8;
    fn munmap(a: *mut u8, n: usize) -> i32;
}

pub struct Zone { pub code: *mut u32, size: usize }
// SAFETY : la zone n'appartient qu'à lui.
unsafe impl Send for Zone {}

impl Zone {
    pub fn new(size: usize) -> Option<Self> {
        // `MER_LENT` : garder l'interprète, pour comparer.
        if std::env::var_os("MER_LENT").is_some() { return None }
        // SAFETY : demande une zone neuve ; -1 en cas de refus.
        let p = unsafe { mmap(std::ptr::null_mut(), size, 7, 0x22, -1, 0) };
        (p as isize != -1).then_some(Self { code: p.cast(), size })
    }
    pub fn write(&mut self, at: usize, code: &[u32]) {
        assert!((at + code.len()) * 4 <= self.size);
        // SAFETY : dans la zone, vérifié juste au-dessus ; aucun autre fil ne l'exécute.
        // Le processeur doit ensuite relire ce code ; aucune ligne de ses caches ne fait moins de 16 octets.
        unsafe {
            std::ptr::copy_nonoverlapping(code.as_ptr(), self.code.add(at), code.len());
            let (a, b) = (self.code.add(at) as usize & !15, self.code.add(at + code.len()) as usize);
            for p in (a..b).step_by(16) { std::arch::asm!("dc cvau, {}", in(reg) p) }
            std::arch::asm!("dsb ish");
            for p in (a..b).step_by(16) { std::arch::asm!("ic ivau, {}", in(reg) p) }
            std::arch::asm!("dsb ish", "isb");
        }
    }
    /// Fait mener le saut écrit en `at` vers `to`.
    pub fn link(&mut self, at: usize, to: usize) { self.write(at, &[0x1400_0000 | (to as i64 - at as i64) as u32 & 0x3FF_FFFF]) }
}
impl Drop for Zone {
    // SAFETY : la zone réservée par `new`.
    fn drop(&mut self) { unsafe { munmap(self.code.cast(), self.size); } }
}

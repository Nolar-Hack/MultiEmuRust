//! Décalage de l'heure locale, que la bibliothèque standard ne donne pas.

#[cfg(unix)]
use std::ffi::{c_char, c_int, c_long};

/// Secondes à ajouter au temps universel.
#[cfg(windows)]
fn offset() -> i64 {
    // TIME_ZONE_INFORMATION : biais en minutes aux rangs 0 (général), 21 (hiver) et 42 (été).
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetTimeZoneInformation(info: *mut [i32; 43]) -> u32;
    }
    let mut z = [0; 43];
    let season = unsafe { GetTimeZoneInformation(&mut z) };
    let extra = match season { 1 => z[21], 2 => z[42], u32::MAX => return 0, _ => 0 };
    -(z[0] + extra) as i64 * 60
}
#[cfg(unix)]
fn offset() -> i64 {
    #[repr(C)]
    struct Tm { fields: [c_int; 9], offset: c_long, zone: *const c_char }
    unsafe extern "C" {
        fn time(t: *mut c_long) -> c_long;
        fn localtime_r(t: *const c_long, out: *mut Tm) -> *mut Tm;
    }
    let mut tm = Tm { fields: [0; 9], offset: 0, zone: std::ptr::null() };
    unsafe {
        let now = time(std::ptr::null_mut());
        localtime_r(&now, &mut tm);
    }
    tm.offset as i64
}

/// Heure locale, « 14:05 ».
pub fn now() -> String {
    static OFFSET: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    let t = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs() as i64) + OFFSET.get_or_init(offset);
    format!("{:02}:{:02}", t.div_euclid(3600) % 24, t.div_euclid(60) % 60)
}

/// Met à l'heure les horloges des cartouches.
pub fn set() {
    emu_core::clock::set_utc_offset(offset());
}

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

fn local() -> i64 {
    static OFFSET: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs() as i64) + OFFSET.get_or_init(offset)
}

/// Heure locale, « 14:05 ».
pub fn now() -> String {
    let t = local();
    format!("{:02}:{:02}", t.div_euclid(3600) % 24, t.div_euclid(60) % 60)
}

/// Un fichier à ranger sous le nom du jeu et le moment : « Zelda 2026-12-31 14h05m09.png ». Jamais deux fois le même.
pub fn dated(dir: &std::path::Path, name: &str, kind: &str) -> std::path::PathBuf {
    let (d, t) = (today(), local());
    let when = format!("{}-{:02}-{:02} {:02}h{:02}m{:02}", d / 10000, d / 100 % 100, d % 100, t.div_euclid(3600) % 24, t.div_euclid(60) % 60, t.rem_euclid(60));
    (1..).map(|n| dir.join(if n == 1 { format!("{name} {when}.{kind}") } else { format!("{name} {when} ({n}).{kind}") })).find(|p| !p.exists()).unwrap_or_default()
}

/// Le jour d'ici, écrit 20261231.
pub fn today() -> u32 { day(local().div_euclid(86400)) }
/// `n` : jours depuis le 1er janvier 1970. L'année commence en mars : le jour en plus de février vient à la fin.
fn day(n: i64) -> u32 {
    let n = n + 719468;
    let era = n.div_euclid(146097);
    let doe = n.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    ((yoe + era * 400 + (m <= 2) as i64) * 10000 + m * 100 + d) as u32
}
#[test]
fn days_have_their_date() {
    assert_eq!([0, 59, 11016, 20818, 20819].map(day), [19700101, 19700301, 20000229, 20261231, 20270101]);
}

/// Met à l'heure les horloges des cartouches.
pub fn set() {
    emu_core::clock::set_utc_offset(offset());
}

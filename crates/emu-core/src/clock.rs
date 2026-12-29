//! L'heure qu'il est, pour les cartouches à horloge.

use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static OFFSET: AtomicI64 = AtomicI64::new(0);

/// Avance de l'heure locale sur le temps universel, en secondes : l'application la connaît, pas nous.
pub fn set_utc_offset(seconds: i64) {
    OFFSET.store(seconds, Ordering::Relaxed);
}

/// Secondes écoulées depuis le 1er janvier 1970, à l'heure locale.
pub fn local_seconds() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64) + OFFSET.load(Ordering::Relaxed)
}

/// Année, mois, jour, à partir du nombre de jours depuis 1970.
pub fn date(days: i64) -> [i64; 3] {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let d = z.rem_euclid(146_097);
    let y = (d - d / 1460 + d / 36_524 - d / 146_096) / 365;
    let d = d - (365 * y + y / 4 - y / 100);
    let m = (5 * d + 2) / 153;
    let month = if m < 10 { m + 3 } else { m - 9 };
    [y + era * 400 + (month <= 2) as i64, month, d - (153 * m + 2) / 5 + 1]
}

/// L'inverse de `date`.
pub fn days(year: i64, month: i64, day: i64) -> i64 {
    let y = year - (month <= 2) as i64;
    let era = y.div_euclid(400);
    let y = y.rem_euclid(400);
    let d = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    era * 146_097 + y * 365 + y / 4 - y / 100 + d - 719_468
}

#[test]
fn calendar() {
    assert_eq!(date(0), [1970, 1, 1]);
    assert_eq!(date(11_016), [2000, 2, 29]);
    assert!((-100_000..100_000).step_by(37).all(|d| { let [y, m, j] = date(d); days(y, m, j) == d }));
}

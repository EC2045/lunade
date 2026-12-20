//! 東暦標準時 (WST-TIME) の計算。https://toreki.kgar.f5.si/WST-TIME/ の index.html と同じ規則。
//!
//! - 1日 = 29時 / 1時 = 145分 / 1分 = 145秒 (= 609,725 東暦秒)
//! - 東暦1日 = 現実の 91,862 秒 (25時間31分2秒)
//! - 基準: 2026-04-19T13:00:00+09:00 (= 04:00:00 UTC) が 東暦2045年1月1日 00:00:00 (天)
//! - 1年 = 15か月 (1月31日・3月33日・6月34日・10月19日・他は35日)、1週 = 7日
//!
//! 時刻は整数だけで計算する (no_std で浮動小数の三角関数が無いため、文字盤は main 側で近似する)。

pub const HOURS: i64 = 29;
pub const MINUTES: i64 = 145;
pub const SECONDS: i64 = 145;
const EAST_SEC_PER_DAY: i64 = HOURS * MINUTES * SECONDS; // 609725
const REAL_SEC_PER_EAST_DAY: i64 = 25 * 3600 + 31 * 60 + 2; // 91862
pub const BASE_YEAR: i32 = 2045;

/// 曜日 (天 知 人 和 駿 律 水) の東暦日本語読み。
/// WST-TIME の英語表記 (Ten Chi Jin Wa Shun Ritsu Sui) に合わせた。
pub const WEEKDAYS: [&str; 7] = ["てん", "ち", "じん", "わ", "シゅん", "りつ", "すい"];

/// 西暦の年月日 → 1970-01-01 からの日数 (Howard Hinnant の civil 変換)
pub const fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = (if y >= 0 { y } else { y - 399 }) / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// 西暦の日時 (UTC) → UNIX 秒
pub const fn unix_from_ymdhms(y: i64, mo: i64, d: i64, h: i64, mi: i64, s: i64) -> i64 {
    days_from_civil(y, mo, d) * 86400 + h * 3600 + mi * 60 + s
}

const BASE_UNIX: i64 = unix_from_ymdhms(2026, 4, 19, 4, 0, 0);

pub fn days_in_month(month: u32) -> u32 {
    match month {
        1 => 31,
        3 => 33,
        6 => 34,
        10 => 19,
        _ => 35,
    }
}

pub fn days_in_year() -> u32 {
    (1..=15).map(days_in_month).sum()
}

/// 東暦2045年1月1日からの通算日数
pub fn total_days(year: i32, month: u32, day: u32) -> i64 {
    let mut t = (year - BASE_YEAR) as i64 * days_in_year() as i64;
    for m in 1..month {
        t += days_in_month(m) as i64;
    }
    t + day as i64 - 1
}

pub fn weekday(year: i32, month: u32, day: u32) -> usize {
    total_days(year, month, day).rem_euclid(7) as usize
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct East {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    /// 東暦1秒のうちの端数 (0..1000)
    pub milli: u32,
    pub wday: usize,
}

/// 通算日数 → (年, 月, 日)
fn ymd_from_total(mut t: i64) -> (i32, u32, u32) {
    let dy = days_in_year() as i64;
    let year = BASE_YEAR + t.div_euclid(dy) as i32;
    t = t.rem_euclid(dy);
    let mut month = 1;
    while t >= days_in_month(month) as i64 {
        t -= days_in_month(month) as i64;
        month += 1;
    }
    (year, month, t as u32 + 1)
}

/// UNIX ミリ秒 → 東暦の日時。`tz` は WST の時差 (時間単位、WST-4 .. WST+5 など)
pub fn from_unix_ms(unix_ms: i64, tz: i64) -> East {
    // 東暦ミリ秒 (東暦 1 秒 = 1000)
    let e_ms = (unix_ms - BASE_UNIX * 1000) * EAST_SEC_PER_DAY / REAL_SEC_PER_EAST_DAY;
    let day_ms = EAST_SEC_PER_DAY * 1000;
    let mut days = e_ms.div_euclid(day_ms);
    let rem_ms = e_ms.rem_euclid(day_ms);
    let rem_s = rem_ms / 1000;
    let milli = (rem_ms % 1000) as u32;
    let mut hour = rem_s / (MINUTES * SECONDS) + tz;
    let minute = (rem_s / SECONDS) % MINUTES;
    let second = rem_s % SECONDS;
    days += hour.div_euclid(HOURS); // 時差で日付が跨ぐ
    hour = hour.rem_euclid(HOURS);
    let (year, month, day) = ymd_from_total(days);
    East {
        year,
        month,
        day,
        hour: hour as u32,
        minute: minute as u32,
        second: second as u32,
        milli,
        wday: days.rem_euclid(7) as usize,
    }
}

/// 1日の経過割合 (時計の針の角度用) を返す: (時針, 分針, 秒針) の 0..360 度 × 100
pub fn hand_angles_centi(e: &East) -> (i64, i64, i64) {
    let sec_in_hour = e.minute as i64 * SECONDS + e.second as i64; // 0..21025
    let hour = (e.hour as i64 * MINUTES * SECONDS + sec_in_hour) * 36000 / (HOURS * MINUTES * SECONDS);
    let minute = (e.minute as i64 * SECONDS + e.second as i64) * 36000 / (MINUTES * SECONDS);
    let second = (e.second as i64 * 1000 + e.milli as i64) * 36000 / (SECONDS * 1000);
    (hour, minute, second)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_instant() {
        let e = from_unix_ms(BASE_UNIX * 1000, 0);
        assert_eq!((e.year, e.month, e.day, e.hour, e.minute, e.second), (2045, 1, 1, 0, 0, 0));
        assert_eq!(e.wday, 0);
    }

    #[test]
    fn one_real_day_is_whole_east_days() {
        // 現実の 91862 秒後は東暦 1 日後の 00:00:00
        let e = from_unix_ms((BASE_UNIX + 91862) * 1000, 0);
        assert_eq!((e.day, e.hour, e.minute, e.second), (2, 0, 0, 0));
        assert_eq!(e.wday, 1);
    }

    #[test]
    fn timezone_carries_day() {
        let a = from_unix_ms(BASE_UNIX * 1000, -1);
        assert_eq!((a.year, a.month, a.day, a.hour), (2044, 15, 35, 28));
        let b = from_unix_ms((BASE_UNIX + 91862 - 1) * 1000, 1);
        assert_eq!((b.day, b.hour), (2, 0));
    }

    #[test]
    fn year_length() {
        assert_eq!(days_in_year(), 502);
        let e = from_unix_ms((BASE_UNIX + 91862 * 502) * 1000, 0);
        assert_eq!((e.year, e.month, e.day), (2046, 1, 1));
    }
}

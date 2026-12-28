//! UTC as milliseconds since 1970.

use std::time::{SystemTime, UNIX_EPOCH};

pub type Ms = i64;
const DAY_MS: Ms = 86_400_000;

/// By the clock of this PC.
pub fn now() -> Ms {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as Ms)
}

/// Year, month and day.
pub fn date(at: Ms) -> (i64, u32, u32) {
    // Counted in years that start on 1 March, so that the leap day comes last.
    let days = at.div_euclid(DAY_MS) + 719_468;
    let era = days.div_euclid(146_097);
    let day = days.rem_euclid(146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let d = (day - (153 * month + 2) / 5 + 1) as u32;
    let m = if month < 10 { month + 3 } else { month - 9 } as u32;
    (era * 400 + year + i64::from(m <= 2), m, d)
}

/// The start of this day. None if there is no such day.
pub fn from_date(year: i64, month: u32, day: u32) -> Option<Ms> {
    let y = if month <= 2 { year - 1 } else { year };
    let m = (month as i64 + 9) % 12;
    let days = 365 * y + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (153 * m + 2) / 5 + day as i64 - 1 - 719_468;
    let at = days * DAY_MS;
    (date(at) == (year, month, day)).then_some(at)
}

/// Hours, minutes and seconds.
pub fn clock(at: Ms) -> (u32, u32, u32) {
    let s = (at.rem_euclid(DAY_MS) / 1000) as u32;
    (s / 3600, s / 60 % 60, s % 60)
}

/// "14:05:30"
pub fn hms(at: Ms) -> String {
    let (h, m, s) = clock(at);
    format!("{h:02}:{m:02}:{s:02}")
}

/// "2026-12-28"
pub fn ymd(at: Ms) -> String {
    let (y, m, d) = date(at);
    format!("{y}-{m:02}-{d:02}")
}

/// Reads "20261228" or "261228" and "140530" or "1405".
pub fn parse(day: &str, clock: &str) -> Option<Ms> {
    let number = |s: &str| s.bytes().all(|b| b.is_ascii_digit()).then(|| s.parse::<i64>().ok())?;
    let day = match day.len() {
        8 => number(day)?,
        6 => 20_000_000 + number(day)?,
        _ => return None,
    };
    let clock = match clock.len() {
        6 => number(clock)?,
        4 => number(clock)? * 100,
        _ => return None,
    };
    let (h, m, s) = (clock / 10_000, clock / 100 % 100, clock % 100);
    let start = from_date(day / 10_000, (day / 100 % 100) as u32, (day % 100) as u32)?;
    (h < 24 && m < 60 && s < 60).then_some(start + (h * 3600 + m * 60 + s) * 1000)
}

/// "2026-12-28 14:05", or with seconds.
pub fn moment(at: Ms, seconds: bool) -> String {
    let time = hms(at);
    format!("{} {}", ymd(at), if seconds { &time } else { &time[..5] })
}

/// Reads what [`moment`] writes, and also only a day: then it is the start of that day.
pub fn read_moment(text: &str) -> Option<Ms> {
    let (day, time) = text.trim().split_once([' ', 'T']).unwrap_or((text.trim(), "00:00"));
    let time: Vec<&str> = time.trim().trim_end_matches('Z').split(':').collect();
    let two = |t: &&str| t.len() == 2;
    let day: Vec<&str> = day.split('-').collect();
    if !matches!(time.len(), 2 | 3) || !time.iter().all(two) || day.len() != 3 || day[0].len() != 4 || !day[1..].iter().all(two) {
        return None;
    }
    parse(&day.concat(), &time.concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(date(0), (1970, 1, 1));
        assert_eq!(from_date(2000, 2, 29), Some(951_782_400_000));
        assert_eq!((from_date(2026, 2, 29), from_date(2026, 13, 1), from_date(2026, 0, 1)), (None, None, None));
        for day in 0..60_000 {
            let at = day * DAY_MS;
            let (y, m, d) = date(at);
            assert_eq!(from_date(y, m, d), Some(at));
        }
        let at = parse("210703", "133430").unwrap();
        assert_eq!((ymd(at), hms(at)), ("2021-07-03".into(), "13:34:30".into()));
        assert_eq!(parse("20210703", "1334"), Some(at - 30_000));
        assert_eq!((moment(at, true), moment(at, false)), ("2021-07-03 13:34:30".into(), "2021-07-03 13:34".into()));
        assert_eq!((read_moment("2021-07-03 13:34:30"), read_moment("2021-07-03T13:34:30Z"), read_moment(" 2021-07-03 ")), (Some(at), Some(at), from_date(2021, 7, 3)));
        for wrong in ["", "2021-07-03 25:00", "2021-02-30", "21-07-03", "2021-07-03 1:00", "2021-07-03 13", "20210-7-03"] {
            assert_eq!(read_moment(wrong), None, "{wrong}");
        }
        assert_eq!((parse("210703", "243430"), parse("21o703", "133430"), parse("+10703", "133430")), (None, None, None));
    }
}

//! The calendar and the clock on the wall: what plugins do at a time of day goes by it, and when bans
//! and ranks end. (Nothing in the simulation does: that counts ticks.)

use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const DAY: i64 = 86_400;

/// Milliseconds since 1970 where the game counts them, in a test of a plugin (`crate::playtest`): it
/// goes as fast as it can, and says itself what time it is.
static COUNTED: AtomicI64 = AtomicI64::new(REAL);
const REAL: i64 = i64::MIN;

/// The same, whatever the game counts.
pub fn of_the_system() -> Duration {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default()
}

/// Since 1970.
pub fn now() -> Duration {
    if let Some(t) = crate::journal::wall() {
        return t;
    }
    match COUNTED.load(Ordering::Relaxed) {
        REAL => SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default(),
        ms => Duration::from_millis(ms.max(0) as u64),
    }
}

/// Seconds since 1970.
pub fn secs() -> i64 {
    now().as_secs() as i64
}

/// From now on time passes with [`pass`] alone. It is `ms` after 1970, or what it really is.
pub fn count(ms: Option<i64>) {
    COUNTED.store(ms.unwrap_or_else(|| now().as_millis() as i64), Ordering::Relaxed);
}

/// So many milliseconds went by where the game counts them.
pub fn pass(ms: i64) {
    if COUNTED.load(Ordering::Relaxed) != REAL {
        COUNTED.fetch_add(ms, Ordering::Relaxed);
    }
}

/// How many seconds the clocks here are ahead of UTC at a moment (seconds since 1970), summer time
/// counted in.
pub fn ahead(moment: i64) -> i64 {
    let (y, m, d, h, mi, s) = system(moment).unwrap_or_default();
    if m == 0 { 0 } else { days_from_civil(y, m, d) * DAY + h * 3600 + mi * 60 + s - moment }
}

/// What the system makes of a moment: year, month, day, hour, minute, second.
#[cfg(unix)]
fn system(moment: i64) -> Option<(i64, i64, i64, i64, i64, i64)> {
    // SAFETY: a `tm` may be all zeroes, and both places are ours. (The system reads TZ here; Flint sets
    // no environment variables while it runs.)
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        (!libc::localtime_r(&(moment as libc::time_t), &mut tm).is_null()).then_some(tm)?
    };
    Some((tm.tm_year as i64 + 1900, tm.tm_mon as i64 + 1, tm.tm_mday as i64, tm.tm_hour as i64, tm.tm_min as i64, tm.tm_sec.min(59) as i64))
}

#[cfg(windows)]
fn system(moment: i64) -> Option<(i64, i64, i64, i64, i64, i64)> {
    unsafe extern "C" {
        // (`struct tm` is nine ints here: second, minute, hour, day, month, year, and three we leave.)
        #[link_name = "_localtime64_s"]
        fn localtime(to: *mut [i32; 9], moment: *const i64) -> i32;
    }
    let mut tm = [0; 9];
    // SAFETY: both places are ours and as big as they have to be.
    if unsafe { localtime(&mut tm, &moment) } != 0 {
        return None;
    }
    let [s, mi, h, d, m, y, ..] = tm.map(i64::from);
    Some((y + 1900, m + 1, d, h, mi, s.min(59)))
}

/// Year, month and day of so many days after 1970-01-01 (Howard Hinnant's civil_from_days).
pub fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as i64, m, doy - (153 * mp + 2) / 5 + 1)
}

/// Howard Hinnant's days_from_civil.
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}

/// How far a clock is ahead of UTC at a moment, in seconds: [`ahead`], or another in a test.
pub type Zone<'a> = &'a dyn Fn(i64) -> i64;

/// The moment at which the clocks show so many minutes since 1970-01-01 00:00. Of a time that comes
/// twice the first; one that is left out is as much later as the clocks are put forward.
fn moment(zone: Zone, minutes: i64) -> i64 {
    let shown = minutes * 60;
    // (Zones change by less than a day, and never twice in two.)
    let (before, after) = (shown - zone(shown - DAY), shown - zone(shown + DAY));
    if before + zone(before) == shown || after + zone(after) != shown { before } else { after }
}

/// A time that comes again and again, or once, as plugins and owners write it.
#[derive(Clone, Debug, PartialEq)]
pub enum When {
    /// On these days of the week (bit 0: Monday), at an hour (None: at every one) and a minute.
    Weekly { days: u8, hour: Option<u8>, minute: u8 },
    /// So many minutes after 1970-01-01 00:00 by the clocks here.
    Once(i64),
}

const EVERY_DAY: u8 = 0x7f;
const DAYS: [&str; 7] = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];

/// A day of the week by its name or the beginning of it, at least two letters of it.
pub fn weekday(name: &str) -> Option<u8> {
    let name = name.to_ascii_lowercase();
    if name.len() < 2 { None } else { DAYS.iter().position(|d| d.starts_with(&name)).map(|i| i as u8) }
}

impl When {
    /// `20:00`, `8 pm`, `sat 20:00`, `mon-fri 17:00`, `*:30`, `2027-01-01 00:00`.
    pub fn read(text: &str) -> Result<When, String> {
        let no = || format!("\"{text}\" is no time: write \"20:00\", \"sat 20:00\", \"mon-fri 17:00\", \"*:30\" or \"2027-01-01 00:00\"");
        let words: Vec<String> = text.split_whitespace().map(str::to_ascii_lowercase).collect();
        // ("8 pm" is one word, and so is "mon, wed".)
        let mut all = words.concat();
        let half = ["am", "pm"].into_iter().find(|h| all.ends_with(h));
        if half.is_some() {
            all.truncate(all.len() - 2);
        }
        // The time is what is left of digits, `:` and `*` at the end, after a day of the week or a date.
        let (days, time) = match words.iter().position(|w| w.starts_with(|c: char| c.is_ascii_digit()) && w.matches('-').count() == 2) {
            Some(0) if words.len() > 1 => (Some(words[0].clone()), all[words[0].len()..].to_string()),
            Some(_) => return Err(no()),
            None => {
                let at = all.rfind(|c: char| !c.is_ascii_digit() && c != ':' && c != '*').map_or(0, |i| i + 1);
                if !all.is_char_boundary(at) {
                    return Err(no());
                }
                (Some(all[..at].to_string()).filter(|d| !d.is_empty()), all[at..].to_string())
            }
        };
        let (hour, minute) = time.split_once(':').unwrap_or((&time, if half.is_some() { "00" } else { "" }));
        let number = |s: &str, most: u8| if s.is_empty() || s.len() > 2 { None } else { s.parse::<u8>().ok().filter(|n| *n <= most) };
        let minute = Some(minute).filter(|m| m.len() == 2).and_then(|m| number(m, 59)).ok_or_else(no)?;
        let hour = match (hour, half) {
            ("*", None) => None,
            (h, None) => Some(number(h, 23).ok_or_else(no)?),
            (h, Some(half)) => Some(number(h, 12).filter(|h| *h > 0).ok_or_else(no)? % 12 + if half == "pm" { 12 } else { 0 }),
        };
        let Some(days) = days else { return Ok(When::Weekly { days: EVERY_DAY, hour, minute }) };
        if days.starts_with(|c: char| c.is_ascii_digit()) {
            let part: Vec<i64> = days.split('-').filter_map(|p| p.parse().ok()).collect();
            let (&[y, m, d], Some(hour)) = (&part[..], hour) else { return Err(no()) };
            let day = days_from_civil(y, m, d);
            if !(1970..=9999).contains(&y) || !(1..=12).contains(&m) || civil_from_days(day) != (y, m, d) {
                return Err(format!("\"{text}\": there is no such day"));
            }
            return Ok(When::Once((day * 24 + hour as i64) * 60 + minute as i64));
        }
        let mut set = 0u8;
        for part in days.split(',') {
            let (from, to) = part.split_once('-').unwrap_or((part, part));
            let (from, to) = (weekday(from).ok_or_else(no)?, weekday(to).ok_or_else(no)?);
            // (`sat-mon` goes on after Sunday.)
            (0..=(to + 7 - from) % 7).for_each(|i| set |= 1 << ((from + i) % 7));
        }
        Ok(When::Weekly { days: set, hour, minute })
    }

    /// The next time it is that, later than `after` (seconds since 1970).
    pub fn next(&self, after: i64, zone: Zone) -> Option<i64> {
        match *self {
            When::Once(minutes) => Some(moment(zone, minutes)).filter(|m| *m > after),
            When::Weekly { days, hour: Some(hour), minute } => {
                let today = (after + zone(after)).div_euclid(DAY);
                // (From yesterday on: a time that was left out may still come.)
                (today - 1..=today + 8)
                    .filter(|d| days & 1 << weekday_of(*d) != 0)
                    .map(|d| moment(zone, (d * 24 + hour as i64) * 60 + minute as i64))
                    .find(|m| *m > after)
            }
            When::Weekly { days, hour: None, minute } => {
                let mut at = after.div_euclid(60) * 60 + 60;
                for _ in 0..200 {
                    // (By the minute the clocks show, as some are half an hour ahead.)
                    let shown = |at: i64| (at + zone(at)).div_euclid(60).rem_euclid(60);
                    at += (minute as i64 - shown(at)).rem_euclid(60) * 60;
                    if shown(at) == minute as i64 && days & 1 << weekday_of((at + zone(at)).div_euclid(DAY)) != 0 {
                        return Some(at);
                    }
                    at += 60;
                }
                None
            }
        }
    }
}

/// 0 for Monday to 6 for Sunday, of so many days after 1970-01-01 (a Thursday).
pub fn weekday_of(days: i64) -> u8 {
    (days + 3).rem_euclid(7) as u8
}

/// A list of times, as plugins and owners write them.
pub fn read(times: &[String]) -> Result<Vec<When>, String> {
    match times.len() {
        0 => Err("no time is given".into()),
        1..=256 => times.iter().map(|t| When::read(t)).collect(),
        n => Err(format!("{n} times are more than 256")),
    }
}

/// When one of them comes next, later than `after`.
pub fn next(times: &[When], after: i64) -> Option<i64> {
    times.iter().filter_map(|t| t.next(after, &ahead)).min()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Berlin's clocks in 2026: an hour ahead, two from 29 March 01:00 to 25 October 01:00 UTC.
    fn berlin(at: i64) -> i64 {
        let day = |m, d| days_from_civil(2026, m, d) * DAY + 3600;
        if (day(3, 29)..day(10, 25)).contains(&at) { 7200 } else { 3600 }
    }

    fn utc(y: i64, m: i64, d: i64, h: i64, mi: i64) -> i64 {
        days_from_civil(y, m, d) * DAY + h * 3600 + mi * 60
    }

    /// The next times of one, by Berlin's clocks and as UTC says them.
    fn nexts(text: &str, mut after: i64, n: usize) -> Vec<String> {
        let when = When::read(text).unwrap();
        let mut all = Vec::new();
        while let Some(at) = when.next(after, &berlin).filter(|_| all.len() < n) {
            let (_, m, d) = civil_from_days(at.div_euclid(DAY));
            all.push(format!("{m}-{d} {:02}:{:02}", at.rem_euclid(DAY) / 3600, at / 60 % 60));
            after = at;
        }
        all
    }

    #[test]
    fn times_are_read_as_people_write_them() {
        let weekly = |days, hour, minute| Ok(When::Weekly { days, hour, minute });
        assert_eq!(When::read("20:00"), weekly(127, Some(20), 0));
        assert_eq!(When::read(" 6:05 "), weekly(127, Some(6), 5));
        assert_eq!(When::read("8 pm"), weekly(127, Some(20), 0));
        assert_eq!(When::read("12:30am"), weekly(127, Some(0), 30));
        assert_eq!(When::read("12 PM"), weekly(127, Some(12), 0));
        assert_eq!(When::read("*:15"), weekly(127, None, 15));
        assert_eq!(When::read("Sat 20:00"), weekly(32, Some(20), 0));
        assert_eq!(When::read("mon, wed,friday 6:30"), weekly(0b10101, Some(6), 30));
        assert_eq!(When::read("mon-fri 5pm"), weekly(0b11111, Some(17), 0));
        assert_eq!(When::read("sat-mon *:00"), weekly(0b1100001, None, 0));
        assert_eq!(When::read("2027-01-01 00:00"), Ok(When::Once(utc(2027, 1, 1, 0, 0) / 60)));
        assert_eq!(When::read("2028-02-29 9 am"), Ok(When::Once(utc(2028, 2, 29, 9, 0) / 60)));
        for wrong in [
            "",
            "20",
            "24:00",
            "20:60",
            "20:5",
            "8:00:00",
            "13 pm",
            "0 am",
            "*:00 pm",
            "noon",
            "someday 20:00",
            "s 20:00",
            "2027-02-29 00:00",
            "2027-01-01",
            "2027-01-01 *:00",
            "20:00 sat",
            "mon- 20:00",
            "ä 20:00",
            "20:00ä",
            "-1:00",
            "+8:00",
        ] {
            assert!(When::read(wrong).is_err(), "{wrong}: {:?}", When::read(wrong));
        }
    }

    #[test]
    fn the_next_time_comes_by_the_clock_on_the_wall() {
        // (A Friday, 10:00 in Berlin.)
        let from = utc(2026, 12, 25, 9, 0);
        assert_eq!(nexts("10:00", from, 2), ["12-26 09:00", "12-27 09:00"], "later than now");
        assert_eq!(nexts("10:01", from, 1), ["12-25 09:01"]);
        assert_eq!(nexts("fri 10:00", from, 2), ["1-1 09:00", "1-8 09:00"]);
        assert_eq!(nexts("sat,sun 00:30", from, 3), ["12-25 23:30", "12-26 23:30", "1-1 23:30"]);
        assert_eq!(nexts("*:30", from, 3), ["12-25 09:30", "12-25 10:30", "12-25 11:30"]);
        assert_eq!(nexts("sun *:00", from, 2), ["12-26 23:00", "12-27 00:00"]);
        assert_eq!(nexts("2026-12-31 23:59", from, 2), ["12-31 22:59"]);
        assert!(nexts("2026-12-24 18:00", from, 1).is_empty());
    }

    #[test]
    fn clocks_that_are_put_forward_and_back_leave_nothing_out() {
        // The night of 29 March has no 02:30: it comes at 03:30, once.
        let spring = utc(2026, 3, 27, 12, 0);
        assert_eq!(nexts("2:30", spring, 3), ["3-28 01:30", "3-29 01:30", "3-30 00:30"]);
        assert_eq!(nexts("2026-03-29 02:30", spring, 2), ["3-29 01:30"]);
        assert_eq!(nexts("*:30", utc(2026, 3, 29, 0, 0), 3), ["3-29 00:30", "3-29 01:30", "3-29 02:30"]);
        // The night of 25 October has it twice: what is said for that hour comes the first time.
        let autumn = utc(2026, 10, 24, 12, 0);
        assert_eq!(nexts("2:30", autumn, 2), ["10-25 00:30", "10-26 01:30"]);
        assert_eq!(nexts("*:30", utc(2026, 10, 25, 0, 0), 3), ["10-25 00:30", "10-25 01:30", "10-25 02:30"]);
        assert_eq!(nexts("sat 20:00", autumn, 2), ["10-24 18:00", "10-31 19:00"]);
    }

    /// Days there and back, and what the system says is less than a day off.
    #[test]
    fn the_calendar_is_right() {
        for day in (-200_000..200_000).step_by(97) {
            let (y, m, d) = civil_from_days(day);
            assert_eq!(days_from_civil(y, m, d), day);
        }
        assert_eq!((civil_from_days(0), weekday_of(0)), ((1970, 1, 1), 3));
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64;
        assert!(ahead(now).abs() < DAY && ahead(now) % 60 == 0);
    }
}

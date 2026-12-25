//! Vanilla's `ServerWatchdog` (max-tick-time): when the game task has been stuck in one step
//! for longer than the limit, the server is considered crashed. It writes a crash report and
//! exits, so that whatever supervises it can start it again.

use crate::game::Control;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// How long the step the game is in has run past the limit, if it has (all in milliseconds).
fn overdue(busy_since: u64, now: u64, max: u64) -> Option<u64> {
    (busy_since != 0 && now.saturating_sub(busy_since) > max).then(|| now - busy_since)
}

/// Starts the watchdog thread; `max_tick_time` of 0 or less turns it off, as in vanilla.
pub fn start(control: Arc<Control>, max_tick_time: i64, online: Arc<AtomicUsize>) {
    if max_tick_time <= 0 {
        return;
    }
    let max = max_tick_time as u64;
    let spawned = std::thread::Builder::new().name("Server Watchdog".into()).spawn(move || loop {
        let busy = control.busy_since.load(Ordering::Relaxed);
        let now = Control::now_millis();
        if let Some(took) = overdue(busy, now, max) {
            let tick = control.tick_millis.load(Ordering::Relaxed);
            let line = format!("A single server tick took {:.2} seconds (should be max {:.2})", took as f32 / 1000.0, tick as f32 / 1000.0);
            log::error!("{line}");
            log::error!("Considering it to be crashed, server will forcibly shutdown.");
            match save_report(&line, online.load(Ordering::Relaxed)) {
                Ok(path) => log::error!("This crash report has been saved to: {}", path.display()),
                Err(_) => log::error!("We were unable to save this crash report to disk."),
            }
            crate::terminal::close();
            std::process::exit(1);
        }
        // Until the running step would be over the limit; while the game waits, look again
        // within a second.
        let wait = if busy == 0 { max.min(1000) } else { busy + max + 1 - now };
        std::thread::sleep(Duration::from_millis(wait.max(1)));
    });
    if let Err(e) = spawned {
        log::warn!("could not start the watchdog thread: {e}");
    }
}

fn save_report(line: &str, online: usize) -> std::io::Result<std::path::PathBuf> {
    let (date, time) = utc_now();
    let dir = std::path::Path::new("crash-reports");
    std::fs::create_dir_all(dir)?;
    let path = dir.join(format!("crash-{date}_{}-server.txt", time.replace(':', ".")));
    let report = format!(
        "---- Flint Crash Report ----\n\nTime: {date} {time} +0000\nDescription: Watching Server\n\n{line}\nThe game thread did not finish the step it was in, so the server shut itself down\n(max_tick_time in flint.toml sets the limit, 0 turns the watchdog off).\n\n-- System Details --\nFlint version: {}\nOperating system: {} ({})\nPlayers online: {online}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
    );
    std::fs::write(&path, report)?;
    Ok(std::fs::canonicalize(&path).unwrap_or(path))
}

/// Today's date (`yyyy-MM-dd`) and time (`HH:mm:ss`) in UTC.
pub fn utc_now() -> (String, String) {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    civil(secs)
}

pub fn civil(secs: i64) -> (String, String) {
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    // Howard Hinnant's civil_from_days.
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + (m <= 2) as i64;
    (format!("{y:04}-{m:02}-{d:02}"), format!("{:02}:{:02}:{:02}", rem / 3600, rem / 60 % 60, rem % 60))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_running_step_past_the_limit_counts() {
        // Waiting for the next tick (0) never trips the watchdog, however long it lasts.
        assert_eq!(overdue(0, 500_000, 60_000), None);
        assert_eq!(overdue(1_000, 61_000, 60_000), None);
        assert_eq!(overdue(1_000, 61_001, 60_000), Some(60_001));
    }

    #[test]
    fn report_names_use_the_utc_date() {
        assert_eq!(civil(1_797_811_200), ("2026-12-21".to_string(), "00:00:00".to_string()));
        assert_eq!(civil(951_782_399), ("2000-02-28".to_string(), "23:59:59".to_string()));
    }
}

//! Numeric five-field cron, evaluated in civil time. Choose the first instant
//! in a fold and skip gaps. A one-off must refer to an unambiguous minute.
use anyhow::{Context, Result, ensure};
use jiff::{
    Timestamp,
    civil::DateTime,
    tz::{AmbiguousOffset, TimeZone},
};

pub fn now() -> i64 {
    Timestamp::now().as_second()
}
pub fn local() -> String {
    TimeZone::try_system()
        .ok()
        .and_then(|tz| tz.iana_name().map(str::to_owned))
        .unwrap_or_else(|| "UTC".into())
}
pub fn display(zone: &str, seconds: i64) -> String {
    let (Ok(tz), Ok(ts)) = (TimeZone::get(zone), Timestamp::from_second(seconds)) else {
        return "Unavailable".into();
    };
    format!(
        "{}  {}",
        tz.to_datetime(ts).strftime("%a %b %d, %Y · %H:%M"),
        tz.to_offset(ts)
    )
}

fn field(raw: &str, min: u8, max: u8) -> Result<u64> {
    let number = |s: &str| -> Result<u8> {
        ensure!(
            !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()),
            "Expected a number"
        );
        let n = s.parse::<u8>()?;
        ensure!((min..=max).contains(&n), "Expected {min}–{max}");
        Ok(n)
    };
    let mut mask = 0;
    for part in raw.split(',') {
        let (range, step) = if let Some((range, step)) = part.split_once('/') {
            ensure!(
                range == "*" || range.contains('-'),
                "Use */n or a-b/n for steps"
            );
            ensure!(step.bytes().all(|b| b.is_ascii_digit()), "Invalid step");
            let step = step.parse::<u8>()?;
            ensure!(
                step > 0 && step <= max - min + 1,
                "Step outside field range"
            );
            (range, step)
        } else {
            (part, 1)
        };
        let (lo, hi) = if range == "*" {
            (min, max)
        } else if let Some((a, b)) = range.split_once('-') {
            (number(a)?, number(b)?)
        } else {
            let n = number(range)?;
            (n, n)
        };
        ensure!(lo <= hi, "Reversed range");
        for n in (lo..=hi).step_by(step as usize) {
            mask |= 1u64 << n;
        }
    }
    Ok(mask)
}
struct Cron {
    minutes: u64,
    hours: u64,
    days: u64,
    months: u64,
    weekdays: u64,
    either: bool,
}
fn has(mask: u64, n: i8) -> bool {
    mask & (1u64 << n) != 0
}
impl Cron {
    fn parse(expr: &str) -> Result<Self> {
        let parts: Vec<_> = expr.split_whitespace().collect();
        let [minute, hour, day, month, weekday] = parts.as_slice() else {
            anyhow::bail!("Enter five cron fields or YYYY-MM-DD HH:MM.")
        };
        let weekdays = field(weekday, 0, 7).context("Invalid weekday")?;
        Ok(Self {
            minutes: field(minute, 0, 59).context("Invalid minute")?,
            hours: field(hour, 0, 23).context("Invalid hour")?,
            days: field(day, 1, 31).context("Invalid day")?,
            months: field(month, 1, 12).context("Invalid month")?,
            weekdays: weekdays | (weekdays >> 7),
            either: !day.starts_with('*') && !weekday.starts_with('*'),
        })
    }
    fn next(&self, tz: &TimeZone, after: Timestamp) -> Result<i64> {
        let start = tz.to_datetime(after);
        let mut day = start.date();
        // Even a leap-day schedule spanning a non-leap century fits.
        for _ in 0..(366 * 9) {
            let dom = has(self.days, day.day());
            let dow = has(self.weekdays, day.weekday().to_sunday_zero_offset());
            if has(self.months, day.month()) && (if self.either { dom || dow } else { dom && dow })
            {
                for h in 0..24 {
                    if !has(self.hours, h) || (day == start.date() && h < start.hour()) {
                        continue;
                    }
                    for m in 0..60 {
                        if !has(self.minutes, m) {
                            continue;
                        }
                        let dt = day.at(h, m, 0, 0);
                        if dt <= start {
                            continue;
                        }
                        let mapped = tz.to_ambiguous_timestamp(dt);
                        if matches!(mapped.offset(), AmbiguousOffset::Gap { .. }) {
                            continue;
                        }
                        let instant = mapped.earlier()?;
                        if instant > after {
                            return Ok(instant.as_second());
                        }
                    }
                }
            }
            day = day.tomorrow()?;
        }
        anyhow::bail!("This expression has no matching calendar date.")
    }
}

pub struct Timing {
    tz: TimeZone,
    rule: Rule,
}
enum Rule {
    Once(i64),
    Recurring(Cron),
}
impl Timing {
    pub fn parse(expr: &str, zone: &str) -> Result<Self> {
        ensure!(
            !expr.is_empty() && expr.len() <= 128 && !expr.chars().any(char::is_control),
            "Enter a time or cron expression."
        );
        ensure!(
            zone.len() <= 96
                && !zone.is_empty()
                && !zone.starts_with('/')
                && !zone.contains("..")
                && zone
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"/_+-".contains(&c)),
            "Use an IANA time zone such as America/Chicago."
        );
        let tz = TimeZone::get(zone).context("Unknown time zone. Try America/Chicago or UTC.")?;
        let rule = if expr.contains(':') {
            let date = DateTime::strptime("%Y-%m-%d %H:%M", expr)
                .context("Use YYYY-MM-DD HH:MM for a one-time run.")?;
            ensure!(
                date.strftime("%Y-%m-%d %H:%M").to_string() == expr,
                "Use YYYY-MM-DD HH:MM for a one-time run."
            );
            Rule::Once(
                tz.to_ambiguous_timestamp(date)
                    .unambiguous()
                    .context("This local time is skipped or repeated. Choose a different minute.")?
                    .as_second(),
            )
        } else {
            Rule::Recurring(Cron::parse(expr)?)
        };
        Ok(Self { tz, rule })
    }
    pub fn next(&self, after: i64) -> Result<Option<i64>> {
        match &self.rule {
            Rule::Once(at) => Ok((*at > after).then_some(*at)),
            Rule::Recurring(c) => Ok(Some(c.next(&self.tz, Timestamp::from_second(after)?)?)),
        }
    }
    pub fn preview(&self, mut after: i64) -> Result<Vec<i64>> {
        let mut result = vec![];
        for _ in 0..3 {
            let Some(at) = self.next(after)? else {
                break;
            };
            result.push(at);
            after = at;
        }
        ensure!(!result.is_empty(), "Choose a future time.");
        Ok(result)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn ts(s: &str) -> i64 {
        s.parse::<Timestamp>().unwrap().as_second()
    }
    #[test]
    fn agent_schedule_cron_dates_steps_and_limits() {
        let now = ts("2026-12-21T09:07Z");
        let p = Timing::parse("*/15 9-17 * * 1-5", "UTC")
            .unwrap()
            .preview(now)
            .unwrap();
        assert_eq!(p, [now + 480, now + 1380, now + 2280]);
        assert_eq!(
            Timing::parse("0 0 29 2 *", "UTC")
                .unwrap()
                .next(now)
                .unwrap(),
            Some(ts("2028-02-29T00:00Z"))
        );
        assert_eq!(
            Timing::parse("0 0 1 * 7", "UTC")
                .unwrap()
                .next(now)
                .unwrap(),
            Some(ts("2026-12-27T00:00Z"))
        );
        assert_eq!(
            Timing::parse("2026-12-24 09:00", "UTC")
                .unwrap()
                .preview(now)
                .unwrap(),
            [ts("2026-12-24T09:00Z")]
        );
        for x in [
            "*/0 * * * *",
            "*/61 * * * *",
            "0 24 * * *",
            "30 7 31 2 *",
            "0 0 * * 8",
            "1-0 * * * *",
            "0 0 * *",
            "2025-02-29 01:00",
            "2026-12-21 09:00",
        ] {
            assert!(
                Timing::parse(x, "UTC")
                    .and_then(|t| t.preview(now))
                    .is_err(),
                "{x}"
            );
        }
        assert!(Timing::parse("* * * * *", "Missing/Zone").is_err());
    }
    #[test]
    fn agent_schedule_dst_skip_gap_once_per_fold() {
        let tz = "America/Chicago";
        let spring = Timing::parse("30 2 * * *", tz).unwrap();
        assert_eq!(
            spring.next(ts("2026-03-07T08:30Z")).unwrap(),
            Some(ts("2026-03-09T07:30Z"))
        );
        let fall = Timing::parse("30 1 * * *", tz).unwrap();
        assert_eq!(
            fall.next(ts("2026-11-01T06:00Z")).unwrap(),
            Some(ts("2026-11-01T06:30Z"))
        );
        assert_eq!(
            fall.next(ts("2026-11-01T07:00Z")).unwrap(),
            Some(ts("2026-11-02T07:30Z"))
        );
        for expr in ["2026-03-08 02:30", "2026-11-01 01:30"] {
            assert!(Timing::parse(expr, tz).is_err());
        }
    }
}

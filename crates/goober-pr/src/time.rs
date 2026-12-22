//! Moments, as GitHub writes them.

/// Milliseconds since 1970 of a time such as `2026-01-31T14:02:09Z`. None for
/// anything else, and for the first day of the year 1: that is what `gh` prints
/// when there is no time.
pub(crate) fn moment(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    // Not more than nine digits of a second, so this has an end.
    if bytes.len() > 40 || !text.is_ascii() {
        return None;
    }
    let number = |from: usize, to: usize| {
        let digits = text.get(from..to)?;
        let good = digits.bytes().all(|it| it.is_ascii_digit());
        good.then(|| digits.parse::<i64>().ok()).flatten()
    };
    let signs = [(4, b'-'), (7, b'-'), (10, b'T'), (13, b':'), (16, b':')];
    if signs.iter().any(|(at, sign)| bytes.get(*at) != Some(sign)) {
        return None;
    }
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 => 28 + i64::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    let exists = (1..=days).contains(&day) && hour < 24 && minute < 60 && second <= 60;
    if !exists || year < 1970 {
        return None;
    }
    let rest = text.get(19..)?;
    let (part, zone) = match rest.strip_prefix('.') {
        Some(rest) => {
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            if !(1..=9).contains(&digits) {
                return None;
            }
            let (part, zone) = rest.split_at(digits);
            let part = format!("{part:0<3}");
            (part.get(..3)?.parse::<i64>().ok()?, zone)
        }
        None => (0, rest),
    };
    if zone != "Z" {
        // GitHub writes no other.
        return None;
    }
    let seconds = days_before(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second;
    Some(seconds * 1_000 + part)
}

/// Days from 1 January 1970 to this one. Years begin in March here, so that the
/// day that not every year has is the last one.
fn days_before(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let month = (month + 9) % 12;
    let in_year = (153 * month + 2) / 5 + day - 1;
    year * 365 + year / 4 - year / 100 + year / 400 + in_year - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moments() {
        for (text, ms) in [
            ("1970-01-01T00:00:00Z", 0),
            ("2000-02-29T00:00:00Z", 951_782_400_000),
            ("2000-03-01T00:00:00Z", 951_868_800_000),
            ("2026-12-22T09:41:07Z", 1_797_932_467_000),
            ("2026-12-22T09:41:07.5Z", 1_797_932_467_500),
            ("2026-12-22T09:41:07.123456789Z", 1_797_932_467_123),
        ] {
            assert_eq!(moment(text), Some(ms), "{text}");
        }
        for text in [
            "",
            "0001-01-01T00:00:00Z",
            "2026-12-22",
            "2026-12-22T09:41:07",
            "2026-12-22T09:41:07+01:00",
            "2026-12-22 09:41:07Z",
            "2026-02-29T00:00:00Z",
            "2026-13-01T00:00:00Z",
            "2026-00-01T00:00:00Z",
            "2026-01-00T00:00:00Z",
            "2026-01-01T24:00:00Z",
            "2026-01-01T00:00:00.Z",
            "2026-01-01T00:00:00.1234567890Z",
            "+026-01-01T00:00:00Z",
            "2026-01-01T00:00:0\u{661}Z",
        ] {
            assert_eq!(moment(text), None, "{text}");
        }
    }
}

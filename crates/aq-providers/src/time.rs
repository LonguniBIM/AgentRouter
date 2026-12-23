//! Time helpers: wall-clock epoch seconds and RFC 3339 parsing (no time-zone database needed).

use aq_core::model::Epoch;

/// Current wall-clock time in Unix seconds.
pub fn now_epoch() -> Epoch {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as Epoch)
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    // H. Hinnant's days-from-civil.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn num(s: &str) -> Option<i64> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

/// Parses `YYYY-MM-DDTHH:MM:SS[.frac](Z|±HH:MM)` into Unix seconds (fraction truncated).
pub fn parse_rfc3339(s: &str) -> Option<Epoch> {
    let s = s.trim();
    if s.len() < 20 || !s.is_ascii() {
        return None;
    }
    let (date, rest) = s.split_at(10);
    let b = date.as_bytes();
    if b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let (y, mo, d) = (num(&date[0..4])?, num(&date[5..7])?, num(&date[8..10])?);
    let rest = rest.strip_prefix(['T', 't', ' '])?;
    if rest.len() < 9 || rest.as_bytes()[2] != b':' || rest.as_bytes()[5] != b':' {
        return None;
    }
    let (h, mi, se) = (num(&rest[0..2])?, num(&rest[3..5])?, num(&rest[6..8])?);
    let mut tail = &rest[8..];
    if let Some(frac) = tail.strip_prefix('.') {
        let n = frac.bytes().take_while(u8::is_ascii_digit).count();
        if n == 0 {
            return None;
        }
        tail = &frac[n..];
    }
    let offset = match tail {
        "Z" | "z" => 0,
        t if t.len() == 6 && (t.starts_with('+') || t.starts_with('-')) && &t[3..4] == ":" => {
            let v = num(&t[1..3])? * 3600 + num(&t[4..6])? * 60;
            if t.starts_with('-') { -v } else { v }
        }
        _ => return None,
    };
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || se > 60 {
        return None;
    }
    Some(days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + se - offset)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_core::contract::rfc3339;

    #[test]
    fn round_trips_and_offsets() {
        assert_eq!(parse_rfc3339("1970-01-01T00:00:00Z"), Some(0));
        let t = parse_rfc3339("2026-12-28T00:57:56Z").unwrap();
        assert_eq!(rfc3339(t), "2026-12-28T00:57:56Z");
        assert_eq!(parse_rfc3339("2026-12-28T07:57:56+07:00"), Some(t));
        assert_eq!(parse_rfc3339("2026-12-28T00:57:56.123456Z"), Some(t));
        assert_eq!(
            parse_rfc3339("2024-02-29T12:00:00Z").map(rfc3339).unwrap(),
            "2024-02-29T12:00:00Z"
        );
        for bad in [
            "",
            "2026-12-28",
            "2026-13-01T00:00:00Z",
            "2026-12-28T00:57:56",
            "x026-12-28T00:57:56Z",
        ] {
            assert_eq!(parse_rfc3339(bad), None, "{bad}");
        }
    }
}

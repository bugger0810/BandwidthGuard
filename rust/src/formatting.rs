//! Pure helpers for numbers and units.
//!
//! Network speeds follow the usual convention: 1 Mbit/s = 1,000,000 bit/s and
//! 1 MB/s = 1,000,000 byte/s = 8 Mbit/s.

pub const UNIT_MBIT: &str = "mbit";
pub const UNIT_MBYTE: &str = "mbyte";

/// Convert a byte rate into megabit per second.
pub fn bytes_per_s_to_mbit(bytes_per_second: f64) -> f64 {
    bytes_per_second * 8.0 / 1_000_000.0
}

/// Convert a byte rate into megabyte per second.
pub fn bytes_per_s_to_mbyte(bytes_per_second: f64) -> f64 {
    bytes_per_second / 1_000_000.0
}

/// Convert a user-entered limit (in `unit`) to megabit per second.
pub fn to_mbit(value: f64, unit: &str) -> f64 {
    if unit == UNIT_MBYTE {
        value * 8.0
    } else {
        value
    }
}

/// Parse a user-typed number. Accepts both `13.5` and `13,5`.
pub fn parse_number(text: &str) -> Option<f64> {
    let cleaned = text.trim().replace(',', ".");
    if cleaned.is_empty() {
        return None;
    }
    cleaned.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Human readable data amount, e.g. `1.5 MB` or `2.31 GB` (decimal units).
pub fn format_bytes(count: f64) -> String {
    if count < 1_000.0 {
        format!("{} B", count as i64)
    } else if count < 1_000_000.0 {
        format!("{:.1} KB", count / 1_000.0)
    } else if count < 1_000_000_000.0 {
        format!("{:.1} MB", count / 1_000_000.0)
    } else {
        format!("{:.2} GB", count / 1_000_000_000.0)
    }
}

/// Text such as `13 Mbit/s` or `1.6 MB/s` for status messages.
pub fn format_limit(value: f64, unit: &str) -> String {
    let label = if unit == UNIT_MBYTE { "MB/s" } else { "Mbit/s" };
    format!("{} {label}", format_number(value))
}

/// Compact number formatting without trailing zeros (like Python's `:g`).
pub fn format_number(value: f64) -> String {
    if !value.is_finite() {
        return "0".to_string();
    }
    let rounded = (value * 100.0).round() / 100.0;
    if (rounded - rounded.round()).abs() < f64::EPSILON {
        format!("{}", rounded.round() as i64)
    } else {
        let text = format!("{rounded:.2}");
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_units() {
        assert_eq!(bytes_per_s_to_mbyte(13.0 * 1_000_000.0 / 8.0), 1.625);
        assert_eq!(bytes_per_s_to_mbit(1_250_000.0), 10.0);
        assert_eq!(to_mbit(13.0, UNIT_MBIT), 13.0);
        assert_eq!(to_mbit(2.0, UNIT_MBYTE), 16.0);
    }

    #[test]
    fn parses_numbers() {
        assert_eq!(parse_number("13,5"), Some(13.5));
        assert_eq!(parse_number(" 13.5 "), Some(13.5));
        assert_eq!(parse_number(""), None);
        assert_eq!(parse_number("abc"), None);
        assert_eq!(parse_number("NaN"), None);
        assert_eq!(parse_number("inf"), None);
    }

    #[test]
    fn formats_values() {
        assert_eq!(format_bytes(512.0), "512 B");
        assert_eq!(format_bytes(1_500.0), "1.5 KB");
        assert_eq!(format_bytes(2_500_000.0), "2.5 MB");
        assert_eq!(format_bytes(3_210_000_000.0), "3.21 GB");
        assert_eq!(format_limit(13.0, UNIT_MBIT), "13 Mbit/s");
        assert_eq!(format_limit(1.6, UNIT_MBYTE), "1.6 MB/s");
        assert_eq!(format_number(7.5), "7.5");
        assert_eq!(format_number(13.0), "13");
    }
}

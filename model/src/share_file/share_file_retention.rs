/// How long an uploaded share file stays alive. `always` never expires, `none` keeps the
/// file in memory only; the day options store an expiry, and an unknown or missing stored
/// value falls back to the default so a link never outlives what the user asked for by
/// accident. `none` and `always` are only offered on self-hosted instances (the UI hides
/// them on the public dev-tools site).
pub const RETENTION_OPTIONS: [&str; 5] = ["none", "1d", "3d", "7d", "always"];
pub const DEFAULT_RETENTION: &str = "3d";

/// Normalizes anything read from storage or a `<select>` into a known retention code.
pub fn normalize_retention(value: &str) -> &'static str {
    let code = value.trim().to_lowercase();
    RETENTION_OPTIONS
        .iter()
        .copied()
        .find(|option| *option == code)
        .unwrap_or(DEFAULT_RETENTION)
}

/// Whole days a retention keeps a file, `None` for a file kept forever (`always`) or for
/// a file that is never persisted at all (`none`).
pub fn retention_days(retention: &str) -> Option<i32> {
    match retention {
        "1d" => Some(1),
        "3d" => Some(3),
        "7d" => Some(7),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_case_and_whitespace() {
        assert_eq!(normalize_retention("  7D "), "7d");
        assert_eq!(normalize_retention("Always"), "always");
        assert_eq!(normalize_retention("\t1d\n"), "1d");
    }

    #[test]
    fn unknown_values_fall_back_to_default() {
        assert_eq!(DEFAULT_RETENTION, "3d");
        assert_eq!(normalize_retention(""), DEFAULT_RETENTION);
        assert_eq!(normalize_retention("9d"), DEFAULT_RETENTION);
        assert_eq!(normalize_retention("forever"), DEFAULT_RETENTION);
    }

    #[test]
    fn every_option_survives_normalization() {
        for option in RETENTION_OPTIONS {
            assert_eq!(normalize_retention(option), option);
        }
    }

    #[test]
    fn maps_day_options_to_whole_days() {
        assert_eq!(retention_days("1d"), Some(1));
        assert_eq!(retention_days("3d"), Some(3));
        assert_eq!(retention_days("7d"), Some(7));
    }

    #[test]
    fn always_and_none_have_no_deadline() {
        assert_eq!(retention_days("always"), None);
        assert_eq!(retention_days("none"), None);
        assert_eq!(retention_days("garbage"), None);
    }
}
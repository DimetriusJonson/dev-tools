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
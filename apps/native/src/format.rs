//! Level maths and labels: `apps/desktop/src/engine/format.ts`, which mirrors the engine's
//! `engine/core/audio/Gain.h`.

/// Top of a managed fader (+20 dB); 1.0 is unity.
pub const FADER_MAX: f32 = 1.5;
pub const FADER_MAX_BOOST_DB: f32 = 20.0;
/// Lowest finite level a dB step lands on; one more step down is silence.
pub const STEP_FLOOR_DB: f32 = -60.0;

pub fn clamp(v: f32, lo: f32, hi: f32) -> f32 {
    v.max(lo).min(hi)
}

/// Fader value (0..FADER_MAX) to engine gain.
pub fn fader_to_gain(p: f32) -> f32 {
    let c = clamp(p, 0.0, FADER_MAX);
    if c <= 1.0 {
        c * c
    } else {
        10f32.powf((c - 1.0) / (FADER_MAX - 1.0) * FADER_MAX_BOOST_DB / 20.0)
    }
}

pub fn gain_to_db(g: f32) -> f32 {
    if g <= 1e-8 {
        f32::NEG_INFINITY
    } else {
        20.0 * g.log10()
    }
}

/// Inverse of `fader_to_gain` for a level in dB (−∞ → 0). Not clamped to a fader's max.
pub fn db_to_fader(db: f32) -> f32 {
    if !db.is_finite() {
        return if db > 0.0 { FADER_MAX } else { 0.0 };
    }
    if db <= 0.0 {
        10f32.powf(db / 20.0).sqrt()
    } else {
        1.0 + db / FADER_MAX_BOOST_DB * (FADER_MAX - 1.0)
    }
}

/// Moves a fader position by `delta_db`, clamped to 0..max.
pub fn step_fader_db(position: f32, delta_db: f32, max: f32) -> f32 {
    let db = gain_to_db(fader_to_gain(position));
    if !db.is_finite() {
        return if delta_db > 0.0 { clamp(db_to_fader(STEP_FLOOR_DB), 0.0, max) } else { 0.0 };
    }
    let next = ((db + delta_db) * 10.0).round() / 10.0;
    if next < STEP_FLOOR_DB {
        return 0.0;
    }
    clamp(db_to_fader(next), 0.0, max)
}

fn is_number(t: &str) -> bool {
    let t = t.strip_prefix(['+', '-']).unwrap_or(t);
    let mut parts = t.splitn(2, '.');
    let int = parts.next().unwrap_or("");
    let frac = parts.next();
    let digits = |s: &str| s.chars().all(|c| c.is_ascii_digit());
    match frac {
        None => !int.is_empty() && digits(int),
        Some(f) => digits(int) && digits(f) && !(int.is_empty() && f.is_empty()),
    }
}

/// Parses a typed level: "-6", "+3.5", "0", "6 dB", "-inf", "−∞". None when it isn't a level.
pub fn parse_db(text: &str) -> Option<f32> {
    let t = text.trim().to_lowercase().replace('−', "-");
    let t = t.strip_suffix("db").unwrap_or(&t).trim();
    if matches!(t, "inf" | "-inf" | "infinity" | "-infinity" | "∞" | "-∞") {
        return Some(f32::NEG_INFINITY);
    }
    if !is_number(t) {
        return None;
    }
    t.parse().ok()
}

/// Parses a typed percentage ("50", "50%"); None when invalid.
pub fn parse_percent(text: &str) -> Option<f32> {
    let t = text.trim();
    let t = t.strip_suffix('%').unwrap_or(t).trim();
    if t.starts_with(['+', '-']) || !is_number(t) {
        return None;
    }
    t.parse().ok()
}

pub fn format_db(db: f32, digits: usize) -> String {
    if !db.is_finite() {
        return "−∞ dB".into();
    }
    let sign = if db > 0.0 { "+" } else if db < 0.0 { "−" } else { "" };
    format!("{sign}{:.*} dB", digits, db.abs())
}

/// Label for a fader: managed audio shows dB, Windows sessions show percent.
pub fn fader_label(position: f32, managed: bool) -> String {
    if !managed {
        return format!("{}%", (position * 100.0).round() as i32);
    }
    format_db(gain_to_db(fader_to_gain(position)), 1)
}

/// Meter position (0..1) for a linear peak on a -60..+6 dBFS scale.
pub fn meter_position(peak: f32) -> f32 {
    if peak <= 0.0 {
        return 0.0;
    }
    let db = 20.0 * peak.log10();
    clamp((db + 60.0) / 66.0, 0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_match_the_web_ui() {
        assert_eq!(fader_label(1.0, true), "0.0 dB");
        assert_eq!(fader_label(0.0, true), "−∞ dB");
        assert_eq!(fader_label(1.5, true), "+20.0 dB");
        assert_eq!(fader_label(0.5, false), "50%");
        assert_eq!(format_db(-6.0, 1), "−6.0 dB");
    }

    #[test]
    fn db_round_trips() {
        for db in [-40.0, -6.0, 0.0, 3.5, 20.0] {
            assert!((gain_to_db(fader_to_gain(db_to_fader(db))) - db).abs() < 1e-3);
        }
        assert_eq!(parse_db("-inf"), Some(f32::NEG_INFINITY));
        assert_eq!(parse_db("+3.5"), Some(3.5));
        assert_eq!(parse_percent("50%"), Some(50.0));
    }

    #[test]
    fn steps_stop_at_the_floor() {
        assert_eq!(step_fader_db(db_to_fader(-60.0), -1.0, FADER_MAX), 0.0);
        assert!((gain_to_db(fader_to_gain(step_fader_db(0.0, 1.0, FADER_MAX))) - -60.0).abs() < 1e-3);
    }
}

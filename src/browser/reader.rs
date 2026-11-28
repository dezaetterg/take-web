//! Reader Mode
//! Extracts core article text into a closed Shadow DOM overlay with a strict
//! element/attribute allowlist, storing reader preferences in browser SQLite instead
//! of untrusted website `localStorage`.

pub const READER_MODE_SCRIPT: &str = include_str!("../../resources/scripts/reader_mode.js");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_reader_mode_script_security_invariants() {
        assert!(!READER_MODE_SCRIPT.is_empty());
        assert!(READER_MODE_SCRIPT.contains("__TakeReaderMode"));
        assert!(READER_MODE_SCRIPT.contains("take-reader-article"));
        assert!(READER_MODE_SCRIPT.contains("attachShadow({ mode: 'closed' })"));
        assert!(READER_MODE_SCRIPT.contains("sanitizeNodeInto"));
        assert!(READER_MODE_SCRIPT.contains("safeHttpHref"));
        // Must never execute untrusted HTML via document.write/innerHTML or pollute page localStorage
        assert!(!READER_MODE_SCRIPT.contains("document.write"));
        assert!(!READER_MODE_SCRIPT.contains("innerHTML"));
        assert!(!READER_MODE_SCRIPT.contains("localStorage"));
    }
}

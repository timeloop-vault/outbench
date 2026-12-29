//! `log::clip`: foreign text cannot forge a log line.

use service::log::clip;

#[test]
fn text_is_cut_at_200_characters() {
    assert_eq!(clip(&"a".repeat(200)), format!("\"{}\"", "a".repeat(200)));
    assert_eq!(clip(&"a".repeat(5000)), format!("\"{}\"", "a".repeat(200)));
    // Characters, not bytes.
    assert_eq!(clip(&"é".repeat(300)), format!("\"{}\"", "é".repeat(200)));
}

#[test]
fn line_breaks_and_control_characters_are_escaped() {
    let hostile = "x\n2026-01-01T00:00:00Z job: ended\r\n\u{1b}[2K\u{2028}\u{85}\0\"";
    let clipped = clip(hostile);
    assert!(
        !clipped
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')),
        "{clipped}"
    );
    assert!(clipped.contains("\\n"), "{clipped}");
    assert!(clipped.starts_with('"') && clipped.ends_with("\\\"\""));
}

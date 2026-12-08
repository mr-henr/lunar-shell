//! The diagnostics report: one plain-text file a tester attaches to a bug
//! report, with what Lunar knows about the machine, its settings and the
//! end of its logs. Pure formatting; collecting lives in the UI.

/// The last `n` lines of `text`.
pub fn tail(text: &str, n: usize) -> &str {
    if n == 0 {
        return "";
    }
    let bytes = text.trim_end_matches('\n').as_bytes();
    let mut seen = 0;
    for (i, &b) in bytes.iter().enumerate().rev() {
        if b == b'\n' {
            seen += 1;
            if seen == n {
                return &text[i + 1..bytes.len()];
            }
        }
    }
    &text[..bytes.len()]
}

/// Formats titled sections under a header line.
pub fn report(title: &str, sections: &[(&str, String)]) -> String {
    let mut out = format!("{title}\n{}\n", "=".repeat(title.chars().count()));
    for (name, body) in sections {
        out.push_str(&format!("\n## {name}\n\n"));
        out.push_str(body.trim_end());
        out.push('\n');
    }
    out
}

/// A file name that sorts by time: `lunar-diagnostico-2026-12-08-1830.txt`.
pub fn file_name(year: u16, month: u16, day: u16, hour: u16, minute: u16) -> String {
    format!("lunar-diagnostico-{year:04}-{month:02}-{day:02}-{hour:02}{minute:02}.txt")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tails() {
        assert_eq!(tail("a\nb\nc\n", 2), "b\nc");
        assert_eq!(tail("a\nb\nc", 5), "a\nb\nc");
        assert_eq!(tail("a\nb\nc", 1), "c");
        assert_eq!(tail("", 3), "");
        assert_eq!(tail("ação\nfim", 1), "fim");
    }

    #[test]
    fn report_layout() {
        let r = report("Lunar", &[("Windows", "11 24H2\n".into()), ("Log", "x".into())]);
        assert_eq!(r, "Lunar\n=====\n\n## Windows\n\n11 24H2\n\n## Log\n\nx\n");
        assert_eq!(file_name(2026, 12, 8, 18, 5), "lunar-diagnostico-2026-12-08-1805.txt");
    }
}

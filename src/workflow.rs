//! Explicit inline workflow output, without input/raw-mode ownership. A static
//! report can be emitted between stages using the same presentation functions.
use crate::{ReportStream, Tone, color_enabled, paint};
use std::io::{self, IsTerminal, Write};
use unicode_width::UnicodeWidthStr;

pub fn line(symbol: &str, text: &str, tone: Tone, color: bool) -> String {
    line_at_width(symbol, text, tone, color, crate::stderr_width())
}

pub fn rail_cells() -> usize {
    if crate::ui_settings::enabled() { 3 } else { 0 }
}
pub fn content_width(width: usize) -> usize {
    width.saturating_sub(rail_cells()).max(8)
}
pub fn prefix(color: bool) -> String {
    if crate::ui_settings::enabled() {
        format!("{}  ", paint("│", Tone::Body, color))
    } else {
        String::new()
    }
}

// Plain workflow text is wrapped before semantic color is added. Every physical
// continuation retains its rail; trusted, already laid-out reports use block().
fn line_at_width(symbol: &str, text: &str, tone: Tone, color: bool, width: usize) -> String {
    line_with_rail(
        symbol,
        text,
        tone,
        color,
        width,
        crate::ui_settings::enabled(),
    )
}
fn line_with_rail(
    symbol: &str,
    text: &str,
    tone: Tone,
    color: bool,
    width: usize,
    rail: bool,
) -> String {
    let safe = crate::sanitize(text);
    let detail = symbol == "│";
    let cells = if detail && !rail { 0 } else { 3 };
    let stage = crate::report::wrap(&safe, width.saturating_sub(cells))
        .iter()
        .enumerate()
        .map(|(index, row)| {
            if index == 0 {
                if detail && !rail {
                    return row.to_owned();
                }
                format!(
                    "{}  {}",
                    paint(symbol, tone, color),
                    if matches!(tone, Tone::Heading) && symbol != "│" {
                        paint(row, tone, color)
                    } else {
                        row.to_owned()
                    }
                )
            } else if detail && !rail {
                row.to_owned()
            } else {
                format!("{}{row}", if rail { "│  " } else { "   " })
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    if detail {
        stage
    } else if symbol == "◆" {
        format!("\n{stage}")
    } else if rail {
        format!("│  \n{stage}")
    } else {
        stage
    }
}
pub fn heading(text: &str, color: bool) -> String {
    line("◇", text, Tone::Success, color)
}
pub fn detail(text: &str, color: bool) -> String {
    line("│", text, Tone::Body, color)
}

/// Prefix a trusted report/renderer result with a continuous workflow rail.
/// Values must already have passed the report value sanitizer; never call with
/// raw terminal/provider bytes. Only SGR from paint() is expected here.
pub fn block(text: &str, color: bool) -> String {
    if !crate::ui_settings::enabled() {
        return text.to_owned();
    }
    text.split('\n')
        .map(|line| format!("{}  {line}", paint("│", Tone::Body, color)))
        .collect::<Vec<_>>()
        .join("\n")
}
pub fn blank(color: bool) -> String {
    detail("", color)
}
pub fn ending(text: &str, tone: Tone, color: bool) -> String {
    ending_at_width(text, tone, color, crate::stderr_width())
}

fn ending_at_width(text: &str, tone: Tone, color: bool, width: usize) -> String {
    ending_with_rail(text, tone, color, width, crate::ui_settings::enabled())
}
fn ending_with_rail(text: &str, tone: Tone, color: bool, width: usize, rail: bool) -> String {
    let safe = crate::sanitize(text);
    let rows = crate::report::wrap(&safe, width.saturating_sub(3))
        .iter()
        .enumerate()
        .map(|(index, row)| {
            if index == 0 {
                format!(
                    "{}  {}",
                    paint(
                        if rail {
                            "└"
                        } else {
                            match tone {
                                Tone::Success => "✓",
                                Tone::Failure => "✗",
                                Tone::Warning => "!",
                                _ => "◇",
                            }
                        },
                        Tone::Heading,
                        color
                    ),
                    paint(row, tone, color)
                )
            } else {
                format!("   {row}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    if rail { format!("│  \n{rows}") } else { rows }
}

/// Owns only the previously printed progress region. No input mode, hidden
/// cursor, background task, probe, timer, shell operation or product state.
pub struct ProgressRegion {
    rewrite: bool,
    lines: usize,
    width: usize,
}
impl Default for ProgressRegion {
    fn default() -> Self {
        Self::stderr()
    }
}
impl ProgressRegion {
    pub fn stderr() -> Self {
        Self {
            rewrite: color_enabled(ReportStream::Stderr),
            lines: 0,
            width: crate::stderr_width(),
        }
    }
    pub fn interactive() -> bool {
        io::stderr().is_terminal() && std::env::var("TERM").as_deref() != Ok("dumb")
    }
    pub fn update(&mut self, text: &str) -> io::Result<()> {
        if self.rewrite {
            self.write(text)?;
        }
        Ok(())
    }
    pub fn finish(&mut self, text: &str) -> io::Result<()> {
        self.write(text)?;
        // Commit this stage before a static report or another stage is printed.
        // Future updates must never erase an intervening Jerry report.
        self.lines = 0;
        Ok(())
    }
    fn write(&mut self, text: &str) -> io::Result<()> {
        let mut stderr = io::stderr().lock();
        if self.rewrite && crate::stderr_width() != self.width {
            // Reflow invalidates cursor-row ownership. Retain old output and
            // append instead of erasing a region we can no longer prove.
            self.rewrite = false;
            self.lines = 0;
        }
        if self.rewrite && self.lines > 0 {
            write!(stderr, "\x1b[{}F", self.lines)?;
            for _ in 0..self.lines {
                writeln!(stderr, "\x1b[2K")?;
            }
            write!(stderr, "\x1b[{}F", self.lines)?;
        }
        writeln!(stderr, "{text}")?;
        stderr.flush()?;
        self.lines = text
            .lines()
            .map(|line| {
                let plain = strip_sgr(line);
                UnicodeWidthStr::width(plain.as_str())
                    .max(1)
                    .div_ceil(self.width)
            })
            .sum();
        Ok(())
    }
}
fn strip_sgr(text: &str) -> String {
    let mut result = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            for next in chars.by_ref() {
                if next == 'm' {
                    break;
                }
            }
        } else {
            result.push(c);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rail_free_wrapping_preserves_literal_rails_and_reclaims_content_cells() {
        let value = "端点│proxy|路径".repeat(15);
        for width in [30, 50, 80, 100] {
            let plain = line_with_rail("│", &value, Tone::Body, false, width, false);
            assert_eq!(plain.lines().collect::<String>(), value);
            assert!(plain.lines().all(|s| UnicodeWidthStr::width(s) <= width));
            let railed = line_with_rail("│", &value, Tone::Body, false, width, true);
            assert!(railed.lines().count() >= plain.lines().count());
            assert_eq!(
                railed
                    .lines()
                    .map(|s| s.strip_prefix("│  ").unwrap())
                    .collect::<String>(),
                value
            );
            let end = ending_with_rail("检查完成", Tone::Success, false, width, false);
            assert_eq!(end, "✓  检查完成");
        }
        let stage = line_with_rail(
            "◇",
            "说明".repeat(30).as_str(),
            Tone::Success,
            false,
            30,
            false,
        );
        assert!(!stage.contains('│') && stage.starts_with("◇  "));
    }
    #[test]
    fn workflow_details_are_control_safe_and_default_foreground() {
        let text = detail("endpoint\x1b[31m\u{202e}", true);
        assert!(text.starts_with("│  endpoint [31m "));
        assert!(!text.contains("\x1b[37m"));
    }
    #[test]
    fn trusted_sgr_does_not_change_progress_width() {
        assert_eq!(strip_sgr("\x1b[32mPASS\x1b[0m"), "PASS");
    }

    #[test]
    fn plain_cjk_details_wrap_inside_the_rail_without_losing_text() {
        let value = "候选".repeat(40);
        for width in [30, 80, 100] {
            let rendered = line_at_width("│", &value, Tone::Body, false, width);
            let mut restored = String::new();
            for row in rendered.lines() {
                assert!(row.starts_with("│  "), "{row:?}");
                assert!(UnicodeWidthStr::width(row) <= width, "{row:?}");
                restored.push_str(row.strip_prefix("│  ").unwrap());
            }
            assert_eq!(restored, value);
            assert!(rendered.lines().count() > 1);
        }
    }

    #[test]
    fn long_stages_keep_the_first_marker_and_default_foreground_continuations() {
        let value = "当前候选 HTTP_PROXY / http_proxy ".repeat(8);
        let rendered = line_at_width("◇", &value, Tone::Success, true, 40);
        let rows = rendered.lines().skip(1).collect::<Vec<_>>();
        assert!(rows[0].starts_with(&format!("{}◇\x1b[0m  ", crate::tone_sgr(Tone::Success))));
        let mut restored = String::new();
        for (index, row) in rows.iter().enumerate() {
            let plain = strip_sgr(row);
            assert!(UnicodeWidthStr::width(plain.as_str()) <= 40);
            if index != 0 {
                assert!(row.starts_with("│  "));
                assert!(!row.contains('\x1b'));
            }
            restored.push_str(plain.split_once("  ").unwrap().1);
        }
        assert_eq!(restored, value);
        assert_eq!(rendered.matches(&crate::tone_sgr(Tone::Success)).count(), 1);
    }

    #[test]
    fn wrapping_sanitizes_plain_controls_before_painting() {
        let rendered = line_at_width(
            "◆",
            &format!("{}\x1b[31m\n\u{202e} end", "说明".repeat(20)),
            Tone::Heading,
            false,
            30,
        );
        assert!(!rendered.contains('\x1b') && !rendered.contains('\u{202e}'));
        assert!(rendered.contains("[31m"));
        for row in rendered.lines() {
            assert!(UnicodeWidthStr::width(row) <= 30);
        }
        let colored = line_at_width("◆", &"说明".repeat(20), Tone::Heading, true, 30);
        assert_eq!(colored.matches(&crate::tone_sgr(Tone::Heading)).count(), 2);
        for row in colored.lines().skip(2) {
            assert!(row.starts_with("│  ") && !row.contains('\x1b'));
        }
    }

    #[test]
    fn endings_wrap_with_indentation_after_the_last_marker() {
        let value = "本次会话操作完成 ".repeat(20);
        let rendered = ending_at_width(&value, Tone::Success, true, 40);
        let rows = rendered.lines().skip(1).collect::<Vec<_>>();
        assert!(rows[0].starts_with(&format!(
            "{}└\x1b[0m  {}",
            crate::tone_sgr(Tone::Heading),
            crate::tone_sgr(Tone::Success)
        )));
        let mut restored = String::new();
        for (index, row) in rows.iter().enumerate() {
            let plain = strip_sgr(row);
            assert!(UnicodeWidthStr::width(plain.as_str()) <= 40);
            if index == 0 {
                restored.push_str(plain.strip_prefix("└  ").unwrap());
            } else {
                assert!(!row.contains('\x1b'));
                restored.push_str(plain.strip_prefix("   ").unwrap());
            }
        }
        assert_eq!(restored, value);
    }

    #[test]
    fn trusted_prelaid_report_blocks_preserve_their_ansi_contract() {
        let body = "\x1b[32mPASS\x1b[0m  current\nsecond";
        assert_eq!(
            block(body, true),
            "│  \x1b[32mPASS\x1b[0m  current\n│  second"
        );
    }
}

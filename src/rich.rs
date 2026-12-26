//! Additive typed rich lines for meter-bearing reports. Plain rendering remains
//! the existing frame-free report geometry; ANSI is applied only here, after
//! every span has been sanitized and measured. This module never writes terminal
//! state, performs I/O or owns a product effect.
use crate::{ReportStream, report, sanitize, theme_config, workflow};
use std::io::{self, IsTerminal, Write};
use terminal_ui_cliclack::MeterTone;
use terminal_ui_contract::{
    table::{Table, TableCell, TableCharset, TableColumn, TableError, TableRole},
    theme::SemanticToken,
};
use unicode_width::UnicodeWidthStr;

/// Semantic roles for rich spans. Caution/Elevated are derived between the
/// existing success/warning/failure theme roles; no theme schema is changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RichTone {
    Body,
    Heading,
    Progress,
    Success,
    Caution,
    Warning,
    Elevated,
    Failure,
    Unknown,
}

impl RichTone {
    pub fn from_meter(tone: MeterTone) -> Self {
        match tone {
            MeterTone::Neutral => Self::Body,
            MeterTone::Progress => Self::Progress,
            MeterTone::Success => Self::Success,
            MeterTone::Caution => Self::Caution,
            MeterTone::Warning => Self::Warning,
            MeterTone::Elevated => Self::Elevated,
            MeterTone::Failure => Self::Failure,
            MeterTone::Unknown => Self::Unknown,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub tone: RichTone,
}
impl Span {
    pub fn new(text: impl AsRef<str>, tone: RichTone) -> Self {
        Self {
            text: sanitize(text.as_ref()),
            tone,
        }
    }
}

fn ascii_text(text: &str) -> String {
    text.replace('·', "|")
        .replace('≠', "!=")
        .replace('→', "->")
        .replace('─', "-")
        .replace('…', "...")
}

fn wrap_spans(spans: &[Span], width: usize, ascii: bool) -> Vec<Vec<Span>> {
    let width = width.max(1);
    let mut text = String::new();
    let mut styled = Vec::with_capacity(spans.len());
    for span in spans {
        let value = sanitize(&span.text);
        let start = text.len();
        if ascii {
            text.push_str(&ascii_text(&value));
        } else {
            text.push_str(&value);
        }
        styled.push((start..text.len(), span.tone));
    }
    let mut lines = Vec::new();
    let mut first_span = 0;
    for range in wrapped_ranges(&text, width) {
        while styled
            .get(first_span)
            .is_some_and(|(span, _)| span.end <= range.start)
        {
            first_span += 1;
        }
        let spans = styled[first_span..]
            .iter()
            .take_while(|(span, _)| span.start < range.end)
            .map(|(span, tone)| {
                Span::new(
                    &text[span.start.max(range.start)..span.end.min(range.end)],
                    *tone,
                )
            })
            .collect();
        lines.push(spans);
    }
    lines
}

fn wrapped_ranges(text: &str, width: usize) -> Vec<std::ops::Range<usize>> {
    let mut start = 0;
    let mut offset = 0;
    let mut used = 0;
    let mut lines = Vec::new();
    for token in text.split_inclusive(char::is_whitespace) {
        let word_width = UnicodeWidthStr::width(token.trim_end_matches(char::is_whitespace));
        if used != 0 && word_width <= width && used + word_width > width {
            lines.push(start..offset);
            start = offset;
            used = 0;
        }
        for (relative, c) in token.char_indices() {
            let cells = unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
            let at = offset + relative;
            if used > 0 && used + cells > width {
                lines.push(start..at);
                start = at;
                used = 0;
            }
            if used == 0 && start != 0 && c.is_whitespace() {
                start = at + c.len_utf8();
                continue;
            }
            used += cells;
        }
        offset += token.len();
    }
    if start < text.len() || lines.is_empty() {
        lines.push(start..text.len());
    }
    lines
}

fn wrap_field(text: &str, width: usize) -> Vec<String> {
    wrap_spans(&[Span::new(text, RichTone::Body)], width, false)
        .into_iter()
        .map(|line| line.into_iter().map(|span| span.text).collect())
        .collect()
}

fn blend(a: (u8, u8, u8), b: (u8, u8, u8)) -> (u8, u8, u8) {
    (
        ((u16::from(a.0) + u16::from(b.0)) / 2) as u8,
        ((u16::from(a.1) + u16::from(b.1)) / 2) as u8,
        ((u16::from(a.2) + u16::from(b.2)) / 2) as u8,
    )
}

fn derived_sgr(role_a: &str, role_b: &str) -> String {
    let Ok(snapshot) = theme_config::snapshot() else {
        return theme_config::sgr("warning");
    };
    if snapshot.effective == "terminal-bright" {
        return theme_config::sgr("warning");
    }
    let color = blend(
        theme_config::rgb(&snapshot.effective, role_a),
        theme_config::rgb(&snapshot.effective, role_b),
    );
    match theme_config::depth() {
        24 => format!("\x1b[38;2;{};{};{}m", color.0, color.1, color.2),
        256 => format!("\x1b[38;5;{}m", theme_config::indexed(color)),
        _ => theme_config::sgr("warning"),
    }
}

fn sgr(tone: RichTone) -> String {
    match tone {
        RichTone::Body => String::new(),
        RichTone::Heading => theme_config::sgr("heading"),
        RichTone::Progress => theme_config::sgr("progress"),
        RichTone::Success => theme_config::sgr("success"),
        RichTone::Caution => derived_sgr("success", "warning"),
        RichTone::Warning => theme_config::sgr("warning"),
        RichTone::Elevated => derived_sgr("warning", "failure"),
        RichTone::Failure => theme_config::sgr("failure"),
        RichTone::Unknown => theme_config::sgr("muted"),
    }
}

fn table_token(tone: RichTone) -> Option<SemanticToken> {
    match tone {
        RichTone::Body | RichTone::Heading => None,
        RichTone::Progress | RichTone::Success => Some(SemanticToken::Information),
        RichTone::Caution | RichTone::Warning | RichTone::Elevated => {
            Some(SemanticToken::Attention)
        }
        RichTone::Failure => Some(SemanticToken::Failure),
        RichTone::Unknown => Some(SemanticToken::Unknown),
    }
}

fn table_tone(role: TableRole) -> RichTone {
    match role {
        TableRole::Header => RichTone::Heading,
        TableRole::Rule => RichTone::Unknown,
        TableRole::Body => RichTone::Body,
        TableRole::Semantic(SemanticToken::Information) => RichTone::Success,
        TableRole::Semantic(SemanticToken::Attention) => RichTone::Warning,
        TableRole::Semantic(SemanticToken::Failure) => RichTone::Failure,
        TableRole::Semantic(SemanticToken::Unknown) => RichTone::Unknown,
    }
}

#[derive(Clone, Debug)]
pub struct RichReport {
    lines: Vec<Vec<Span>>,
    width: usize,
    ascii: bool,
}
impl RichReport {
    pub fn new(title: impl AsRef<str>, width: usize, ascii: bool) -> Self {
        let width = width.max(8);
        let mut report = Self {
            lines: vec![],
            width,
            ascii,
        };
        report.line(title.as_ref(), RichTone::Heading);
        report
    }
    pub fn width(&self) -> usize {
        self.width
    }
    pub fn display_text(&self, text: &str) -> String {
        let prepared = sanitize(text);
        if self.ascii {
            ascii_text(&prepared)
        } else {
            prepared
        }
    }

    pub fn line(&mut self, text: impl AsRef<str>, tone: RichTone) -> &mut Self {
        let spans = [Span::new(text, tone)];
        self.lines
            .extend(wrap_spans(&spans, self.width, self.ascii));
        self
    }
    pub fn rich_line(&mut self, spans: &[Span]) -> &mut Self {
        self.lines.extend(wrap_spans(spans, self.width, self.ascii));
        self
    }
    pub fn blank(&mut self) -> &mut Self {
        if self.lines.last().is_some_and(|line| !line.is_empty()) {
            self.lines.push(vec![]);
        }
        self
    }
    pub fn section(&mut self, title: impl AsRef<str>) -> &mut Self {
        self.blank();
        self.line(title, RichTone::Heading)
    }
    pub fn fields(&mut self, rows: &[(String, String)]) -> &mut Self {
        let width = self.width;
        let ascii_rows;
        let rows = if self.ascii {
            ascii_rows = rows
                .iter()
                .map(|(label, value)| (ascii_text(label), ascii_text(value)))
                .collect::<Vec<_>>();
            &ascii_rows
        } else {
            rows
        };
        for line in report::field_rows_with(rows, width, wrap_field) {
            self.lines.push(vec![Span::new(line, RichTone::Body)]);
        }
        self
    }
    /// Pair adjacent fields at wide widths when both values fit without truncation.
    pub fn paired_fields(&mut self, rows: &[(String, String)]) -> &mut Self {
        if self.width < 100 {
            return self.fields(rows);
        }
        let prepared: Vec<_> = rows
            .iter()
            .map(|(label, value)| {
                let clean = |text: &str| {
                    let text = sanitize(text);
                    if self.ascii { ascii_text(&text) } else { text }
                };
                (clean(label), clean(value))
            })
            .collect();
        let key_width = |offset| {
            prepared
                .iter()
                .skip(offset)
                .step_by(2)
                .map(|(label, _)| label.as_str().width())
                .max()
                .unwrap_or(0)
        };
        let left_key = key_width(0);
        let right_key = key_width(1);
        let left_width = (self.width / 2).saturating_sub(2);
        for pair in prepared.chunks(2) {
            if let [(left_label, left_value), (right_label, right_value)] = pair
                && left_key + 2 + left_value.as_str().width() <= left_width
                && left_width + 4 + right_key + 2 + right_value.as_str().width() <= self.width
            {
                let left = format!("{}  {left_value}", report::pad(left_label, left_key, false));
                self.line(
                    format!(
                        "{}    {}  {right_value}",
                        report::pad(&left, left_width, false),
                        report::pad(right_label, right_key, false)
                    ),
                    RichTone::Body,
                );
            } else {
                self.fields(pair);
            }
        }
        self
    }

    pub fn table(&mut self, table: &report::Table) -> &mut Self {
        for line in table.render(self.width, self.ascii) {
            self.lines.push(vec![Span::new(line, RichTone::Body)]);
        }
        self
    }
    /// Lay out typed cells once in TUC. Retain the product's own SGR theme,
    /// and normalize ASCII substitutions and controls before measuring widths.
    pub fn adaptive_table(
        &mut self,
        columns: &[TableColumn<'_>],
        rows: &[Vec<Span>],
        repeat_row_labels: bool,
    ) -> Result<&mut Self, TableError> {
        let prepare = |text: &str| self.display_text(text);
        let headers: Vec<_> = columns
            .iter()
            .map(|column| prepare(column.header))
            .collect();
        let columns: Vec<_> = columns
            .iter()
            .zip(&headers)
            .map(|(column, header)| TableColumn {
                header,
                alignment: column.alignment,
            })
            .collect();
        let clean_rows: Vec<Vec<_>> = rows
            .iter()
            .map(|row| {
                row.iter()
                    .map(|cell| (prepare(&cell.text), table_token(cell.tone)))
                    .collect()
            })
            .collect();
        let cells: Vec<_> = clean_rows
            .iter()
            .map(|row| {
                row.iter()
                    .map(|(text, tone)| TableCell { text, tone: *tone })
                    .collect()
            })
            .collect();
        let table = Table::new(&columns, &cells)?;
        let table = if repeat_row_labels {
            table.with_repeated_row_labels()
        } else {
            table
        };
        let charset = if self.ascii {
            TableCharset::Ascii
        } else {
            TableCharset::Unicode
        };
        self.lines.extend(
            table
                .layout(self.width, charset)
                .into_lines()
                .into_iter()
                .map(|line| {
                    line.into_iter()
                        .map(|span| Span::new(span.text, table_tone(span.role)))
                        .collect()
                }),
        );
        Ok(self)
    }

    pub fn plain(&self) -> String {
        self.render(false)
    }
    /// Internal label localization for already-typed spans. This is not a
    /// general text transform and must never be used on untrusted provider text.
    pub fn replace_text(&mut self, replacements: &[(&str, &str)]) {
        for line in &mut self.lines {
            for span in line {
                for (from, to) in replacements {
                    if span.text.contains(from) {
                        span.text = span.text.replace(from, to);
                    }
                }
            }
        }
    }

    /// Replace only the leading label/header of a one-span line, leaving values
    /// and raw provider text untouched. Longer section prefixes are matched first.
    pub fn replace_label_prefixes(&mut self, sections: &[(&str, &str)], labels: &[(&str, &str)]) {
        for line in &mut self.lines {
            if line.len() != 1 {
                continue;
            }
            let text = &mut line[0].text;
            if let Some((from, to)) = sections.iter().find(|(from, _)| text.starts_with(from)) {
                *text = format!("{to}{}", &text[from.len()..]);
                continue;
            }
            if let Some((from, to)) = labels.iter().find(|(from, _)| text.starts_with(from)) {
                *text = format!("{to}{}", &text[from.len()..]);
                continue;
            }
            if let Some(index) = text.find("  ") {
                let label = &text[..index];
                if let Some((_, to)) = labels.iter().find(|(from, _)| *from == label) {
                    *text = format!("{to}{}", &text[index..]);
                }
            }
        }
    }
    pub fn render(&self, colored: bool) -> String {
        self.lines
            .iter()
            .map(|line| {
                let mut out = String::new();
                for span in line {
                    let text = if self.ascii {
                        ascii_text(&span.text)
                    } else {
                        span.text.clone()
                    };
                    if colored && !matches!(span.tone, RichTone::Body) {
                        out.push_str(&sgr(span.tone));
                        out.push_str(&text);
                        out.push_str("\x1b[0m");
                    } else {
                        out.push_str(&text);
                    }
                }
                out.trim_end().to_owned()
            })
            .collect::<Vec<_>>()
            .join("\n")
            .trim_end()
            .to_owned()
    }
}

/// Write an already-laid-out rich report. The renderer must have sanitized raw
/// values before constructing spans; this boundary intentionally does not feed
/// trusted ANSI back through the legacy string sanitizer.
pub fn present_rich_report(
    stream: ReportStream,
    rendered: &str,
    plain: bool,
    workflow_context: bool,
) -> io::Result<()> {
    if crate::is_quiet() {
        return Ok(());
    }
    let terminal = match stream {
        ReportStream::Stdout => io::stdout().is_terminal(),
        ReportStream::Stderr => io::stderr().is_terminal(),
    };
    let colored = !plain && crate::color_enabled(stream);
    let mut output: Box<dyn Write> = match stream {
        ReportStream::Stdout => Box::new(io::stdout().lock()),
        ReportStream::Stderr => Box::new(io::stderr().lock()),
    };
    if terminal && !plain {
        if workflow_context
            || std::env::var("JERRY_CLI_REPORT_CONTEXT").as_deref() == Ok("workflow")
        {
            writeln!(
                output,
                "{}\n{}\n{}",
                workflow::blank(colored),
                workflow::block(rendered, colored),
                workflow::ending(
                    &crate::locale::choose("View complete", "本次查看完成"),
                    crate::Tone::Success,
                    colored
                )
            )?;
            return output.flush();
        }
        output.write_all(b"\n")?;
        output.write_all(workflow::block(rendered, colored).as_bytes())?;
    } else {
        output.write_all(rendered.as_bytes())?;
    }
    if !rendered.ends_with('\n') {
        output.write_all(b"\n")?;
    }
    output.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_rich_output_has_no_ansi_and_sanitizes_controls_before_width() {
        let mut report = RichReport::new("JIP", 20, false);
        report.rich_line(&[
            Span::new("风险\x1b[31m\u{202e}", RichTone::Failure),
            Span::new(" · 55", RichTone::Body),
        ]);
        let plain = report.plain();
        assert!(!plain.contains('\x1b') && !plain.contains('\u{202e}'));
        assert!(plain.contains("[31m"));
        assert!(
            plain
                .lines()
                .all(|line| { UnicodeWidthStr::width(line) <= 20 })
        );
    }

    #[test]
    fn wrapping_keeps_a_styled_word_and_combining_mark_together() {
        let spans = [
            Span::new("foo ab", RichTone::Body),
            Span::new("cde\u{301}", RichTone::Success),
        ];
        let lines = wrap_spans(&spans, 8, false);
        let text = "12345678  ABCDEFGH";
        assert_eq!(wrapped_ranges(text, 8), [0..8, 10..18]);
        assert_eq!(lines[0], [Span::new("foo ", RichTone::Body)]);
        assert_eq!(
            lines[1],
            [
                Span::new("ab", RichTone::Body),
                Span::new("cde\u{301}", RichTone::Success)
            ]
        );
    }

    #[test]
    fn color_is_applied_only_at_rich_render_and_body_stays_default() {
        let mut report = RichReport::new("JIP", 40, false);
        report.rich_line(&[
            Span::new("label ", RichTone::Body),
            Span::new("PASS", RichTone::Success),
            Span::new(" UNKNOWN", RichTone::Unknown),
        ]);
        let plain = report.plain();
        assert!(!plain.contains('\x1b'));
        let colored = report.render(true);
        let expected_success = sgr(RichTone::Success);
        assert!(expected_success.starts_with("\x1b["));
        assert!(colored.contains(&format!("label {expected_success}PASS\x1b[0m")));
        assert!(colored.contains("\x1b[0m"));
        assert!(!colored.contains("\x1b[37m"));
    }

    #[test]
    fn meter_tone_mapping_is_total_and_derived_roles_are_available() {
        for tone in [
            MeterTone::Neutral,
            MeterTone::Progress,
            MeterTone::Success,
            MeterTone::Caution,
            MeterTone::Warning,
            MeterTone::Elevated,
            MeterTone::Failure,
            MeterTone::Unknown,
        ] {
            let _ = RichTone::from_meter(tone);
        }
        assert_eq!(RichTone::from_meter(MeterTone::Neutral), RichTone::Body);
        assert_eq!(RichTone::from_meter(MeterTone::Failure), RichTone::Failure);
    }

    #[test]
    fn fields_and_tables_keep_lossless_narrow_geometry() {
        let mut report = RichReport::new("JIP", 24, false);
        report.fields(&[
            ("Provider".into(), "IP2Location".into()),
            ("风险分".into(), "33 / 100".into()),
        ]);
        report.table(&report::Table::new(
            vec!["Source".into(), "Value".into()],
            vec![vec!["ipapi.is".into(), "UNKNOWN".into()]],
        ));
        let text = report.plain();
        assert!(text.contains("IP2Location") && text.contains("UNKNOWN"));
        assert!(text.lines().all(|line| UnicodeWidthStr::width(line) <= 24));
    }
}

//! Shared frame-free report geometry. All widths are terminal display cells;
//! values remain lossless in narrow output. No I/O, platform or product actions.
use crate::{sanitize, sanitize_multiline};
use unicode_width::UnicodeWidthStr;

fn display(text: &str, ascii: bool) -> String {
    if ascii {
        text.replace('·', "|")
            .replace('≠', "!=")
            .replace('→', "->")
            .replace('─', "-")
            .replace('…', "...")
    } else {
        text.to_owned()
    }
}

pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    for line in sanitize_multiline(text).split('\n') {
        let mut out = String::new();
        for c in line.chars() {
            let next = format!("{out}{c}");
            if !out.is_empty() && UnicodeWidthStr::width(next.as_str()) > width {
                lines.push(std::mem::take(&mut out));
            }
            out.push(c);
        }
        lines.push(out);
    }
    lines
}
pub fn pad(text: &str, width: usize, right: bool) -> String {
    let text = sanitize(text);
    let spaces = " ".repeat(width.saturating_sub(UnicodeWidthStr::width(text.as_str())));
    if right {
        format!("{spaces}{text}")
    } else {
        format!("{text}{spaces}")
    }
}
pub fn field_rows(rows: &[(String, String)], width: usize) -> Vec<String> {
    field_rows_with(rows, width, wrap)
}

pub(super) fn field_rows_with(
    rows: &[(String, String)],
    width: usize,
    wrap: fn(&str, usize) -> Vec<String>,
) -> Vec<String> {
    let width = width.max(8);
    let key_width = rows
        .iter()
        .map(|(k, _)| UnicodeWidthStr::width(sanitize(k).as_str()))
        .max()
        .unwrap_or(0);
    let mut lines = vec![];
    for (key, value) in rows {
        if key_width + 2 + 8 > width {
            lines.extend(wrap(key, width));
            lines.extend(
                wrap(value, width.saturating_sub(2))
                    .into_iter()
                    .map(|v| format!("  {v}")),
            );
        } else {
            // Give long source URLs the complete physical line when possible.
            if value.starts_with("https://")
                && UnicodeWidthStr::width(value.as_str()) > width - key_width - 2
                && UnicodeWidthStr::width(value.as_str()) <= width
            {
                lines.push(sanitize(key));
                lines.push(sanitize(value));
                continue;
            }
            let values = wrap(value, width - key_width - 2);
            for (i, value) in values.iter().enumerate() {
                lines.push(format!(
                    "{}  {value}",
                    pad(if i == 0 { key } else { "" }, key_width, false)
                ));
            }
        }
    }
    lines
}
#[derive(Clone, Debug)]
pub struct Table {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    widths: Option<Vec<usize>>,
    right: Vec<usize>,
}
impl Table {
    pub fn new(headers: Vec<String>, rows: Vec<Vec<String>>) -> Self {
        Self {
            headers,
            rows,
            widths: None,
            right: vec![],
        }
    }
    pub fn widths(mut self, widths: Vec<usize>) -> Self {
        self.widths = Some(widths);
        self
    }
    pub fn right(mut self, columns: Vec<usize>) -> Self {
        self.right = columns;
        self
    }
    pub fn render(&self, width: usize, ascii: bool) -> Vec<String> {
        if ascii {
            return Self {
                headers: self.headers.iter().map(|s| display(s, true)).collect(),
                rows: self
                    .rows
                    .iter()
                    .map(|r| r.iter().map(|s| display(s, true)).collect())
                    .collect(),
                widths: self.widths.clone(),
                right: self.right.clone(),
            }
            .render(width, false);
        }
        let count = self.headers.len();
        if count == 0 {
            return vec![];
        }
        let widths = (0..count)
            .map(|i| {
                let content = std::iter::once(&self.headers)
                    .chain(self.rows.iter())
                    .filter_map(|r| r.get(i))
                    .map(|v| UnicodeWidthStr::width(sanitize(v).as_str()))
                    .max()
                    .unwrap_or(0);
                self.widths
                    .as_ref()
                    .and_then(|ws| ws.get(i))
                    .copied()
                    .unwrap_or(content)
                    .max(content)
            })
            .collect::<Vec<_>>();
        if widths.iter().sum::<usize>() + 2 * count.saturating_sub(1) <= width {
            std::iter::once(&self.headers)
                .chain(self.rows.iter())
                .map(|row| {
                    if row.iter().all(String::is_empty) {
                        return String::new();
                    }
                    (0..count)
                        .map(|i| {
                            pad(
                                row.get(i).map(String::as_str).unwrap_or(""),
                                widths[i],
                                self.right.contains(&i),
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("  ")
                        .trim_end()
                        .to_owned()
                })
                .collect()
        } else {
            let mut out = vec![];
            for row in &self.rows {
                if row.iter().all(String::is_empty) {
                    if out.last().is_some_and(|s: &String| !s.is_empty()) {
                        out.push(String::new());
                    }
                    continue;
                }
                if row.iter().skip(1).all(String::is_empty) {
                    out.push(String::new());
                    out.extend(wrap(row.first().map(String::as_str).unwrap_or(""), width));
                    continue;
                }
                if !out.is_empty() {
                    out.push(String::new());
                }
                out.extend(field_rows(
                    &self
                        .headers
                        .iter()
                        .cloned()
                        .zip(row.iter().cloned())
                        .collect::<Vec<_>>(),
                    width,
                ));
            }
            out
        }
    }
}
#[derive(Clone, Debug)]
pub struct Report {
    lines: Vec<String>,
    pending_fields: Vec<(String, String)>,
    width: usize,
    ascii: bool,
}
impl Report {
    pub fn new(title: impl AsRef<str>, width: usize, ascii: bool) -> Self {
        Self {
            lines: wrap(&display(title.as_ref(), ascii), width.max(8)),
            pending_fields: vec![],
            width: width.max(8),
            ascii,
        }
    }
    pub fn context(&mut self, text: impl AsRef<str>) -> &mut Self {
        self.line(text)
    }
    pub fn line(&mut self, text: impl AsRef<str>) -> &mut Self {
        self.flush_fields();
        self.lines
            .extend(wrap(&display(text.as_ref(), self.ascii), self.width));
        self
    }
    pub fn blank(&mut self) -> &mut Self {
        self.flush_fields();
        if self.lines.last().is_some_and(|s| !s.is_empty()) {
            self.lines.push(String::new());
        }
        self
    }
    pub fn section(&mut self, title: impl AsRef<str>) -> &mut Self {
        self.blank();
        self.line(title)
    }
    pub fn fields(&mut self, rows: &[(String, String)]) -> &mut Self {
        // Consecutive calls are one visual block, even if different product
        // adapters supplied its fields. Measure the complete block once.
        self.pending_fields.extend(
            rows.iter()
                .map(|(k, v)| (display(k, self.ascii), display(v, self.ascii))),
        );
        self
    }
    pub fn table(&mut self, table: &Table) -> &mut Self {
        self.flush_fields();
        self.lines.extend(table.render(self.width, self.ascii));
        self
    }
    pub fn finish(&self) -> String {
        // A snapshot must neither consume pending rows nor duplicate them if a
        // caller finishes twice or adds another field before the next boundary.
        let mut lines = self.lines.clone();
        lines.extend(field_rows(&self.pending_fields, self.width));
        lines.join("\n").trim_end().to_owned()
    }
    fn flush_fields(&mut self) {
        let fields = std::mem::take(&mut self.pending_fields);
        self.lines.extend(field_rows(&fields, self.width));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fields_use_display_cells_and_longest_label() {
        let out = field_rows(
            &[
                ("当前会话".into(), "one".into()),
                ("HTTPS_PROXY / https_proxy".into(), "two".into()),
            ],
            90,
        );
        let positions = out
            .iter()
            .map(|s| {
                UnicodeWidthStr::width(
                    s.split(if s.ends_with("one") { "one" } else { "two" })
                        .next()
                        .unwrap(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(positions, [27, 27]);
    }
    #[test]
    fn narrow_tables_do_not_drop_wsl_or_long_values() {
        let table = Table::new(
            vec![
                "MODULE".into(),
                "WINDOWS CI".into(),
                "LINUX CI".into(),
                "WSL CI".into(),
            ],
            vec![vec![
                "hermes-integration".into(),
                "FAIL".into(),
                "STALE".into(),
                "BLOCKED".into(),
            ]],
        );
        for width in [30, 50, 80, 100] {
            let lines = table.render(width, false);
            assert!(
                lines
                    .iter()
                    .all(|s| UnicodeWidthStr::width(s.as_str()) <= width)
            );
            let out = lines.join("\n");
            assert!(out.contains("BLOCKED") && out.contains("FAIL"));
        }
    }
    #[test]
    fn reports_have_one_blank_between_sections_and_no_frame() {
        let mut report = Report::new("JDOT / STATUS", 80, false);
        report
            .section("Versions")
            .fields(&[("版本".into(), "0.9.0".into())]);
        report.section("CI").line("FAIL");
        let out = report.finish();
        assert!(out.contains("\n\nVersions\n"));
        assert!(!out.contains('│'));
        assert!(!out.contains("\x1b"));
    }
    #[test]
    fn consecutive_field_calls_share_one_visual_column_until_a_boundary() {
        let mut report = Report::new("Facts", 80, false);
        report.fields(&[("Policy".into(), "one".into())]);
        report.fields(&[("桌面来源".into(), "three".into())]);
        let before = report.finish();
        assert_eq!(report.finish(), before);
        // Finishing is a snapshot, not a block boundary. A later long label
        // still aligns the earlier fields and does not append them twice.
        report.fields(&[("Desktop source".into(), "two".into())]);
        let pending = report.finish();
        let rows = pending.lines().skip(1).collect::<Vec<_>>();
        assert_eq!(rows.len(), 3);
        for (row, value) in rows.iter().zip(["one", "three", "two"]) {
            assert_eq!(UnicodeWidthStr::width(row.split(value).next().unwrap()), 16);
        }
        report.blank().fields(&[("Mode".into(), "last".into())]);
        let finished = report.finish();
        assert_eq!(
            finished,
            "Facts\nPolicy          one\n桌面来源        three\nDesktop source  two\n\nMode  last"
        );
        assert_eq!(report.finish(), finished);
        report
            .line("Boundary")
            .fields(&[("A".into(), "end".into())]);
        assert!(report.finish().ends_with("Mode  last\nBoundary\nA  end"));
    }
    #[test]
    fn narrow_pending_fields_remain_lossless_and_table_flushes_them() {
        let mut report = Report::new("Facts", 16, false);
        report.fields(&[("Policy".into(), "one".into())]);
        report.fields(&[("Desktop source".into(), "two".into())]);
        report.table(&Table::new(
            vec!["Result".into()],
            vec![vec!["FAIL".into()]],
        ));
        let out = report.finish();
        assert_eq!(
            out,
            "Facts\nPolicy\n  one\nDesktop source\n  two\nResult\nFAIL"
        );
        assert!(out.lines().all(|line| UnicodeWidthStr::width(line) <= 16));
        report
            .context("Next")
            .fields(&[("A".into(), "three".into())]);
        assert!(report.finish().ends_with("FAIL\nNext\nA  three"));
    }
}

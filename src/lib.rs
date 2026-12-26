//! Thin product presentation shared by JDOT and JCodex. No product actions,
//! subprocesses, account access, or runtime backend selection. Locale preferences
//! are changed only by the explicitly invoked locale command.
#![forbid(unsafe_code)]

pub mod locale;
pub mod operation;
pub mod preferences;
pub mod report;
pub mod rich;
mod theme;
pub mod theme_config;
pub mod ui_settings;
pub mod workflow;

pub use operation::OperationProgress;
pub use rich::{RichReport, RichTone, Span, present_rich_report};
use std::io::{self, IsTerminal, Write};
pub use terminal_ui_cliclack::{
    Choice, ColorLevel, Locale, MeterBand, MeterCharset, MeterError, MeterLayout, MeterProjection,
    MeterScale, MeterScaleKind, MeterSpan, MeterSpec, MeterTone, MeterValue, PromptError,
    PromptOutcome, PromptTheme, layout_meter, project_meter, visible_text,
};
pub use terminal_ui_contract::table::TableColumn;

/// Human presentation only. This never changes validation, intent or JSON data.
pub fn is_quiet() -> bool {
    quiet_value(std::env::var("JERRY_CLI_PRESENTATION").ok().as_deref())
}
fn quiet_value(value: Option<&str>) -> bool {
    value == Some("quiet")
}

fn display_control(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{061c}' | '\u{200b}' | '\u{200e}' | '\u{200f}'
            | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
}

/// Safe single-line display text. This does not normalize identifiers or input.
pub fn sanitize(value: &str) -> String {
    value
        .chars()
        .map(|c| if display_control(c) { ' ' } else { c })
        .collect()
}

/// Preserve trusted structural newlines while removing terminal/bidi controls.
pub fn sanitize_multiline(value: &str) -> String {
    value
        .replace("\r\n", "\n")
        .chars()
        .map(|c| {
            if c != '\n' && display_control(c) {
                ' '
            } else {
                c
            }
        })
        .collect()
}

pub fn prompt_capable(stdin: bool, stderr: bool, term: Option<&str>) -> bool {
    stdin && stderr && term != Some("dumb")
}

/// A Shell may pipe only the fixed intent stdout while input/stderr remain TTYs.
pub fn can_prompt() -> bool {
    prompt_capable(
        io::stdin().is_terminal(),
        io::stderr().is_terminal(),
        std::env::var("TERM").ok().as_deref(),
    )
}

/// Implicit menus additionally require stdout to be a terminal. Explicit data,
/// JSON, plain and redirected commands never acquire a prompt session.
pub fn prefer_menu(json: bool, plain: bool, has_words: bool) -> bool {
    !json && !plain && !has_words && io::stdout().is_terminal() && can_prompt()
}

/// Discover the actual stdout terminal width through console's platform adapter,
/// without requiring an exported COLUMNS variable. Unknown width uses 80 cells.
pub fn terminal_width() -> usize {
    let columns = console::Term::stdout().size().1;
    usize::from(if columns == 0 { 80 } else { columns }).max(30)
}

/// Compare the edited, submitted text buffer without trimming, normalization or
/// folding. Vendor editing keys and ignored raw keys are not submitted characters.
pub fn exact_confirmation(value: &str, expected: &str) -> bool {
    !expected.is_empty() && !value.chars().any(display_control) && value == expected
}

fn confirmation_outcome(outcome: PromptOutcome<String>, expected: &str) -> PromptOutcome<bool> {
    match outcome {
        PromptOutcome::Submitted(value) => {
            PromptOutcome::Submitted(exact_confirmation(&value, expected))
        }
        PromptOutcome::Cancelled => PromptOutcome::Cancelled,
        PromptOutcome::Error(error) => PromptOutcome::Error(error),
    }
}

pub struct PromptSession {
    inner: terminal_ui_cliclack::PromptSession,
}

impl PromptSession {
    pub fn new(theme: PromptTheme) -> Result<Self, PromptError> {
        let inner = terminal_ui_cliclack::PromptSession::new(theme)?;
        // TUC retains its presentation owner/raw-mode guard. Its Drop restores
        // cursor, theme and previous console color policy on all outcomes.
        theme::install(theme);
        Ok(Self { inner })
    }

    pub fn select<T: Clone + Eq>(
        &mut self,
        prompt: &str,
        choices: &[Choice<T>],
        default: &T,
    ) -> PromptOutcome<T> {
        let choices = choices
            .iter()
            .map(|choice| Choice {
                id: choice.id.clone(),
                label: sanitize(&choice.label),
                description: sanitize(&choice.description),
                disabled: choice.disabled,
            })
            .collect::<Vec<_>>();
        self.inner.select(&sanitize(prompt), &choices, default)
    }

    pub fn multiselect<T: Clone + Eq>(
        &mut self,
        prompt: &str,
        choices: &[Choice<T>],
        defaults: &[T],
        required: bool,
    ) -> PromptOutcome<Vec<T>> {
        let choices = choices
            .iter()
            .map(|choice| Choice {
                id: choice.id.clone(),
                label: sanitize(&choice.label),
                description: sanitize(&choice.description),
                disabled: choice.disabled,
            })
            .collect::<Vec<_>>();
        self.inner
            .multiselect(&sanitize(prompt), &choices, defaults, required)
    }

    pub fn input(&mut self, prompt: &str, default: &str, required: bool) -> PromptOutcome<String> {
        match self
            .inner
            .input(&sanitize(prompt), &sanitize(default), required)
        {
            PromptOutcome::Submitted(value) if value.chars().any(display_control) => {
                // Never clean controls in the submitted buffer into an accepted
                // identifier or YES. Raw keys may already have been handled as edits.
                PromptOutcome::Error(PromptError::Io(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Input contains display controls",
                )))
            }
            outcome => outcome,
        }
    }

    pub fn confirm(&mut self, prompt: &str, default: bool) -> PromptOutcome<bool> {
        self.inner.confirm(&sanitize(prompt), default)
    }

    /// Require an exact edited, submitted buffer. Cliclack retains its standard
    /// line editing/cancellation; this is not an audit of every raw input byte.
    pub fn typed_confirm(&mut self, prompt: &str, expected: &str) -> PromptOutcome<bool> {
        if expected.is_empty() || expected.chars().any(display_control) {
            return PromptOutcome::Error(PromptError::InvalidChoices);
        }
        // Inspect the delivered submitted buffer without the generic text-input
        // adapter converting invalid display characters into an I/O error. A
        // visible or invisible mismatch is an explicit declined confirmation;
        // actual terminal/UTF-16 I/O failures still propagate unchanged.
        confirmation_outcome(self.inner.input(&sanitize(prompt), "", true), expected)
    }

    pub fn info(&mut self, message: &str) -> io::Result<()> {
        cliclack::log::info(sanitize(message))
    }

    pub fn warning(&mut self, message: &str) -> io::Result<()> {
        cliclack::log::warning(sanitize(message))
    }

    pub fn progress(&mut self, message: &str, length: u64) -> PromptProgress<'_> {
        PromptProgress {
            inner: self.inner.progress(&sanitize(message), length),
        }
    }
}

pub struct PromptProgress<'a> {
    inner: terminal_ui_cliclack::PromptProgress<'a>,
}
impl PromptProgress<'_> {
    pub fn advance(&self, amount: u64) {
        self.inner.advance(amount)
    }
    pub fn finish(self, message: &str) {
        self.inner.finish(&sanitize(message))
    }
}

/// A single response retains Jerry's report geometry. The outer rail is applied
/// at the stream boundary; product rows and machine output remain unchanged.
pub fn format_human(title: &str, body: &str, colored: bool) -> String {
    let body = sanitize_multiline(body);
    if !colored {
        return body;
    }
    body.lines()
        .map(|line| {
            let trimmed = line.trim();
            if title == "Jerry CLI / HELP" {
                if matches!(
                    trimmed,
                    "Main entries"
                        | "主入口"
                        | "Topics"
                        | "主题"
                        | "Preferences"
                        | "显示设置"
                        | "Compatibility aliases"
                        | "兼容别名"
                ) || (trimmed.contains(" / ") && !line.starts_with(' '))
                {
                    return paint(line, Tone::Progress, true);
                }
                if let Some((key, detail)) = line.split_once("  ")
                    && !key.is_empty()
                {
                    return format!("{}  {detail}", paint(key, Tone::Heading, true));
                }
                if line.starts_with('j') {
                    return paint(line, Tone::Heading, true);
                }
            }
            if trimmed.starts_with('!') {
                return paint(line, Tone::Warning, true);
            }
            if line == title
                || line.starts_with("JDOT /")
                || line.starts_with("PROXY /")
                || trimmed.starts_with("MODULE ")
                || [
                    "模块 ",
                    "PLATFORM ",
                    "平台 ",
                    "TARGET ",
                    "目标 ",
                    "ENDPOINT ",
                    "端点 ",
                    "PORT ",
                    "端口 ",
                    "命令 ",
                    "COMMAND ",
                    "Variable ",
                    "变量 ",
                    "Path ",
                    "路径 ",
                    "Endpoint ",
                    "端点 ",
                ]
                .iter()
                .any(|p| trimmed.starts_with(p))
                || matches!(
                    trimmed,
                    "CORE"
                        | "TOOLS"
                        | "INTEGRATIONS"
                        | "VERSIONS"
                        | "CI VALIDATION"
                        | "核心"
                        | "工具"
                        | "集成"
                        | "版本"
                        | "CI 验证"
                        | "命令"
                        | "环境变量"
                        | "Commands"
                        | "Environment"
                        | "Compatibility"
                        | "兼容入口"
                        | "Options and boundaries"
                        | "选项与边界"
                        | "ENTRY"
                        | "QUERY"
                        | "PREFERENCES"
                        | "PLAN"
                        | "OUTPUT"
                        | "入口"
                        | "查询"
                        | "偏好设置"
                        | "计划"
                        | "输出"
                        | "部署核验"
                        | "命令与来源"
                        | "DEPLOYMENT"
                        | "COMMANDS AND SOURCES"
                        | "Environment variables"
                        | "Desktop configuration · observed"
                        | "桌面配置 · 仅观测"
                        | "Current selection · observation only"
                        | "当前选择 · 仅观测"
                        | "Candidates · offline observation"
                        | "候选 · 离线观测"
                        | "Connectivity checks"
                        | "连通性检查"
                        | "Benchmark plan"
                        | "测速计划"
                        | "Benchmark results"
                        | "测速结果"
                        | "Best measured candidate"
                        | "最佳实测候选"
                        | "Egress information"
                        | "出口信息"
                        | "WSL session"
                        | "WSL 会话"
                )
            {
                return paint(line, Tone::Heading, true);
            }
            let mut out = String::new();
            let mut start = 0;
            for (index, c) in line.char_indices() {
                if c.is_whitespace() {
                    out.push_str(&status_word(&line[start..index]));
                    out.push(c);
                    start = index + c.len_utf8();
                }
            }
            out.push_str(&status_word(&line[start..]));
            out
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[derive(Clone, Copy, Debug)]
pub enum Tone {
    Body,
    Heading,
    Success,
    Warning,
    Failure,
    Progress,
}

#[cfg(test)]
fn tone_sgr_for(tone: Tone, depth: u16) -> String {
    let role = match tone {
        Tone::Body => return String::new(),
        Tone::Heading => "heading",
        Tone::Success => "success",
        Tone::Warning => "warning",
        Tone::Failure => "failure",
        Tone::Progress => "progress",
    };
    theme_config::sgr_for("mist", role, depth)
}
pub fn tone_sgr(tone: Tone) -> String {
    let role = match tone {
        Tone::Body => return String::new(),
        Tone::Heading => "heading",
        Tone::Success => "success",
        Tone::Warning => "warning",
        Tone::Failure => "failure",
        Tone::Progress => "progress",
    };
    theme_config::sgr(role)
}
/// PowerShell uses the same semantic accents without changing its output streams.
pub fn shell_palette() -> serde_json::Value {
    serde_json::json!({"Cyan":tone_sgr(Tone::Heading),"DarkCyan":tone_sgr(Tone::Progress),
        "Green":tone_sgr(Tone::Success),"Yellow":tone_sgr(Tone::Warning),
        "DarkYellow":tone_sgr(Tone::Warning),"Red":tone_sgr(Tone::Failure),"Gray":"",
        "Blue":tone_sgr(Tone::Progress),"White":theme_config::sgr("title"),"DarkGray":theme_config::sgr("muted")})
}

/// Color only explicit semantic spans. Ordinary text inherits the terminal's
/// foreground; no fixed white, gray, dim, or global color policy is installed.
pub fn paint(text: &str, tone: Tone, colored: bool) -> String {
    let text = sanitize(text);
    if colored && !matches!(tone, Tone::Body) {
        format!("{}{text}\x1b[0m", tone_sgr(tone))
    } else {
        text
    }
}
fn status_word(word: &str) -> String {
    let tone = match word.trim_end_matches('*') {
        "PASS" => Tone::Success,
        "FAIL" | "BLOCKED" => Tone::Failure,
        "PARTIAL" | "CANCELLED" => Tone::Warning,
        "QUEUED" | "RUNNING" => Tone::Progress,
        _ => Tone::Body,
    };
    paint(word, tone, true)
}

#[derive(Clone, Copy)]
pub enum ReportStream {
    Stdout,
    Stderr,
}
pub fn stderr_width() -> usize {
    let width = console::Term::stderr().size().1;
    usize::from(if width == 0 { 80 } else { width }).max(30)
}
/// Reserve the workflow prefix before any fields/tables are measured.
pub fn content_width(width: usize, stream: ReportStream) -> usize {
    let terminal = match stream {
        ReportStream::Stdout => io::stdout().is_terminal(),
        ReportStream::Stderr => io::stderr().is_terminal(),
    };
    if terminal {
        workflow::content_width(width)
    } else {
        width
    }
}
pub fn report_width(stream: ReportStream) -> usize {
    let width = match stream {
        ReportStream::Stdout => terminal_width(),
        ReportStream::Stderr => stderr_width(),
    };
    content_width(width, stream)
}
pub fn color_enabled(stream: ReportStream) -> bool {
    let tty = match stream {
        ReportStream::Stdout => io::stdout().is_terminal(),
        ReportStream::Stderr => io::stderr().is_terminal(),
    };
    tty && std::env::var_os("NO_COLOR").is_none() && std::env::var("TERM").as_deref() != Ok("dumb")
}
pub fn present_report(
    stream: ReportStream,
    title: &str,
    body: &str,
    plain: bool,
) -> io::Result<()> {
    present_report_with_context(stream, title, body, plain, false)
}

/// Explicit workflow composition without changing process environment. The
/// compatibility environment context and explicit request combine once; a
/// redirected stream remains a plain report, and quiet remains presentation-only.
pub fn present_report_with_context(
    stream: ReportStream,
    title: &str,
    body: &str,
    plain: bool,
    workflow: bool,
) -> io::Result<()> {
    if is_quiet() {
        return Ok(());
    }
    let title = sanitize(title);
    let body = sanitize_multiline(body);
    let report = if title.is_empty() || body.starts_with(&title) || body.starts_with("JDOT /") {
        body
    } else {
        format!("{title}\n\n{body}")
    };
    let terminal = match stream {
        ReportStream::Stdout => io::stdout().is_terminal(),
        ReportStream::Stderr => io::stderr().is_terminal(),
    };
    let report = if terminal && !plain {
        report::wrap(&report, report_width(stream)).join("\n")
    } else {
        report
    };
    let rendered = format_human(&title, &report, !plain && color_enabled(stream));
    let mut output: Box<dyn Write> = match stream {
        ReportStream::Stdout => Box::new(io::stdout().lock()),
        ReportStream::Stderr => Box::new(io::stderr().lock()),
    };
    if terminal
        && !plain
        && (workflow || std::env::var("JERRY_CLI_REPORT_CONTEXT").as_deref() == Ok("workflow"))
    {
        let colored = !plain && color_enabled(stream);
        writeln!(
            output,
            "{}\n{}\n{}",
            workflow::blank(colored),
            workflow::block(&rendered, colored),
            workflow::ending(
                &locale::choose("View complete", "本次查看完成"),
                Tone::Success,
                colored
            )
        )?;
        return output.flush();
    }
    if terminal {
        output.write_all(b"\n")?;
    }
    let rendered = if terminal && !plain {
        workflow::block(&rendered, color_enabled(stream))
    } else {
        rendered
    };
    output.write_all(rendered.as_bytes())?;
    if !rendered.ends_with('\n') {
        output.write_all(b"\n")?;
    }
    output.flush()
}

/// Static stdout report. JSON/private intent writers never call this function.
pub fn present_human(title: &str, body: &str, plain: bool) -> io::Result<()> {
    present_report(ReportStream::Stdout, title, body, plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directory_accents_keys_and_sections_without_painting_descriptions() {
        let body = "Main entries\njdot  Inspect local status";
        let rendered = format_human("Jerry CLI / HELP", body, true);
        assert!(rendered.contains(&paint("Main entries", Tone::Progress, true)));
        assert!(rendered.contains(&format!(
            "{}  Inspect local status",
            paint("jdot", Tone::Heading, true)
        )));
        assert_eq!(format_human("Jerry CLI / HELP", body, false), body);
    }

    #[test]
    fn semantic_palette_has_three_depths_and_never_sets_body_foreground() {
        for depth in [16, 256, 24] {
            assert!(tone_sgr_for(Tone::Body, depth).is_empty());
            let accent = tone_sgr_for(Tone::Heading, depth);
            assert!(accent.starts_with("\x1b[") && accent.ends_with('m'));
        }
        assert_eq!(tone_sgr_for(Tone::Heading, 16), "\x1b[96m");
        assert_eq!(tone_sgr_for(Tone::Heading, 256), "\x1b[38;5;116m");
        assert_eq!(tone_sgr_for(Tone::Heading, 24), "\x1b[38;2;137;205;229m");
    }

    #[test]
    fn quiet_is_an_explicit_presentation_mode_only() {
        assert!(quiet_value(Some("quiet")));
        for value in [None, Some(""), Some("false"), Some("Quiet"), Some(" quiet")] {
            assert!(!quiet_value(value));
        }
    }

    #[test]
    fn single_response_keeps_jerry_layout_without_a_note_frame() {
        let report = format_human("JDOT", "JDOT / MODULES\n  core PASS", true);
        for glyph in ['┌', '┐', '└', '┘', '│', '├', '┤'] {
            assert!(
                !report.contains(glyph),
                "single response acquired {glyph}: {report}"
            );
        }
        assert!(report.contains("JDOT / MODULES"));
        assert!(report.contains("core"));
    }

    #[test]
    fn labels_drop_controls_without_normalizing_unicode() {
        assert_eq!(
            sanitize("终端-e\u{301}🚀\x1b[31m\nYES\u{202e}"),
            "终端-e\u{301}🚀 [31m YES "
        );
        assert_eq!(
            sanitize_multiline("first\r\nsecond\t\x1b"),
            "first\nsecond  "
        );
        assert_eq!(sanitize("👩\u{200d}💻"), "👩\u{200d}💻");
    }

    #[test]
    fn submitted_buffer_exact_yes_cannot_be_manufactured_by_sanitizing() {
        assert!(exact_confirmation("YES", "YES"));
        for value in [
            "yes",
            " YES",
            "YES ",
            "YES\0",
            "Y\u{200b}ES",
            "ＹＥＳ",
            "",
            "YES\n",
        ] {
            assert!(!exact_confirmation(value, "YES"), "{value:?}");
        }
        assert!(!exact_confirmation("", ""));
    }

    #[test]
    fn delivered_invisible_buffer_declines_but_terminal_errors_remain_errors() {
        for value in [
            "yes",
            " YES",
            "YES ",
            "Y\u{200b}ES",
            "Y\u{202e}ES",
            "YES\u{feff}",
        ] {
            assert!(matches!(
                confirmation_outcome(PromptOutcome::Submitted(value.into()), "YES"),
                PromptOutcome::Submitted(false)
            ));
        }
        assert!(matches!(
            confirmation_outcome(PromptOutcome::Submitted("YES".into()), "YES"),
            PromptOutcome::Submitted(true)
        ));
        assert!(matches!(
            confirmation_outcome(PromptOutcome::Cancelled, "YES"),
            PromptOutcome::Cancelled
        ));
        let error = io::Error::new(io::ErrorKind::InvalidData, "synthetic UTF-16 I/O failure");
        assert!(
            matches!(confirmation_outcome(PromptOutcome::Error(PromptError::Io(error)), "YES"), PromptOutcome::Error(PromptError::Io(error)) if error.kind() == io::ErrorKind::InvalidData)
        );
        assert!(matches!(
            confirmation_outcome(PromptOutcome::Error(PromptError::NotTerminal), "YES"),
            PromptOutcome::Error(PromptError::NotTerminal)
        ));
    }

    #[test]
    fn no_prompt_for_missing_terminal_or_dumb_terminal() {
        for (stdin, stderr, term, expected) in [
            (true, true, None, true),
            (false, true, None, false),
            (true, false, None, false),
            (true, true, Some("dumb"), false),
        ] {
            assert_eq!(prompt_capable(stdin, stderr, term), expected);
        }
    }

    #[test]
    fn unframed_machine_capture_is_static_sanitized_text() {
        assert_eq!(format_human("ignored", "table\nrow", false), "table\nrow");
        assert_eq!(format_human("ignored", "x\x1b[31m", false), "x [31m");
    }
}

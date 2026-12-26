//! Bounded, presentation-only waiting feedback for synchronous operations.
//!
//! Cliclack supplies its existing 100ms ticker; no product work, input/raw mode,
//! process, network or signal handler is owned here. Callers must complete their
//! qualification before starting feedback, and supply only real stage/count data.
//! Drop clears a live spinner on normal returns and panic unwinding. Process
//! abort, default Ctrl+C termination and OS kills do not run Rust destructors;
//! those paths are not claimed as graceful cancellation or successful cleanup.
use crate::{ReportStream, Tone, color_enabled, locale, paint, report, sanitize, workflow};
use cliclack::{Theme, ThemeState};
use console::Style;
use std::io::{self, IsTerminal, Write};
use std::sync::atomic::{AtomicBool, Ordering};

// Cliclack themes are process-global. Suppress nested animation instead of
// allowing two tickers to race over stderr or change each other's theme.
static ANIMATION_OWNER: AtomicBool = AtomicBool::new(false);

fn enabled(stderr_tty: bool, term: Option<&str>, quiet: bool) -> bool {
    stderr_tty && term != Some("dumb") && !quiet
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Active,
    Finished,
    Failed,
    Cancelled,
}
impl State {
    fn end(&mut self, next: Self) -> bool {
        if *self != Self::Active {
            return false;
        }
        *self = next;
        true
    }
}

// An operation uses an explicit unframed template rather than cliclack's note
// boxes or progress footer. No body color is set; only the spinner is semantic.
struct OperationTheme;
impl Theme for OperationTheme {
    fn format_progress_start(&self, template: &str, _: bool, _: bool) -> String {
        template.to_owned()
    }
    fn format_progress_message(&self, text: &str) -> String {
        text.to_owned()
    }
    fn format_progress_with_state(&self, text: &str, _: bool, _: bool, _: &ThemeState) -> String {
        text.to_owned()
    }
    fn input_style(&self, _: &ThemeState) -> Style {
        Style::new()
    }
}

fn message_rows(text: &str, width: usize, workflow: bool) -> String {
    let workflow = workflow && crate::ui_settings::enabled();
    let indent = if workflow { "│     " } else { "   " };
    // Both spinner and its continuations consume exactly three cells, plus
    // the optional three-cell workflow rail. Sanitize before measuring cells.
    report::wrap(
        &sanitize(text),
        width.saturating_sub(if workflow { 6 } else { 3 }),
    )
    .into_iter()
    .enumerate()
    .map(|(index, row)| {
        if index == 0 {
            row
        } else {
            format!("\n{indent}{row}")
        }
    })
    .collect::<String>()
}

/// One synchronous operation's stderr feedback. Non-TTY, TERM=dumb and quiet
/// paths do not create a ticker or write any bytes. Stdout is never used.
/// Do not run an interactive PromptSession while this object owns animation.
pub struct OperationProgress {
    spinner: Option<cliclack::ProgressBar>,
    workflow: bool,
    colored: bool,
    width: usize,
    state: State,
    stage: Option<String>,
    owns_animation: bool,
}
impl OperationProgress {
    pub fn new(title: &str, workflow: bool) -> Self {
        let interactive = enabled(
            io::stderr().is_terminal(),
            std::env::var("TERM").ok().as_deref(),
            crate::is_quiet(),
        );
        let owns_animation = interactive
            && ANIMATION_OWNER
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_ok();
        let mut this = Self {
            spinner: None,
            workflow,
            colored: color_enabled(ReportStream::Stderr),
            width: crate::stderr_width(),
            state: State::Active,
            stage: None,
            owns_animation,
        };
        if owns_animation {
            cliclack::set_theme(OperationTheme);
            if workflow {
                this.write(&workflow::line("◆", title, Tone::Heading, this.colored));
            }
            let symbol = if this.colored {
                "{spinner:.cyan}"
            } else {
                "{spinner}"
            };
            let template = format!(
                "{}{symbol}  {{msg}}",
                if workflow {
                    workflow::prefix(false)
                } else {
                    String::new()
                }
            );
            let spinner = cliclack::spinner().with_template(&template);
            spinner.start(message_rows(title, this.width, workflow));
            this.spinner = Some(spinner);
        }
        this
    }

    /// Start a real stage. A previous stage is retained as ordinary text,
    /// without claiming it passed merely because another stage started.
    pub fn stage(&mut self, text: &str) {
        if self.state != State::Active {
            return;
        }
        self.width = crate::stderr_width();
        let safe = sanitize(text);
        if let Some(spinner) = &self.spinner {
            if self.workflow {
                if let Some(previous) = &self.stage {
                    // Commit above the live spinner; never write underneath it.
                    // Cliclack exposes no println API, so clear/recreate first.
                    spinner.clear();
                    self.write(&workflow::detail(previous, self.colored));
                    self.spinner = Some(self.start_spinner(&safe));
                } else {
                    spinner.set_message(message_rows(&safe, self.width, self.workflow));
                }
            } else {
                spinner.set_message(message_rows(&safe, self.width, false));
            }
        }
        self.stage = Some(safe);
    }

    /// Update a stage using observed counts. Invalid counts are not clamped or
    /// promoted to success: the supplied values remain visible as supplied.
    pub fn update(&mut self, text: &str, completed: u64, total: u64) {
        if self.state != State::Active {
            return;
        }
        self.width = crate::stderr_width();
        let text = format!("{} · {completed}/{total}", sanitize(text));
        self.stage = Some(text.clone());
        if let Some(spinner) = &self.spinner {
            spinner.set_message(message_rows(&text, self.width, self.workflow));
        }
    }

    pub fn finish(&mut self, message: &str) {
        self.end(State::Finished, message, Tone::Success);
    }
    pub fn fail(&mut self, message: &str) {
        self.end(State::Failed, message, Tone::Failure);
    }
    pub fn cancel(&mut self, message: &str) {
        self.end(State::Cancelled, message, Tone::Warning);
    }

    fn start_spinner(&self, message: &str) -> cliclack::ProgressBar {
        let symbol = if self.colored {
            "{spinner:.cyan}"
        } else {
            "{spinner}"
        };
        let template = format!(
            "{}{symbol}  {{msg}}",
            if self.workflow {
                workflow::prefix(false)
            } else {
                String::new()
            }
        );
        let spinner = cliclack::spinner().with_template(&template);
        spinner.start(message_rows(message, self.width, self.workflow));
        spinner
    }

    fn end(&mut self, state: State, message: &str, tone: Tone) {
        if !self.state.end(state) {
            return;
        }
        self.clear();
        if self.owns_animation && !message.is_empty() {
            if self.workflow {
                self.write(&workflow::line("◇", message, tone, self.colored));
            } else if state != State::Finished {
                for line in report::wrap(&sanitize(message), self.width) {
                    self.write(&paint(&line, tone, self.colored));
                }
            }
        }
        self.release();
    }
    fn write(&self, text: &str) {
        // Presentation errors must not replace the actual business result.
        let mut stderr = io::stderr().lock();
        let _ = writeln!(stderr, "{text}");
        let _ = stderr.flush();
    }
    fn clear(&mut self) {
        if let Some(spinner) = self.spinner.take() {
            spinner.clear();
        }
    }
    fn release(&mut self) {
        if self.owns_animation {
            crate::theme::install(locale::prompt_theme());
            self.owns_animation = false;
            ANIMATION_OWNER.store(false, Ordering::Release);
        }
    }
}
impl Drop for OperationProgress {
    fn drop(&mut self) {
        self.clear();
        self.release();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use unicode_width::UnicodeWidthStr;

    #[test]
    fn capability_never_animates_quiet_dumb_or_redirected_stderr() {
        assert!(enabled(true, None, false));
        assert!(enabled(true, Some("xterm-256color"), false));
        for tty in [false, true] {
            assert!(!enabled(tty, Some("dumb"), false));
            assert!(!enabled(tty, None, true));
        }
        assert!(!enabled(false, None, false));
    }

    #[test]
    fn terminal_state_is_once_only_and_drop_does_not_invent_success() {
        for outcome in [State::Finished, State::Failed, State::Cancelled] {
            let mut state = State::Active;
            assert!(state.end(outcome));
            assert_eq!(state, outcome);
            assert!(!state.end(State::Finished));
        }
        let operation = OperationProgress {
            spinner: None,
            workflow: false,
            colored: false,
            width: 80,
            state: State::Active,
            stage: None,
            owns_animation: false,
        };
        drop(operation); // No terminal owner, theme change or successful result.
    }

    #[test]
    fn waiting_messages_wrap_cjk_and_controls_before_animation() {
        let source = format!("{} e\u{301}\x1b[31m\n\u{202e}", "阶段".repeat(30));
        for workflow in [false, true] {
            for width in [30, 80] {
                let message = message_rows(&source, width, workflow);
                assert!(!message.contains('\x1b') && !message.contains('\u{202e}'));
                assert!(message.contains("[31m"));
                let mut restored = String::new();
                for (index, row) in message.lines().enumerate() {
                    let overhead = if index == 0 {
                        if workflow { 6 } else { 3 }
                    } else {
                        0
                    };
                    assert!(UnicodeWidthStr::width(row) + overhead <= width, "{row:?}");
                    restored.push_str(if index == 0 {
                        row
                    } else {
                        row.strip_prefix(if workflow { "│     " } else { "   " })
                            .unwrap()
                    });
                }
                assert_eq!(restored, sanitize(&source));
                assert!(!message.contains("\x1b[37m") && !message.contains("\x1b[90m"));
            }
        }
    }

    #[test]
    fn spinner_template_has_no_box_footer_or_body_color() {
        let theme = OperationTheme;
        for template in ["{spinner}  {msg}", "│  {spinner:.cyan}  {msg}"] {
            assert_eq!(
                theme.format_progress_start(template, false, false),
                template
            );
            assert_eq!(theme.format_progress_message("默认 body"), "默认 body");
            assert_eq!(
                theme.format_progress_with_state("", false, false, &ThemeState::Submit),
                ""
            );
            assert_eq!(
                theme
                    .input_style(&ThemeState::Active)
                    .apply_to("body")
                    .force_styling(true)
                    .to_string(),
                "body"
            );
        }
    }
}

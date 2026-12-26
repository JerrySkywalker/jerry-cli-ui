use cliclack::{StringCursor, Theme, ThemeState};
use console::{Emoji, Style};
use terminal_ui_cliclack::{ColorLevel, Locale, PromptTheme};

/// Default terminal foreground for every body/input/placeholder state. Semantic
/// accents belong only to frame/status markers; no fixed white, gray or dim text.
pub(crate) struct JerryTheme {
    color: bool,
    locale: Locale,
}
impl JerryTheme {
    pub(crate) fn new(theme: PromptTheme) -> Self {
        Self {
            color: theme.color_level != ColorLevel::None && std::env::var_os("NO_COLOR").is_none(),
            locale: theme.locale,
        }
    }
    fn accent(&self, color: &str) -> Style {
        if !self.color {
            return Style::new();
        }
        crate::theme_config::style(match color {
            "red" => "failure",
            "yellow" => "warning",
            "green" => "success",
            _ => "heading",
        })
    }
}
impl Theme for JerryTheme {
    fn bar_color(&self, state: &ThemeState) -> Style {
        self.accent(match state {
            ThemeState::Cancel => "yellow",
            ThemeState::Error(_) => "yellow",
            _ => "cyan",
        })
    }
    fn state_symbol_color(&self, state: &ThemeState) -> Style {
        self.accent(match state {
            ThemeState::Cancel => "yellow",
            ThemeState::Error(_) => "red",
            ThemeState::Submit => "green",
            _ => "cyan",
        })
    }
    fn input_style(&self, _state: &ThemeState) -> Style {
        Style::new()
    }
    fn placeholder_style(&self, _state: &ThemeState) -> Style {
        Style::new()
    }
    fn checkbox_style(&self, _state: &ThemeState, _selected: bool, _active: bool) -> Style {
        Style::new()
    }
    fn radio_symbol(&self, state: &ThemeState, selected: bool) -> String {
        match state {
            ThemeState::Active | ThemeState::Error(_) if selected => {
                self.accent("green").apply_to(Emoji("●", ">")).to_string()
            }
            ThemeState::Active | ThemeState::Error(_) => Emoji("○", " ").to_string(),
            _ => String::new(),
        }
    }
    fn checkbox_symbol(&self, state: &ThemeState, selected: bool, active: bool) -> String {
        if !matches!(state, ThemeState::Active | ThemeState::Error(_)) {
            return String::new();
        }
        if selected {
            self.accent("green").apply_to(Emoji("◼", "[+]")).to_string()
        } else if active {
            self.accent("cyan").apply_to(Emoji("◻", "[•]")).to_string()
        } else {
            Emoji("◻", "[ ]").to_string()
        }
    }
    fn format_scroll_indicator(&self, _state: &ThemeState, above: bool, below: bool) -> String {
        if !above && !below {
            return String::new();
        }
        format!(
            "{} / {}",
            if above { "↑" } else { " " },
            if below { "↓" } else { " " }
        )
    }
    fn format_footer(&self, state: &ThemeState) -> String {
        if matches!(state, ThemeState::Cancel) {
            format!(
                "└  {}\n",
                match self.locale {
                    Locale::ZhCn => "已取消",
                    Locale::EnUs => "Cancelled",
                }
            )
        } else {
            String::new()
        }
    }
    fn format_footer_with_message(&self, state: &ThemeState, message: &str) -> String {
        match state {
            ThemeState::Cancel => self.format_footer(state),
            ThemeState::Active => format!("└  {message}\n"),
            ThemeState::Submit => "│\n".to_owned(),
            ThemeState::Error(error) => format!("└  {error}\n"),
        }
    }
}

pub(crate) fn install(theme: PromptTheme) {
    if crate::ui_settings::enabled() {
        cliclack::set_theme(JerryTheme::new(theme));
    } else {
        cliclack::set_theme(FlatTheme(JerryTheme::new(theme)));
    }
}

// Render structure explicitly: literal rail characters in labels/input remain
// data, and no post-processing is applied to cursor or ANSI-owned output.
struct FlatTheme(JerryTheme);
impl FlatTheme {
    fn footer(&self, state: &ThemeState, message: &str) -> String {
        match state {
            ThemeState::Cancel => format!(
                "{}  {}\n",
                self.state_symbol(state),
                match self.0.locale {
                    Locale::ZhCn => "已取消",
                    Locale::EnUs => "Cancelled",
                }
            ),
            ThemeState::Error(error) => format!("{}  {error}\n", self.state_symbol(state)),
            _ if !message.is_empty() => format!("{message}\n"),
            _ => String::new(),
        }
    }
}
impl Theme for FlatTheme {
    fn bar_color(&self, state: &ThemeState) -> Style {
        self.0.bar_color(state)
    }
    fn state_symbol_color(&self, state: &ThemeState) -> Style {
        self.0.state_symbol_color(state)
    }
    fn input_style(&self, state: &ThemeState) -> Style {
        self.0.input_style(state)
    }
    fn placeholder_style(&self, state: &ThemeState) -> Style {
        self.0.placeholder_style(state)
    }
    fn checkbox_style(&self, state: &ThemeState, selected: bool, active: bool) -> Style {
        self.0.checkbox_style(state, selected, active)
    }
    fn radio_symbol(&self, state: &ThemeState, selected: bool) -> String {
        self.0.radio_symbol(state, selected)
    }
    fn checkbox_symbol(&self, state: &ThemeState, selected: bool, active: bool) -> String {
        self.0.checkbox_symbol(state, selected, active)
    }
    fn format_scroll_indicator(&self, state: &ThemeState, above: bool, below: bool) -> String {
        self.0.format_scroll_indicator(state, above, below)
    }
    fn format_intro(&self, title: &str) -> String {
        format!("{title}\n")
    }
    fn format_outro(&self, message: &str) -> String {
        format!("{}  {message}\n", self.submit_symbol())
    }
    fn format_outro_cancel(&self, message: &str) -> String {
        format!("{}  {message}\n", self.state_symbol(&ThemeState::Cancel))
    }
    fn format_header(&self, state: &ThemeState, prompt: &str) -> String {
        prompt
            .lines()
            .enumerate()
            .map(|(i, row)| {
                if i == 0 {
                    format!("{}  {row}\n", self.state_symbol(state))
                } else {
                    format!("   {row}\n")
                }
            })
            .collect()
    }
    fn format_footer(&self, state: &ThemeState) -> String {
        self.footer(state, "")
    }
    fn format_footer_with_message(&self, state: &ThemeState, message: &str) -> String {
        self.footer(state, message)
    }
    fn format_input(&self, state: &ThemeState, cursor: &StringCursor) -> String {
        let style = self.input_style(state);
        let mut input = match state {
            ThemeState::Active | ThemeState::Error(_) => self.cursor_with_style(cursor, &style),
            _ => cursor.to_string(),
        };
        if input.ends_with('\n') {
            input.push('\n');
        }
        input
            .lines()
            .map(|line| format!("{}\n", style.apply_to(line)))
            .collect()
    }
    fn format_placeholder(&self, state: &ThemeState, cursor: &StringCursor) -> String {
        let style = self.placeholder_style(state);
        let text = match state {
            ThemeState::Active | ThemeState::Error(_) => self.cursor_with_style(cursor, &style),
            ThemeState::Cancel => String::new(),
            _ => cursor.to_string(),
        };
        text.lines()
            .map(|line| format!("{}\n", style.apply_to(line)))
            .collect()
    }
    fn format_select_item(
        &self,
        state: &ThemeState,
        selected: bool,
        label: &str,
        hint: &str,
    ) -> String {
        if matches!(state, ThemeState::Cancel | ThemeState::Submit) && !selected {
            return String::new();
        }
        format!("{}\n", self.radio_item(state, selected, label, hint))
    }
    fn format_multiselect_item(
        &self,
        state: &ThemeState,
        selected: bool,
        active: bool,
        label: &str,
        hint: &str,
    ) -> String {
        if matches!(state, ThemeState::Cancel | ThemeState::Submit) && !selected {
            return String::new();
        }
        format!(
            "{}\n",
            self.checkbox_item(state, selected, active, label, hint)
        )
    }
    fn format_autocomplete_item(&self, state: &ThemeState, active: bool, label: &str) -> String {
        format!("{}\n", self.simple_item(state, active, label))
    }
    fn format_confirm(&self, state: &ThemeState, confirm: bool) -> String {
        let divider = if matches!(state, ThemeState::Active | ThemeState::Error(_)) {
            " / "
        } else {
            ""
        };
        format!(
            "{}{divider}{}\n",
            self.radio_item(state, confirm, "Yes", ""),
            self.radio_item(state, !confirm, "No", "")
        )
    }
    fn format_progress_message(&self, text: &str) -> String {
        text.to_owned()
    }
    fn format_progress_with_state(
        &self,
        message: &str,
        _grouped: bool,
        _last: bool,
        state: &ThemeState,
    ) -> String {
        match state {
            ThemeState::Active => message.to_owned(),
            _ if message.is_empty() => String::new(),
            _ => format!("{}  {message}", self.state_symbol(state)),
        }
    }
    fn format_note_with_symbol(
        &self,
        _is_outro: bool,
        symbol: &str,
        prompt: &str,
        message: &str,
    ) -> String {
        let width = crate::stderr_width();
        let header = if prompt.is_empty() {
            String::new()
        } else {
            crate::report::wrap(prompt, width.saturating_sub(3))
                .iter()
                .enumerate()
                .map(|(i, row)| {
                    if i == 0 {
                        format!("{symbol}  {row}\n")
                    } else {
                        format!("   {row}\n")
                    }
                })
                .collect()
        };
        format!(
            "{header}{}\n",
            crate::report::wrap(message, width).join("\n")
        )
    }
    fn format_log_with_spacing(&self, text: &str, symbol: &str, spacing: bool) -> String {
        let rows = crate::report::wrap(text, crate::stderr_width().saturating_sub(3));
        let body = rows
            .iter()
            .enumerate()
            .map(|(i, row)| {
                if i == 0 {
                    format!("{symbol}  {row}\n")
                } else {
                    format!("   {row}\n")
                }
            })
            .collect::<String>();
        if spacing { format!("\n{body}") } else { body }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rail_prompt_uses_the_localized_footer_on_the_actual_message_path() {
        for (locale, expected) in [(Locale::ZhCn, "已取消"), (Locale::EnUs, "Cancelled")] {
            let theme = JerryTheme::new(PromptTheme {
                locale,
                ..PromptTheme::default()
            });
            assert!(
                theme
                    .format_footer_with_message(&ThemeState::Cancel, "")
                    .contains(expected)
            );
        }
    }
    #[test]
    fn flat_prompt_formats_keep_semantics_and_literal_input_without_owned_rails() {
        let theme = FlatTheme(JerryTheme::new(PromptTheme {
            color_level: ColorLevel::None,
            ..PromptTheme::default()
        }));
        let mut cursor = StringCursor::default();
        for c in "A│B YES".chars() {
            cursor.insert(c);
        }
        let submitted = theme.format_input(&ThemeState::Submit, &cursor);
        assert_eq!(submitted, "A│B YES\n");
        assert!(
            theme
                .format_input(&ThemeState::Active, &cursor)
                .contains("A│B YES")
        );
        let selected = theme.format_select_item(&ThemeState::Active, true, "选择│项目", "提示");
        assert!(selected.contains("选择│项目") && selected.contains("提示"));
        assert_eq!(selected.matches('│').count(), 1);
        assert!(
            theme
                .format_select_item(&ThemeState::Submit, false, "unselected", "")
                .is_empty()
        );
        for state in [
            ThemeState::Active,
            ThemeState::Submit,
            ThemeState::Cancel,
            ThemeState::Error("invalid".into()),
        ] {
            let parts = [
                theme.format_header(&state, "prompt\nnext"),
                theme.format_multiselect_item(&state, true, true, "item", "hint"),
                theme.format_confirm(&state, true),
                theme.format_footer(&state),
            ];
            for part in parts {
                for glyph in ['│', '┌', '└', '├', '┐', '┘'] {
                    assert!(!part.contains(glyph), "{part:?}");
                }
            }
        }
        let note = theme.format_note("title", "保留│正文");
        assert_eq!(note.matches('│').count(), 1);
        assert!(note.contains("保留│正文"));
        let progress = theme.format_progress_with_state("work", true, true, &ThemeState::Submit);
        assert!(progress.contains("work") && !progress.contains('│'));
    }

    #[test]
    fn actual_cliclack_note_body_is_unstyled_even_with_forced_color() {
        // console color flags are process-global. Restore both on panic as well
        // as success; this test does not install a global cliclack theme.
        struct ColorPolicy(bool, bool);
        impl Drop for ColorPolicy {
            fn drop(&mut self) {
                console::set_colors_enabled(self.0);
                console::set_colors_enabled_stderr(self.1);
            }
        }
        let _restore = ColorPolicy(console::colors_enabled(), console::colors_enabled_stderr());
        console::set_colors_enabled(true);
        console::set_colors_enabled_stderr(true);
        let marker = "BODY_DEFAULT_终端_e\u{301}";
        fn unstyled_body(note: &str, marker: &str) -> bool {
            let line = note
                .lines()
                .find(|line| line.contains(marker))
                .expect("Actual cliclack body line");
            let position = line.find(marker).unwrap();
            line[..position].ends_with("  ") && line[position + marker.len()..].starts_with(' ')
        }
        let theme = JerryTheme {
            color: true,
            locale: Locale::EnUs,
        };
        let note = theme.format_note("JDOT / MODULES", marker);
        assert!(
            note.contains('\x1b'),
            "Positive color condition was not active"
        );
        assert!(
            unstyled_body(&note, marker),
            "Body inherited an ANSI style: {note:?}"
        );

        // A real cliclack default note dims Submit input_style. This positive
        // control proves that the assertion detects the original body styling,
        // rather than passing because captured test output disabled ANSI.
        struct OriginalTheme;
        impl Theme for OriginalTheme {}
        let original = OriginalTheme.format_note("JDOT / MODULES", marker);
        assert!(
            !unstyled_body(&original, marker),
            "Default cliclack dim control did not exercise the assertion"
        );
    }

    #[test]
    fn all_body_states_keep_the_terminal_default_foreground() {
        let theme = JerryTheme::new(PromptTheme::default());
        for state in [
            ThemeState::Active,
            ThemeState::Submit,
            ThemeState::Cancel,
            ThemeState::Error("invalid".into()),
        ] {
            assert_eq!(
                theme
                    .input_style(&state)
                    .apply_to("body")
                    .force_styling(true)
                    .to_string(),
                "body"
            );
            assert_eq!(
                theme
                    .placeholder_style(&state)
                    .apply_to("body")
                    .force_styling(true)
                    .to_string(),
                "body"
            );
            for selected in [false, true] {
                for active in [false, true] {
                    assert_eq!(
                        theme
                            .checkbox_style(&state, selected, active)
                            .apply_to("body")
                            .force_styling(true)
                            .to_string(),
                        "body"
                    );
                }
            }
        }
    }
}

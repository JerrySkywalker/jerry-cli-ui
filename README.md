# Jerry CLI presentation (`jerry-cli-ui`)

Standalone shared terminal presentation, theme, and per-user locale/appearance
preference crate for Jerry CLI tools (`jdot`, `jip`, `jcodex`, etc.). It pins
[`terminal-ui-contract`](https://github.com/JerrySkywalker/terminal-ui-contract)
and owns no provider, package, process, filesystem or remote actions. Its only
persistence is explicit per-user language/appearance preferences.

`PromptSession` keeps TUC's terminal admission, raw-mode guard, session owner and
cleanup. Product callers use its existing `Choice`, select, multiselect, input,
confirm and progress API. The only additions are sanitized display strings,
default terminal foreground throughout the theme, scoped cliclack info/warning
messages and exact `typed_confirm`. A submitted text buffer containing display
controls is refused; it is never cleaned into an accepted identifier or
confirmation.

The exact-YES contract applies to the **edited, submitted text buffer**, not every
raw keystroke or byte. Pinned TUC input delegates to cliclack 0.5.6 `Input::on`,
which submits the cursor's full String without trimming or normalization.
Leading/trailing spaces and case differences therefore remain significant.
Cliclack's standard editing keys can change that buffer, and ignored raw keys
never become submitted characters. No blanket raw-control-key rejection is
claimed. Actual characters such as control/bidi/zero-width controls that enter
the submitted buffer are refused. Pure comparison tests do not qualify physical
typing or the terminal path; `HUMAN_UNVERIFIED` is unchanged by those tests.

`can_prompt()` requires stdin/stderr TTY and TERM other than dumb. This allows a
Shell to capture a fixed JSON intent from stdout while real prompts use stderr.
The product still validates the fixed intent and decides whether it has authority
to execute. `prefer_menu` additionally requires stdout TTY, no words, and neither
JSON nor plain output. No query, JSON/help/completion, plain or redirected data
path acquires a prompt session.

`present_human` preserves stdout and uses cliclack's noninteractive note formatter
for a real terminal. Body text retains the terminal's default color; accents apply
to frame/status symbols. Data tables keep their existing columns; the product
reserves six display cells for the note frame. Plain/redirected output keeps the
static report and does not prompt. Sanitization removes terminal/bidi controls
without normalizing CJK, combining characters or emoji graphemes. JSON remains
the complete machine protocol; do not pass precolored ANSI through these helpers.

JDOT `shell-confirm <action> [--message <text>]` supports exactly four actions:

| Action | Confirmation |
| --- | --- |
| `winget-direct` | exact typed `YES` |
| `winget-upgrade-all` | confirmation, default false |
| `winget-raw` | confirmation, default false |
| `hermes-stop` | exact typed `YES` |

Successful submission or cancellation produces only this fixed stdout shape:
`{"schema_version":1,"action":"hermes-stop","accepted":false,"write_performed":false,"operations":0}`.
Cancellation means `accepted:false`, exit zero. Non-TTY or input failure is a
refusal, exit two, without an accepted intent. `--message` is display-only context;
it cannot change the canonical action label or confirmation policy. `--json` and
plain/data flags cannot opt an interactive action into a general exception.

SSH retains its bounded port and second exact typed YES checks. Its stdout is
fixed JSON with exactly `ssh_intent`, `write_performed:false` and
`remote_operations:0`; the first field is `cancel`, `force` or `port:<u16>`.
There is no fallback to a raw string or `Read-Host` prompt.

Source tests and synthetic terminal inputs do not prove installed adoption,
physical rendering, actual human acceptance or real operation execution.

## Per-user left rail

`jdot ui` opens a terminal settings menu for language and the left rail. Without
a TTY, or with `--plain`/`--json`, it is a read-only settings view.
`jdot ui show [--json]` is always read-only; `jdot ui rail on|off [--json]`
explicitly saves the appearance preference. `jdot ui rail` selects it in a real
terminal and shows it otherwise. Esc/Ctrl+C does not persist. Existing
`jdot locale` commands and `locale.json` remain compatible.

The new `ui.json` uses exactly `{"schema_version":1,"left_rail":true|false}`.
It lives under `%APPDATA%/JerryDotfiles` on Windows and
`$XDG_CONFIG_HOME/jerry-dotfiles` or `~/.config/jerry-dotfiles` elsewhere.
`JERRY_CLI_CONFIG_HOME` remains an absolute root override for both files.
`JERRY_CLI_RAIL=on|off` overrides the saved rail for child commands without
changing the file. Missing configuration preserves the existing rail and
creates nothing. Incorrect types, unknown/duplicate keys, unsupported schemas,
oversized files and unsafe paths are refused on explicit read/write. A normal
Human renderer uses valid remaining settings/defaults with a value-free warning.
Business JSON and fixed private intents do not enter the appearance renderer.

Each normal rendering process freezes one settings observation. Saving changes
the next invocation, not a currently owned cursor/progress region. Explicit
writers compare the initial bytes under a nonblocking cooperating lock before
atomic replacement; stale selections refuse, and an already-saved equal value
does not rewrite the preference or recreate a removed lock. No Profile/Prompt
hook, watcher, child process, network access, provider or account operation is
added for appearance.

Off removes only renderer-owned left rails/corners and their blank connectors.
Workflow content reclaims those three cells; status/selection indicators and
literal rail characters inside text/input remain. Static frame-free reports do
not gain a frame when on. Shared prompt formatting uses the pinned cliclack
`Theme` API through a rail-free theme; TUC's admission, input, owned cleanup and
conservative label clipping remain unchanged. Default TUC input clipping is not
claimed as a new wider or lossless interactive input viewport.

Coverage includes source-free persistence/protocol subprocess tests, shared
theme/wrapping tests, and `scripts/ci/test-ui-preferences-native.py` using the
existing private-job PTY/ConPTY transport and unchanged 60s lifecycle. These
synthetic interactions never open a user window or grant human acceptance.

## Typed rich spans / SegmentedMeter

`rich.rs` is an additive typed line API for meter-bearing reports. `Span` stores
sanitized text plus a semantic `RichTone`; `RichReport` provides the same wrapping,
field, table and blank-line geometry as `Report`. Color is applied only when the
caller calls `render(colored)` / `present_rich_report`, after sanitization and
display-width layout. `Caution` and `Elevated` derive between the existing theme
success/warning/failure roles; no theme schema or body/background color changes.
The legacy `Report`/`format_human` byte behavior is unchanged. Typed meter spans
come from TUC `MeterProjection::spans()`; this crate does not compute meter
geometry. Trusted ANSI from this renderer must not be passed back through the
legacy string sanitizer.

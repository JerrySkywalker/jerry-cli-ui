//! Synthetic-input diagnostic only. No production confirmation/action, files,
//! environment changes, accounts, network or persistent state. Parent controls
//! a private ConPTY/owned lifecycle bound; never open a real user-input window.
use jerry_cli_ui::{PromptSession, PromptTheme};
use std::{
    io,
    sync::{Arc, Mutex},
};

type Observation = (&'static str, Vec<u32>);

fn points(value: &str) -> Vec<u32> {
    value.chars().map(u32::from).collect()
}
fn numbers(values: &[u32]) -> String {
    format!(
        "[{}]",
        values
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(",")
    )
}
fn json_string(value: &str) -> String {
    let mut result = String::from("\"");
    for character in value.chars() {
        match character {
            '"' => result.push_str("\\\""),
            '\\' => result.push_str("\\\\"),
            character if character <= '\u{1f}' => {
                result.push_str(&format!("\\u{:04x}", u32::from(character)))
            }
            character => result.push(character),
        }
    }
    result.push('"');
    result
}
fn observations(values: &[Observation]) -> String {
    format!(
        "[{}]",
        values
            .iter()
            .map(|(phase, value)| {
                format!(
                    "{{\"phase\":\"{phase}\",\"codepoints\":{}}}",
                    numbers(value)
                )
            })
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn cliclack_input() -> io::Result<()> {
    // Keep the exact shared/TUC raw-input, presentation owner and cleanup guard.
    // Only this diagnostic calls cliclack's supported validators directly.
    let _session = PromptSession::new(PromptTheme::default())
        .map_err(|_| io::Error::other("TERMINAL_REQUIRED"))?;
    let recorded = Arc::new(Mutex::new(Vec::<Observation>::new()));
    let interactive = Arc::clone(&recorded);
    let entered = Arc::clone(&recorded);
    let mut input = cliclack::input("Synthetic diagnostic input (no action)")
        .default_input("")
        .required(false)
        .validate_interactively(move |value: &String| -> Result<(), String> {
            interactive
                .lock()
                .map_err(|_| "DIAGNOSTIC_LOCK_FAILED")?
                .push(("interactive", points(value)));
            Ok(())
        })
        .validate_on_enter(move |value: &String| -> Result<(), String> {
            entered
                .lock()
                .map_err(|_| "DIAGNOSTIC_LOCK_FAILED")?
                .push(("enter", points(value)));
            Ok(())
        });
    println!("INPUT_BUFFER_PROBE_SYNTHETIC_ONLY_READY mode=cliclack");
    let result: io::Result<String> = input.interact();
    let buffers = recorded
        .lock()
        .map_err(|_| io::Error::other("DIAGNOSTIC_LOCK_FAILED"))?;
    let (state, submitted) = match result {
        Ok(value) => ("submitted", points(&value)),
        Err(error) if error.kind() == io::ErrorKind::Interrupted => ("cancelled", vec![]),
        Err(_) => ("input-error", vec![]),
    };
    println!(
        "{{\"probe\":\"input-buffer\",\"mode\":\"cliclack\",\"state\":\"{state}\",\"synthetic_only\":true,\"operations\":0,\"buffers\":{},\"submitted\":{}}}",
        observations(&buffers),
        numbers(&submitted)
    );
    Ok(())
}

fn console_keys() -> io::Result<()> {
    // Same guard and same console read_key_raw path used by cliclack 0.5.6.
    let _session = PromptSession::new(PromptTheme::default())
        .map_err(|_| io::Error::other("TERMINAL_REQUIRED"))?;
    println!("INPUT_BUFFER_PROBE_SYNTHETIC_ONLY_READY mode=console");
    let term = console::Term::stderr();
    let mut records = Vec::<String>::new();
    let mut state = "event-limit";
    for _ in 0..128 {
        let (kind, codepoints, ending) = match term.read_key_raw() {
            Ok(console::Key::Char(value)) => ("Char", vec![u32::from(value)], None),
            Ok(console::Key::Enter) => ("Enter", vec![], Some("submitted")),
            Ok(console::Key::Escape) => ("Escape", vec![], Some("cancelled")),
            Ok(console::Key::CtrlC) => ("CtrlC", vec![], Some("cancelled")),
            Ok(console::Key::Backspace) => ("Backspace", vec![], None),
            Ok(console::Key::Del) => ("Delete", vec![], None),
            Ok(console::Key::ArrowLeft) => ("ArrowLeft", vec![], None),
            Ok(console::Key::ArrowRight) => ("ArrowRight", vec![], None),
            Ok(console::Key::Home) => ("Home", vec![], None),
            Ok(console::Key::End) => ("End", vec![], None),
            Ok(console::Key::Tab) => ("Tab", vec![], None),
            Ok(console::Key::UnknownEscSeq(values)) => (
                "UnknownEscSeq",
                values.into_iter().map(u32::from).collect(),
                None,
            ),
            Ok(other) => {
                records.push(format!(
                    "{{\"key\":\"Other\",\"codepoints\":[],\"debug\":{}}}",
                    json_string(&format!("{other:?}"))
                ));
                continue;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                ("Interrupted", vec![], Some("cancelled"))
            }
            Err(_) => ("ReadError", vec![], Some("input-error")),
        };
        records.push(format!(
            "{{\"key\":\"{kind}\",\"codepoints\":{}}}",
            numbers(&codepoints)
        ));
        if let Some(ending) = ending {
            state = ending;
            break;
        }
    }
    println!(
        "{{\"probe\":\"input-buffer\",\"mode\":\"console\",\"state\":\"{state}\",\"synthetic_only\":true,\"operations\":0,\"events\":[{}]}}",
        records.join(",")
    );
    Ok(())
}

#[cfg(windows)]
fn raw_console_events() -> io::Result<()> {
    use std::ffi::c_void;
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct KeyEvent {
        down: i32,
        repeat: u16,
        virtual_key: u16,
        scan: u16,
        unicode: u16,
        controls: u32,
    }
    #[repr(C)]
    union Event {
        key: KeyEvent,
        storage: [u8; 16],
    }
    #[repr(C)]
    struct InputRecord {
        kind: u16,
        event: Event,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetStdHandle(kind: u32) -> *mut c_void;
        fn ReadConsoleInputW(
            handle: *mut c_void,
            records: *mut InputRecord,
            length: u32,
            read: *mut u32,
        ) -> i32;
    }
    // Diagnostic-only FFI. The production library's forbid(unsafe_code), TUC
    // implementation and typed-confirm behavior are deliberately unchanged.
    let _session = PromptSession::new(PromptTheme::default())
        .map_err(|_| io::Error::other("TERMINAL_REQUIRED"))?;
    assert_eq!(std::mem::size_of::<KeyEvent>(), 16);
    assert_eq!(std::mem::size_of::<InputRecord>(), 20);
    let handle = unsafe { GetStdHandle(-10_i32 as u32) };
    if handle.is_null() || handle == -1_isize as *mut c_void {
        return Err(io::Error::last_os_error());
    }
    println!("INPUT_BUFFER_PROBE_SYNTHETIC_ONLY_READY mode=raw-console");
    let mut records = Vec::<String>::new();
    let mut state = "event-limit";
    for _ in 0..256 {
        let mut record: InputRecord = unsafe { std::mem::zeroed() };
        let mut count = 0;
        if unsafe { ReadConsoleInputW(handle, &mut record, 1, &mut count) } == 0 || count != 1 {
            state = "input-error";
            break;
        }
        if record.kind != 1 {
            records.push(format!("{{\"event_type\":{}}}", record.kind));
            continue;
        }
        let key = unsafe { record.event.key };
        records.push(format!("{{\"event_type\":1,\"key_down\":{},\"repeat\":{},\"virtual_key\":{},\"scan_code\":{},\"unicode\":{},\"control_state\":{}}}", key.down != 0, key.repeat, key.virtual_key, key.scan, key.unicode, key.controls));
        if key.down != 0 {
            if key.unicode == 13 || key.virtual_key == 13 {
                state = "submitted";
                break;
            }
            if key.unicode == 27 || key.virtual_key == 27 || key.unicode == 3 {
                state = "cancelled";
                break;
            }
        }
    }
    println!(
        "{{\"probe\":\"input-buffer\",\"mode\":\"raw-console\",\"state\":\"{state}\",\"synthetic_only\":true,\"operations\":0,\"events\":[{}]}}",
        records.join(",")
    );
    Ok(())
}

#[cfg(not(windows))]
fn raw_console_events() -> io::Result<()> {
    Err(io::Error::other("RAW_CONSOLE_WINDOWS_ONLY"))
}

fn main() -> io::Result<()> {
    let arguments = std::env::args().skip(1).collect::<Vec<_>>();
    if arguments.len() != 2 || arguments[1] != "--synthetic-input-only" {
        return Err(io::Error::other(
            "USAGE: input_buffer_probe cliclack|console|raw-console --synthetic-input-only",
        ));
    }
    match arguments[0].as_str() {
        "cliclack" => cliclack_input(),
        "console" => console_keys(),
        "raw-console" => raw_console_events(),
        _ => Err(io::Error::other("DIAGNOSTIC_MODE_INVALID")),
    }
}

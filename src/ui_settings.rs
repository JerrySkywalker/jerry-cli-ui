//! Per-user appearance, independent of locale and business/launch preferences.
//! Reads never create files. Only an explicit settings command may persist.
use serde::Deserialize;
use serde_json::json;
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::OnceLock,
};
pub use terminal_ui_cliclack::RailMode;

pub type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone)]
pub struct Snapshot {
    pub configured: Option<bool>,
    pub configured_mode: Option<RailMode>,
    bytes: Option<Vec<u8>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Default,
    Preference,
    Environment,
}
impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Preference => "preference",
            Self::Environment => "environment",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resolution {
    pub left_rail: bool,
    pub rail: RailMode,
    pub source: Source,
    pub invalid_environment: bool,
}
pub fn parse_mode(value: &str) -> Result<RailMode> {
    match value {
        "on" => Ok(RailMode::On),
        "off" => Ok(RailMode::Off),
        "outer-only" => Ok(RailMode::OuterOnly),
        "inner-only" => Ok(RailMode::InnerOnly),
        _ => Err("UI_RAIL_UNSUPPORTED"),
    }
}
pub fn parse(value: &str) -> Result<bool> {
    parse_mode(value).map(RailMode::show_outer)
}
pub fn config_path() -> Result<PathBuf> {
    crate::locale::config_home()
        .map(|p| p.join("ui.json"))
        .map_err(|_| "UI_CONFIG_HOME_INVALID_OR_UNAVAILABLE")
}
fn admit(path: &Path) -> Result<()> {
    if !path.is_absolute() {
        return Err("UI_CONFIG_PATH_INVALID");
    }
    crate::locale::admit_path(path).map_err(|_| "UI_CONFIG_PATH_UNSAFE")
}
pub fn read(path: &Path) -> Result<Snapshot> {
    let no_preference = || Snapshot {
        configured: None,
        configured_mode: None,
        bytes: None,
    };
    let bytes = if let Some(result) = crate::preferences::read_if_configured(path) {
        let Some(bytes) = result.map_err(|_| "UI_CONFIG_PATH_UNSAFE")? else {
            return Ok(no_preference());
        };
        bytes
    } else {
        admit(path)?;
        let file = match fs::File::open(path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(no_preference()),
            Err(_) => return Err("UI_CONFIG_UNAVAILABLE"),
        };
        let mut bytes = Vec::new();
        file.take(4097)
            .read_to_end(&mut bytes)
            .map_err(|_| "UI_CONFIG_UNAVAILABLE")?;
        bytes
    };
    if bytes.len() > 4096 {
        return Err("UI_CONFIG_OVERSIZE");
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Preference {
        schema_version: u8,
        #[serde(default)]
        left_rail: Option<bool>,
        #[serde(default)]
        rail: Option<String>,
    }
    let value: Preference = serde_json::from_slice(&bytes).map_err(|_| "UI_CONFIG_INVALID")?;
    if value.schema_version != 1 {
        return Err("UI_CONFIG_VERSION_UNSUPPORTED");
    }
    let mode = match (value.rail.as_deref(), value.left_rail) {
        (Some(raw), Some(legacy)) => {
            let parsed = parse_mode(raw).map_err(|_| "UI_CONFIG_INVALID")?;
            if parsed.show_outer() != legacy {
                return Err("UI_CONFIG_INVALID");
            }
            parsed
        }
        (Some(raw), None) => parse_mode(raw).map_err(|_| "UI_CONFIG_INVALID")?,
        (None, Some(legacy)) => RailMode::from_legacy_bool(legacy),
        (None, None) => return Err("UI_CONFIG_INVALID"),
    };
    Ok(Snapshot {
        configured: Some(mode.show_outer()),
        configured_mode: Some(mode),
        bytes: Some(bytes),
    })
}
pub fn resolve_mode(configured: Option<RailMode>, environment: Option<&str>) -> Resolution {
    if let Some(Ok(mode)) = environment.map(parse_mode) {
        return Resolution {
            left_rail: mode.show_outer(),
            rail: mode,
            source: Source::Environment,
            invalid_environment: false,
        };
    }
    let mode = configured.unwrap_or(RailMode::On);
    Resolution {
        left_rail: mode.show_outer(),
        rail: mode,
        source: if configured.is_some() {
            Source::Preference
        } else {
            Source::Default
        },
        invalid_environment: environment.is_some(),
    }
}
pub fn resolve(configured: Option<bool>, environment: Option<&str>) -> Resolution {
    resolve_mode(configured.map(RailMode::from_legacy_bool), environment)
}
pub fn save(path: &Path, value: bool, expected: &Snapshot) -> Result<bool> {
    save_mode(path, RailMode::from_legacy_bool(value), expected)
}
pub fn save_mode(path: &Path, value: RailMode, expected: &Snapshot) -> Result<bool> {
    // Malformed or replaced old data must not become an implicit repair.
    let before = read(path)?;
    if before.bytes != expected.bytes {
        return Err("UI_CONFIG_CHANGED");
    }
    if before.configured_mode == Some(value) {
        return Ok(false);
    }
    let parent = path.parent().ok_or("UI_CONFIG_PATH_INVALID")?;
    fs::create_dir_all(parent).map_err(|_| "UI_CONFIG_WRITE_FAILED")?;
    admit(path)?;
    let lock_path = parent.join("ui.lock");
    admit(&lock_path)?;
    let mut options = fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let lock = options
        .open(&lock_path)
        .map_err(|_| "UI_CONFIG_LOCK_FAILED")?;
    lock.try_lock().map_err(|_| "UI_CONFIG_BUSY")?;
    let current = read(path)?;
    if current.bytes != expected.bytes {
        return Err("UI_CONFIG_CHANGED");
    }
    if current.configured_mode == Some(value) {
        return Ok(false);
    }
    #[cfg(unix)]
    let mut file = {
        use std::os::unix::fs::OpenOptionsExt;
        let mut options = atomic_write_file::AtomicWriteFile::options();
        options.mode(0o600);
        options.open(path).map_err(|_| "UI_CONFIG_WRITE_FAILED")?
    };
    #[cfg(not(unix))]
    let mut file =
        atomic_write_file::AtomicWriteFile::open(path).map_err(|_| "UI_CONFIG_WRITE_FAILED")?;
    writeln!(
        file,
        "{}",
        json!({"schema_version":1,"left_rail":value.show_outer(),"rail":value.as_str()})
    )
    .map_err(|_| "UI_CONFIG_WRITE_FAILED")?;
    file.commit().map_err(|_| "UI_CONFIG_WRITE_FAILED")?;
    Ok(true)
}

/// Freeze appearance for a process/session; a settings write affects the next
/// invocation rather than moving a currently owned cursor/progress region.
static VALUE: OnceLock<RailMode> = OnceLock::new();
/// Settings commands have already read/validated the file. Freeze that same
/// observation rather than reading it again when they open a prompt session.
pub fn freeze(value: bool) {
    freeze_mode(RailMode::from_legacy_bool(value));
}
pub fn freeze_mode(value: RailMode) {
    let _ = VALUE.set(value);
}
pub fn mode() -> RailMode {
    *VALUE.get_or_init(|| {
        let preference = config_path().and_then(|p| read(&p));
        let environment = std::env::var("JERRY_CLI_RAIL").ok();
        let resolution = resolve_mode(
            preference.as_ref().ok().and_then(|s| s.configured_mode),
            environment.as_deref(),
        );
        if preference.is_err() || resolution.invalid_environment {
            eprintln!("{}", crate::locale::choose("CLI appearance configuration is invalid; using valid remaining settings or defaults. Inspect: jdot ui show", "CLI 外观配置无效；本次使用其他有效设置或默认值。运行 jdot ui show 查看。"));
        }
        resolution.rail
    })
}
pub fn enabled() -> bool {
    mode().show_outer()
}
pub fn show_inner() -> bool {
    mode().show_inner()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn precedence_distinguishes_missing_false_and_invalid_override() {
        assert_eq!(resolve(None, None).source, Source::Default);
        assert!(resolve(None, None).left_rail);
        assert_eq!(resolve(None, None).rail, RailMode::On);
        assert!(!resolve(Some(false), None).left_rail);
        assert_eq!(resolve(Some(false), None).rail, RailMode::Off);
        assert_eq!(resolve(Some(false), Some("on")).source, Source::Environment);
        assert!(resolve(Some(false), Some("on")).left_rail);
        assert_eq!(
            resolve_mode(Some(RailMode::On), Some("inner-only")).rail,
            RailMode::InnerOnly
        );
        assert!(!resolve_mode(Some(RailMode::On), Some("inner-only")).left_rail);
        assert!(resolve_mode(Some(RailMode::Off), Some("outer-only")).left_rail);
        assert!(!resolve(Some(false), Some("wrong")).left_rail);
        assert!(resolve(None, Some("wrong")).invalid_environment);
        for invalid in ["true", "false", "0", "1", "ON", " off"] {
            assert!(parse(invalid).is_err());
        }
    }
}

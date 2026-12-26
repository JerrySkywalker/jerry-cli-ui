//! Foreground-only shared themes. No network, children or terminal queries.
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::OnceLock,
};
pub type Result<T> = std::result::Result<T, &'static str>;
pub const IDS: [&str; 5] = ["mist", "sand", "graphite", "rainbow", "terminal-bright"];
pub fn catalog() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../data/themes.json")).expect("built-in theme data")
    })
}
pub fn parse(id: &str) -> Result<&str> {
    if IDS.contains(&id) {
        Ok(id)
    } else {
        Err("UI_THEME_UNSUPPORTED")
    }
}
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub configured: Option<String>,
    pub effective: String,
    pub source: &'static str,
}
static COMMAND_OVERRIDE: OnceLock<String> = OnceLock::new();

/// Select a command-line theme before any rendering or preference reads.
pub fn set_command_override(id: &str) -> Result<()> {
    let id = parse(id)?;
    COMMAND_OVERRIDE.get_or_init(|| id.to_owned());
    Ok(())
}

pub fn config_path() -> Result<PathBuf> {
    crate::locale::config_home()
        .map(|p| p.join("theme.json"))
        .map_err(|_| "UI_THEME_CONFIG_HOME_UNAVAILABLE")
}
fn read_config(path: &Path) -> Result<Option<String>> {
    let raw = if let Some(result) = crate::preferences::read_if_configured(path) {
        let Some(bytes) = result.map_err(|_| "UI_THEME_CONFIG_UNSAFE")? else {
            return Ok(None);
        };
        bytes
    } else {
        crate::locale::admit_path(path).map_err(|_| "UI_THEME_CONFIG_UNSAFE")?;
        match fs::read(path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err("UI_THEME_CONFIG_UNAVAILABLE"),
        }
    };
    if raw.len() > 4096 {
        return Err("UI_THEME_CONFIG_OVERSIZE");
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Preference {
        schema_version: u8,
        preset: String,
    }
    let p: Preference = serde_json::from_slice(&raw).map_err(|_| "UI_THEME_CONFIG_INVALID")?;
    if p.schema_version != 1 {
        return Err("UI_THEME_CONFIG_VERSION_UNSUPPORTED");
    }
    parse(&p.preset)?;
    Ok(Some(p.preset))
}
pub fn snapshot() -> Result<Snapshot> {
    if let Some(id) = COMMAND_OVERRIDE.get() {
        return Ok(Snapshot {
            configured: None,
            effective: id.clone(),
            source: "command",
        });
    }
    let configured = read_config(&config_path()?)?;
    let environment = std::env::var("JERRY_CLI_THEME").ok();
    let (effective, source) = match environment {
        Some(id) => (parse(&id)?.to_owned(), "environment"),
        None => match &configured {
            Some(id) => (id.clone(), "preference"),
            None => ("mist".into(), "default"),
        },
    };
    Ok(Snapshot {
        configured,
        effective,
        source,
    })
}
fn current() -> &'static Result<Snapshot> {
    static CURRENT: OnceLock<Result<Snapshot>> = OnceLock::new();
    CURRENT.get_or_init(|| {
        let value = snapshot();
        if let Err(reason) = value.as_ref() {
            eprintln!("JDOT: {reason}; theme colors disabled");
        }
        value
    })
}
pub fn depth() -> u16 {
    if matches!(
        std::env::var("COLORTERM").as_deref(),
        Ok("truecolor" | "24bit")
    ) || cfg!(windows) && std::env::var("WT_SESSION").is_ok_and(|value| !value.is_empty())
    {
        24
    } else if std::env::var("TERM").is_ok_and(|v| v.contains("256color")) {
        256
    } else {
        16
    }
}
pub fn rgb(id: &str, role: &str) -> (u8, u8, u8) {
    let value = catalog()["presets"][id]["colors"][role]
        .as_str()
        .expect("theme role");
    let n = u32::from_str_radix(value, 16).expect("theme color");
    ((n >> 16) as u8, (n >> 8) as u8, n as u8)
}
pub fn indexed((r, g, b): (u8, u8, u8)) -> u8 {
    let levels = [0i32, 95, 135, 175, 215, 255];
    let mut best = (i32::MAX, 16u8);
    for index in 16u16..=255 {
        let (a, c, d) = if index < 232 {
            let n = index - 16;
            (
                levels[(n / 36) as usize],
                levels[(n / 6 % 6) as usize],
                levels[(n % 6) as usize],
            )
        } else {
            let n = 8 + (index as i32 - 232) * 10;
            (n, n, n)
        };
        let distance = (a - r as i32).pow(2) + (c - g as i32).pow(2) + (d - b as i32).pow(2);
        if distance < best.0 {
            best = (distance, index as u8);
        }
    }
    best.1
}
pub fn ansi(role: &str) -> u8 {
    match role {
        "success" => 92,
        "warning" => 93,
        "failure" => 91,
        "heading" | "accent" | "version" | "branch" => 96,
        _ => 97,
    }
}
fn terminal_ansi(id: &str, role: &str) -> Option<u8> {
    let color = catalog()["presets"][id]["terminal_colors"][role].as_str()?;
    Some(match color {
        "bright-red" => 91,
        "bright-green" => 92,
        "bright-yellow" => 93,
        "bright-purple" => 95,
        "bright-cyan" => 96,
        "bright-white" => 97,
        _ => unreachable!("built-in terminal color"),
    })
}
pub fn sgr_for(id: &str, role: &str, depth: u16) -> String {
    if let Some(code) = terminal_ansi(id, role) {
        return format!("\x1b[{code}m");
    }
    let (r, g, b) = rgb(id, role);
    match depth {
        24 => format!("\x1b[38;2;{r};{g};{b}m"),
        256 => format!("\x1b[38;5;{}m", indexed((r, g, b))),
        _ => format!("\x1b[{}m", ansi(role)),
    }
}
pub fn sgr(role: &str) -> String {
    if std::env::var_os("NO_COLOR").is_some() {
        return String::new();
    }
    current()
        .as_ref()
        .map(|s| sgr_for(&s.effective, role, depth()))
        .unwrap_or_default()
}
pub fn style(role: &str) -> console::Style {
    let style = console::Style::new().for_stderr();
    if std::env::var_os("NO_COLOR").is_some() {
        return style;
    }
    let Ok(s) = current() else {
        return style;
    };
    if let Some(code) = terminal_ansi(&s.effective, role) {
        return match code {
            91 => style.red().bright(),
            92 => style.green().bright(),
            93 => style.yellow().bright(),
            95 => style.magenta().bright(),
            96 => style.cyan().bright(),
            97 => style.white().bright(),
            _ => unreachable!("built-in terminal color"),
        };
    }
    let color = rgb(&s.effective, role);
    match depth() {
        24 => style.true_color(color.0, color.1, color.2),
        256 => style.color256(indexed(color)),
        _ => match role {
            "success" => style.green().bright(),
            "warning" => style.yellow().bright(),
            "failure" => style.red().bright(),
            _ => style.cyan().bright(),
        },
    }
}
pub fn description() -> Result<Value> {
    let s = snapshot()?;
    Ok(
        json!({"configured":s.configured,"effective":s.effective,"source":s.source,"color_depth":depth()}),
    )
}
fn atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    crate::locale::admit_path(path).map_err(|_| "UI_THEME_CONFIG_UNSAFE")?;
    let mut f =
        atomic_write_file::AtomicWriteFile::open(path).map_err(|_| "UI_THEME_WRITE_FAILED")?;
    f.write_all(bytes).map_err(|_| "UI_THEME_WRITE_FAILED")?;
    f.commit().map_err(|_| "UI_THEME_WRITE_FAILED")
}
pub fn starship_path() -> Result<PathBuf> {
    crate::locale::config_home()
        .map(|p| p.join("starship.toml"))
        .map_err(|_| "UI_THEME_CONFIG_HOME_UNAVAILABLE")
}
fn starship_base() -> Result<PathBuf> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .ok_or("UI_THEME_HOME_UNAVAILABLE")?;
    Ok(PathBuf::from(home).join(".config/starship.toml"))
}
pub fn starship_state() -> Result<&'static str> {
    let derived = starship_path()?;
    if std::env::var_os("STARSHIP_CONFIG")
        .is_some_and(|p| !p.is_empty() && Path::new(&p) != derived.as_path())
    {
        return Ok("user-controlled");
    }
    let base = starship_base()?;
    if !base.is_file() {
        return Ok("unavailable");
    }
    crate::locale::admit_path(&base).map_err(|_| "UI_THEME_STARSHIP_UNSAFE")?;
    let raw = fs::read_to_string(base).map_err(|_| "UI_THEME_STARSHIP_UNAVAILABLE")?;
    Ok(if raw.contains("# JDOT_THEME_PALETTES_V1") {
        "managed"
    } else {
        "user-controlled"
    })
}
pub fn save(preset: Option<&str>) -> Result<(bool, &'static str)> {
    if let Some(id) = preset {
        parse(id)?;
    }
    let path = config_path()?;
    let parent = path.parent().ok_or("UI_THEME_CONFIG_UNSAFE")?;
    fs::create_dir_all(parent).map_err(|_| "UI_THEME_WRITE_FAILED")?;
    let lock_path = parent.join("theme.lock");
    crate::locale::admit_path(&lock_path).map_err(|_| "UI_THEME_CONFIG_UNSAFE")?;
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path)
        .map_err(|_| "UI_THEME_LOCK_FAILED")?;
    lock.try_lock().map_err(|_| "UI_THEME_BUSY")?;
    let before = read_config(&path)?;
    let state = starship_state()?;
    let derived = starship_path()?;
    let mut old_derived = None;
    let mut derived_changed = false;
    if state == "managed" {
        crate::locale::admit_path(&derived).map_err(|_| "UI_THEME_STARSHIP_UNSAFE")?;
        let base = starship_base()?;
        crate::locale::admit_path(&base).map_err(|_| "UI_THEME_STARSHIP_UNSAFE")?;
        let raw = fs::read_to_string(base).map_err(|_| "UI_THEME_STARSHIP_UNAVAILABLE")?;
        if !raw.contains("# JDOT_THEME_PALETTES_V1") {
            return Err("UI_THEME_STARSHIP_NOT_MANAGED");
        }
        let mut config: toml::Value =
            toml::from_str(&raw).map_err(|_| "UI_THEME_STARSHIP_INVALID")?;
        // A transient child-process override must not be baked into the saved prompt.
        let id = preset.unwrap_or("mist");
        parse(id)?;
        config["palette"] = toml::Value::String(id.into());
        if id == "terminal-bright" {
            let colors = catalog()["presets"][id]["terminal_colors"]
                .as_object()
                .expect("built-in terminal palette");
            let palette = colors
                .iter()
                .map(|(role, value)| {
                    (
                        role.clone(),
                        toml::Value::String(value.as_str().expect("terminal color").into()),
                    )
                })
                .collect::<toml::map::Map<String, toml::Value>>();
            let table = config.as_table_mut().ok_or("UI_THEME_STARSHIP_INVALID")?;
            let palettes = table
                .entry("palettes")
                .or_insert_with(|| toml::Value::Table(Default::default()));
            palettes
                .as_table_mut()
                .ok_or("UI_THEME_STARSHIP_INVALID")?
                .insert(id.into(), toml::Value::Table(palette));
        }
        let data = toml::to_string(&config).map_err(|_| "UI_THEME_STARSHIP_INVALID")?;
        old_derived = Some(match fs::read(&derived) {
            Ok(b) => Some(b),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(_) => return Err("UI_THEME_STARSHIP_UNAVAILABLE"),
        });
        if old_derived.as_ref().and_then(Option::as_deref) != Some(data.as_bytes()) {
            atomic(&derived, data.as_bytes())?;
            derived_changed = true;
        }
    }
    let changed = before.as_deref() != preset;
    let result = if !changed {
        Ok(())
    } else if let Some(id) = preset {
        atomic(
            &path,
            format!("{}\n", json!({"schema_version":1,"preset":id})).as_bytes(),
        )
    } else if before.is_some() {
        fs::remove_file(&path).map_err(|_| "UI_THEME_WRITE_FAILED")
    } else {
        Ok(())
    };
    if let Err(reason) = result {
        if let Some(old) = old_derived.filter(|_| derived_changed) {
            if let Some(bytes) = old {
                atomic(&derived, &bytes)?;
            } else {
                fs::remove_file(&derived).map_err(|_| "UI_THEME_ROLLBACK_FAILED")?;
            }
        }
        return Err(reason);
    }
    Ok((changed || derived_changed, state))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_palette_is_foreground_only_and_ansi_fallback_never_uses_dark_blue() {
        for id in IDS {
            for role in catalog()["presets"][id]["colors"]
                .as_object()
                .unwrap()
                .keys()
            {
                let (r, g, b) = rgb(id, role);
                if id == "terminal-bright" {
                    assert_eq!(sgr_for(id, role, 24), sgr_for(id, role, 16));
                    assert_eq!(sgr_for(id, role, 256), sgr_for(id, role, 16));
                    assert!(sgr_for(id, role, 24).starts_with("\x1b[9"));
                } else {
                    assert_eq!(sgr_for(id, role, 24), format!("\x1b[38;2;{r};{g};{b}m"));
                    assert!(sgr_for(id, role, 256).starts_with("\x1b[38;5;"));
                }
                let plain = sgr_for(id, role, 16);
                assert!(!plain.contains("[34m") && !plain.contains("[4"));
            }
        }
        assert!(parse("paper").is_err());
        assert_ne!(rgb("rainbow", "host"), rgb("rainbow", "title"));
        assert_ne!(rgb("rainbow", "title"), rgb("rainbow", "version"));
    }
}

//! Process-local language resolution and an explicit, per-user CLI preference.
//! No startup hooks, child processes, networking or implicit preference writes.
use crate::{Locale, PromptTheme};
use serde_json::json;
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::OnceLock,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    English,
    Chinese,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Auto,
    English,
    Chinese,
}
impl Mode {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "auto" => Some(Self::Auto),
            "en" | "en-US" => Some(Self::English),
            "zh" | "zh-CN" => Some(Self::Chinese),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::English => "en",
            Self::Chinese => "zh-CN",
        }
    }
}
impl Language {
    pub fn name(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Chinese => "zh-CN",
        }
    }
}
pub fn from_system(value: &str) -> Language {
    if value
        .split(['-', '_', '.', '@'])
        .next()
        .is_some_and(|s| s.eq_ignore_ascii_case("zh"))
    {
        Language::Chinese
    } else {
        Language::English
    }
}
pub fn resolve(mode: Mode, system: &str) -> Language {
    match mode {
        Mode::Auto => from_system(system),
        Mode::English => Language::English,
        Mode::Chinese => Language::Chinese,
    }
}
pub fn config_home() -> io::Result<PathBuf> {
    let base = if let Some(path) = std::env::var_os("JERRY_CLI_CONFIG_HOME") {
        PathBuf::from(path)
    } else if cfg!(windows) {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .map(|p| p.join("JerryDotfiles"))
            .ok_or_else(|| io::Error::other("LOCALE_CONFIG_HOME_UNAVAILABLE"))?
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")))
            .map(|p| p.join("jerry-dotfiles"))
            .ok_or_else(|| io::Error::other("LOCALE_CONFIG_HOME_UNAVAILABLE"))?
    };
    if !base.is_absolute() {
        return Err(io::Error::other("LOCALE_CONFIG_HOME_NOT_ABSOLUTE"));
    }
    Ok(base)
}
pub fn config_path() -> io::Result<PathBuf> {
    Ok(config_home()?.join("locale.json"))
}
fn reparse(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}
pub fn admit_path(path: &Path) -> io::Result<()> {
    for p in path.ancestors() {
        match fs::symlink_metadata(p) {
            Ok(m) if reparse(&m) => return Err(io::Error::other("LOCALE_REPARSE_REFUSED")),
            Ok(m) if p == path && !m.is_file() => {
                return Err(io::Error::other("LOCALE_CONFIG_NOT_FILE"));
            }
            Ok(m) if p != path && !m.is_dir() => {
                return Err(io::Error::other("LOCALE_PARENT_NOT_DIRECTORY"));
            }
            Ok(_) => (),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e),
        }
    }
    Ok(())
}
pub fn read(path: &Path) -> io::Result<Mode> {
    let raw = if let Some(result) = crate::preferences::read_if_configured(path) {
        let Some(bytes) = result? else {
            return Ok(Mode::Auto);
        };
        bytes
    } else {
        admit_path(path)?;
        let file = match fs::File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Mode::Auto),
            Err(error) => return Err(error),
        };
        let mut bytes = Vec::new();
        file.take(4097).read_to_end(&mut bytes)?;
        bytes
    };
    if raw.len() > 4096 {
        return Err(io::Error::other("LOCALE_CONFIG_OVERSIZE"));
    }
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Preference {
        schema_version: u8,
        locale: String,
    }
    let value: Preference =
        serde_json::from_slice(&raw).map_err(|_| io::Error::other("LOCALE_CONFIG_INVALID"))?;
    if value.schema_version != 1 {
        return Err(io::Error::other("LOCALE_CONFIG_INVALID"));
    }
    Mode::parse(&value.locale).ok_or_else(|| io::Error::other("LOCALE_CONFIG_INVALID"))
}
pub fn save(path: &Path, mode: Mode) -> io::Result<()> {
    // Reject malformed prior preferences instead of destroying unknown content.
    read(path)?;
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("LOCALE_CONFIG_INVALID"))?;
    fs::create_dir_all(parent)?;
    admit_path(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // Only the new file is restricted. Existing directory permissions are never widened.
        let mut opts = atomic_write_file::AtomicWriteFile::options();
        opts.mode(0o600);
        let mut file = opts.open(path)?;
        writeln!(file, "{}", json!({"schema_version":1,"locale":mode.name()}))?;
        file.commit()?;
    }
    #[cfg(not(unix))]
    {
        let mut file = atomic_write_file::AtomicWriteFile::open(path)?;
        writeln!(file, "{}", json!({"schema_version":1,"locale":mode.name()}))?;
        file.commit()?;
    }
    Ok(())
}
pub fn system_locale() -> String {
    sys_locale::get_locale().unwrap_or_else(|| "en".into())
}
pub fn preference() -> io::Result<Mode> {
    read(&config_path()?)
}
pub fn language() -> Language {
    static LANGUAGE: OnceLock<Language> = OnceLock::new();
    *LANGUAGE.get_or_init(|| {
        let mode = std::env::var("JERRY_LOCALE")
            .ok()
            .as_deref()
            .and_then(Mode::parse)
            .unwrap_or_else(|| preference().unwrap_or(Mode::Auto));
        resolve(mode, &system_locale())
    })
}
pub fn choose(en: &str, zh: &str) -> String {
    choose_for(language(), en, zh).to_owned()
}
pub fn choose_for<'a>(language: Language, en: &'a str, zh: &'a str) -> &'a str {
    match language {
        Language::English => en,
        Language::Chinese => zh,
    }
}
pub fn prompt_theme() -> PromptTheme {
    PromptTheme {
        locale: match language() {
            Language::English => Locale::EnUs,
            Language::Chinese => Locale::ZhCn,
        },
        ..PromptTheme::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn language_selection_has_only_two_translated_modes() {
        for s in ["zh-CN", "zh_TW.UTF-8", "zh-Hant", "ZH-hk"] {
            assert_eq!(resolve(Mode::Auto, s), Language::Chinese);
        }
        for s in ["en-GB", "de-DE", "C", "", "zhang"] {
            assert_eq!(resolve(Mode::Auto, s), Language::English);
        }
        assert_eq!(resolve(Mode::English, "zh-CN"), Language::English);
        assert_eq!(resolve(Mode::Chinese, "en-US"), Language::Chinese);
        assert_eq!(Mode::parse("fr"), None);
    }
}

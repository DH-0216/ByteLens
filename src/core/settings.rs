//! Saved settings (theme, tray, default size limit, ignored folders).

use std::cell::RefCell;
use std::io;
use std::path::PathBuf;
use std::rc::Rc;

pub type Shared = Rc<RefCell<Settings>>;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ThemeChoice {
    Dark,
    Light,
    System,
}

/// What is behind the pages: a plain color, or glass drawn by Windows 11.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Backdrop {
    Solid,
    /// Tinted by the wallpaper.
    Mica,
    /// Frosted, showing what is behind the window.
    Acrylic,
}

impl Backdrop {
    pub const ALL: [Self; 3] = [Self::Solid, Self::Mica, Self::Acrylic];

    pub fn label(self) -> &'static str {
        match self {
            Backdrop::Solid => "Solid",
            Backdrop::Mica => "Mica",
            Backdrop::Acrylic => "Acrylic",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Unit {
    Mb,
    Gb,
}

impl Unit {
    pub fn label(self) -> &'static str {
        match self {
            Unit::Mb => "MB",
            Unit::Gb => "GB",
        }
    }

    pub fn bytes(self) -> u64 {
        match self {
            Unit::Mb => 1 << 20,
            Unit::Gb => 1 << 30,
        }
    }
}

pub struct Settings {
    pub theme: ThemeChoice,
    pub backdrop: Backdrop,
    /// Closing the window hides it in the system tray instead of quitting.
    pub tray: bool,
    pub min_size: u64,
    pub unit: Unit,
    pub ignored: Vec<String>,
    /// Why the last load or save failed.
    pub error: Option<String>,
    /// None when nothing may be written, so an unreadable file is not replaced.
    path: Option<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::Dark,
            backdrop: Backdrop::Solid,
            tray: false,
            min_size: 1,
            unit: Unit::Gb,
            ignored: Vec::new(),
            error: None,
            path: None,
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        let Some(path) = std::env::var_os("APPDATA")
            .map(|base| PathBuf::from(base).join("ByteLens").join("settings.txt"))
        else {
            return Self::default();
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => Self {
                path: Some(path),
                ..Self::parse(&text)
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => Self {
                path: Some(path),
                ..Self::default()
            },
            Err(e) => Self {
                error: Some(format!("Could not read saved settings: {e}")),
                ..Self::default()
            },
        }
    }

    pub fn save(&mut self) {
        let Some(path) = &self.path else { return };
        // Write beside the file, then swap, so a crash cannot leave it half written.
        let temp = path.with_extension("tmp");
        let result = std::fs::create_dir_all(path.parent().unwrap_or(path))
            .and_then(|()| std::fs::write(&temp, self.serialize()))
            .and_then(|()| std::fs::rename(&temp, path));
        self.error = result
            .err()
            .map(|e| format!("Could not save settings: {e}"));
    }

    /// Adds a folder to skip. Only full paths make sense.
    pub fn ignore(&mut self, folder: &str) -> Result<(), &'static str> {
        // The scan compares with Windows paths, which use backslashes.
        let folder = folder.trim().trim_matches('"').replace('/', "\\");
        if !std::path::Path::new(&folder).is_absolute() || folder.contains(['\r', '\n']) {
            return Err("Type a full path, such as C:\\Windows\\WinSxS");
        }
        if self.ignored.iter().any(|f| f.eq_ignore_ascii_case(&folder)) {
            return Err("That folder is already in the list");
        }
        self.ignored.push(folder);
        Ok(())
    }

    /// Unknown or damaged lines fall back to the default for that value.
    fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        for line in text.lines() {
            match line.split_once('=') {
                Some(("theme", "light")) => settings.theme = ThemeChoice::Light,
                Some(("theme", "system")) => settings.theme = ThemeChoice::System,
                Some(("backdrop", name)) => {
                    let named = Backdrop::ALL.into_iter().find(|b| b.label() == name);
                    settings.backdrop = named.unwrap_or(settings.backdrop);
                }
                Some(("tray", "on")) => settings.tray = true,
                Some(("min_size", value)) => {
                    settings.min_size = value.parse().unwrap_or(settings.min_size);
                }
                Some(("unit", "MB")) => settings.unit = Unit::Mb,
                Some(("unit", "GB")) => settings.unit = Unit::Gb,
                Some(("ignore", folder)) => {
                    let _ = settings.ignore(folder);
                }
                _ => {}
            }
        }
        settings
    }

    fn serialize(&self) -> String {
        let theme = match self.theme {
            ThemeChoice::Dark => "dark",
            ThemeChoice::Light => "light",
            ThemeChoice::System => "system",
        };
        let mut text = format!(
            "theme={theme}\nbackdrop={}\ntray={}\nmin_size={}\nunit={}\n",
            self.backdrop.label(),
            if self.tray { "on" } else { "off" },
            self.min_size,
            self.unit.label()
        );
        for folder in &self.ignored {
            text.push_str(&format!("ignore={folder}\n"));
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_text_reads_back_and_damage_falls_back() {
        let mut settings = Settings {
            theme: ThemeChoice::Light,
            backdrop: Backdrop::Acrylic,
            tray: true,
            min_size: 2,
            unit: Unit::Gb,
            ..Settings::default()
        };
        settings.ignore(r"C:\a = b").unwrap();
        assert!(settings.ignore(r"c:\A = B").is_err());
        assert!(settings.ignore("relative").is_err());

        let mut slashes = Settings::default();
        slashes.ignore("C:/Windows/WinSxS").unwrap();
        assert_eq!(slashes.ignored, [r"C:\Windows\WinSxS"]);

        let read = Settings::parse(&settings.serialize());
        assert_eq!(
            (read.theme, read.tray, read.min_size, read.unit),
            (ThemeChoice::Light, true, 2, Unit::Gb)
        );
        assert_eq!(read.backdrop, Backdrop::Acrylic);
        assert_eq!(read.ignored, [r"C:\a = b"]);

        let damaged = Settings::parse("min_size=lots\nbackdrop=none\nnonsense");
        assert_eq!(damaged.backdrop, Backdrop::Solid);
        assert_eq!((damaged.theme, damaged.min_size), (ThemeChoice::Dark, 1));
        assert_eq!(Settings::parse("unit=MB").unit, Unit::Mb);
    }
}

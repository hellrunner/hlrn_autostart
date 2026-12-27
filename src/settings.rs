//! The user's choices, kept in settings.json next to the history.
use crate::model::Tab;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Percent, 30..=100.
    pub opacity: u8,
    pub texture: bool,
    pub start_tab: Tab,
    pub show_system: bool,
    pub mark_new: bool,
    /// Seconds offered for an entry that has no delay yet.
    pub delay: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self { opacity: 80, texture: true, start_tab: Tab::Advice, show_system: false, mark_new: true, delay: 30 }
    }
}

impl Settings {
    pub fn load(dir: &Path) -> Self {
        let mut s: Self = match std::fs::read(dir.join("settings.json")) {
            Ok(b) => serde_json::from_slice(&b).unwrap_or_default(),
            // Version 1.0 kept only the opacity.
            Err(_) => Self { opacity: std::fs::read_to_string(dir.join("opacity.txt")).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(80), ..Self::default() },
        };
        s.opacity = s.opacity.clamp(30, 100);
        s.delay = s.delay.clamp(1, 3600);
        s
    }

    pub fn save(&self, dir: &Path) {
        if let Ok(b) = serde_json::to_vec_pretty(self) {
            let _ = std::fs::create_dir_all(dir);
            let _ = std::fs::write(dir.join("settings.json"), b);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_and_save() {
        let dir = std::env::temp_dir().join(format!("autostart-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(Settings::load(&dir), Settings::default());
        std::fs::write(dir.join("opacity.txt"), "55").unwrap();
        assert_eq!(Settings::load(&dir).opacity, 55);
        let s = Settings { delay: 90, start_tab: Tab::Tasks, texture: false, ..Default::default() };
        s.save(&dir);
        assert_eq!(Settings::load(&dir), s);
        std::fs::write(dir.join("settings.json"), r#"{"opacity": 3, "delay": 0}"#).unwrap();
        let s = Settings::load(&dir);
        assert_eq!((s.opacity, s.delay, s.mark_new), (30, 1, true));
        std::fs::write(dir.join("settings.json"), "junk").unwrap();
        assert_eq!(Settings::load(&dir), Settings::default());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

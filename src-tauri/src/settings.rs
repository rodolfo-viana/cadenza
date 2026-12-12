//! Application preferences and the recent-files list.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const MAX_RECENT: usize = 12;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// "system", "dark" or "light".
    pub ui_theme: String,
    /// Interface language code (see ui/js/i18n.js); English by default.
    pub language: String,
    /// Theme preselected for new presentations.
    pub default_theme: String,
    /// "16:9", "16:10" or "4:3".
    pub default_aspect: String,
    pub recent: Vec<String>,
    pub snap: bool,
    pub show_grid: bool,
    pub grid_size: u32,
    /// Open the presenter display when playing.
    pub presenter_view: bool,
    /// Show the inspector panel.
    pub show_inspector: bool,
    /// Show the speaker-notes panel.
    pub show_notes: bool,
    /// Rulers around the canvas.
    pub show_rulers: bool,
    /// Show (and snap to) the document's guides.
    pub show_guides: bool,
    /// The teleprompter box of the presenter display.
    pub teleprompter: Teleprompter,
    /// Look for a newer version when Cadenza starts.
    pub check_updates: bool,
    /// A version the person chose to skip: not offered at startup.
    pub skipped_update: String,
    /// The name review comments are signed with; empty for the
    /// presentation's author.
    pub comment_author: String,
}

/// The teleprompter: a box in the presenter display that scrolls the current
/// slide's speaker notes. It never appears in the audience window.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Teleprompter {
    /// Show the box when a show starts.
    pub enabled: bool,
    /// Scrolling speed in pixels per second.
    pub speed: f64,
    /// Start scrolling by itself on every slide.
    pub auto_start: bool,
    pub font_size: f64,
    /// Font family; empty for the interface font.
    pub font_family: String,
    pub line_height: f64,
    pub text_color: String,
    pub background: String,
    /// Background opacity, 0–1.
    pub opacity: f64,
    /// Mirrored text, for teleprompter glass.
    pub mirror: bool,
    /// Reading line across the middle of the box.
    pub guide: bool,
    /// Position and size as fractions of the presenter display.
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Default for Teleprompter {
    fn default() -> Self {
        Teleprompter {
            enabled: false,
            speed: 40.0,
            auto_start: true,
            font_size: 32.0,
            font_family: String::new(),
            line_height: 1.5,
            text_color: "#f8fafc".into(),
            background: "#111827".into(),
            opacity: 0.9,
            mirror: false,
            guide: true,
            // Top center, below where laptop webcams usually are.
            x: 0.25,
            y: 0.02,
            width: 0.5,
            height: 0.3,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            ui_theme: "system".into(),
            language: "en".into(),
            default_theme: crate::themes::DEFAULT_THEME.into(),
            default_aspect: "16:9".into(),
            recent: Vec::new(),
            snap: true,
            show_grid: false,
            grid_size: 40,
            presenter_view: true,
            show_inspector: true,
            show_notes: true,
            show_rulers: true,
            show_guides: true,
            teleprompter: Teleprompter::default(),
            check_updates: true,
            skipped_update: String::new(),
            comment_author: String::new(),
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Settings {
        fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        crate::util::write_atomic(path, &serde_json::to_vec_pretty(self)?, false)?;
        Ok(())
    }

    pub fn add_recent(&mut self, file: &Path) {
        let s = file.to_string_lossy().to_string();
        self.recent.retain(|r| r != &s);
        self.recent.insert(0, s);
        self.recent.truncate(MAX_RECENT);
    }

    pub fn remove_recent(&mut self, file: &str) {
        self.recent.retain(|r| r != file);
    }

    /// Recent files that still exist.
    pub fn existing_recent(&self) -> Vec<RecentFile> {
        self.recent
            .iter()
            .map(PathBuf::from)
            .filter(|p| p.exists())
            .map(|p| RecentFile {
                name: p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
                folder: p.parent().map(|d| d.to_string_lossy().to_string()).unwrap_or_default(),
                modified: fs::metadata(&p)
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0),
                path: p.to_string_lossy().to_string(),
            })
            .collect()
    }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RecentFile {
    pub path: String,
    pub name: String,
    pub folder: String,
    pub modified: u64,
}

/// Whether the file still holds settings of the AI assistant that Cadenza
/// 0.1 had (unknown settings are dropped the next time the file is saved).
pub fn has_ai_settings(path: &Path) -> bool {
    fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .is_some_and(|v| v.get("aiEnabled").is_some())
}

/// Slide size for an aspect ratio name.
pub fn aspect_size(aspect: &str) -> (u32, u32) {
    match aspect {
        "4:3" => (1024, 768),
        "16:10" => (1280, 800),
        "1:1" => (1080, 1080),
        _ => (1280, 720),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_list_is_deduplicated_and_bounded() {
        let mut s = Settings::default();
        for i in 0..20 {
            s.add_recent(Path::new(&format!("/tmp/{i}.cadenza")));
        }
        s.add_recent(Path::new("/tmp/5.cadenza"));
        assert_eq!(s.recent.len(), MAX_RECENT);
        assert_eq!(s.recent[0], "/tmp/5.cadenza");
        assert_eq!(s.recent.iter().filter(|r| *r == "/tmp/5.cadenza").count(), 1);
    }

    #[test]
    fn settings_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("cfg/settings.json");
        let s = Settings {
            ui_theme: "light".into(),
            ..Default::default()
        };
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p), s);
        assert_eq!(Settings::load(&dir.path().join("missing.json")), Settings::default());
    }

    #[test]
    fn partial_teleprompter_settings_keep_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.json");
        fs::write(&p, r#"{"uiTheme": "dark"}"#).unwrap();
        assert_eq!(Settings::load(&p).teleprompter, Teleprompter::default());
        fs::write(&p, r#"{"teleprompter": {"enabled": true, "speed": 80}}"#).unwrap();
        let s = Settings::load(&p);
        assert!(s.teleprompter.enabled);
        assert_eq!(s.teleprompter.speed, 80.0);
        assert_eq!(s.teleprompter.font_size, Teleprompter::default().font_size);
        assert!(s.presenter_view);
        assert!(s.check_updates);
    }

    #[test]
    fn ai_settings_of_older_versions_are_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.json");
        fs::write(&p, r#"{"uiTheme": "dark", "aiEnabled": true, "aiProvider": "openai"}"#).unwrap();
        assert!(has_ai_settings(&p));
        let s = Settings::load(&p);
        assert_eq!(s.ui_theme, "dark");
        s.save(&p).unwrap();
        assert!(!has_ai_settings(&p));
        assert!(!has_ai_settings(&dir.path().join("missing.json")));
    }
}

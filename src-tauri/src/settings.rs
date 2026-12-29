//! What is remembered between starts.

use crate::family;
use havan_core::pack::{Kind, Level};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub language: String,
    /// How folders look that were not arranged by hand.
    pub look: Look,
    /// How the others do.
    pub looks: BTreeMap<PathBuf, Look>,
    pub hidden: bool,
    /// Where it opens: the last folder, or Downloads.
    pub last: bool,
    pub folder: Option<PathBuf>,
    /// Folders the user has put into the sidebar.
    pub pinned: Vec<PathBuf>,
    /// What the user has taken away from it: `music`, `bin`, `D:\`.
    pub unlisted: Vec<String>,
    /// From top to bottom, once the user has arranged it.
    pub order: Vec<String>,
    /// What has been in Downloads for a month goes to the bin.
    pub sweep: bool,
    pub pack: Pack,
    /// Asked once whether archives should be opened here.
    pub greeted: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Look {
    /// `list` or `grid`.
    pub view: String,
    /// `name`, `time`, `size` or `kind`.
    pub sort: String,
    pub descending: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pack {
    pub kind: Kind,
    pub level: Level,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: String::new(),
            look: Look { view: "list".into(), sort: "name".into(), descending: false },
            looks: BTreeMap::new(),
            hidden: false,
            last: true,
            folder: None,
            pinned: Vec::new(),
            unlisted: Vec::new(),
            order: Vec::new(),
            sweep: true,
            pack: Pack { kind: Kind::Zip, level: Level::Normal },
            greeted: false,
        }
    }
}

impl Settings {
    pub fn load(file: &Path) -> Self {
        let raw = std::fs::read(file).ok();
        let mut s: Self = raw.as_deref().and_then(|data| serde_json::from_slice(data).ok()).unwrap_or_default();
        // before there was a choice everything was said in Ukrainian
        let before = if s.language.is_empty() && raw.is_some() { "uk" } else { s.language.as_str() };
        s.language = family::language(&["STAQ"], Some(before));
        s
    }

    /// A crash half-way must not lose them.
    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        let half = file.with_extension("new");
        std::fs::write(&half, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(half, file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_strange_files() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        let usual = |language: &str| Settings { language: language.into(), ..Settings::default() };
        assert_eq!(Settings::load(&file), usual("en"));
        std::fs::write(&file, "{ broken").unwrap();
        assert_eq!(Settings::load(&file), usual("uk"));
        std::fs::write(&file, r#"{ "theme": "dark", "hidden": true, "from_the_future": 1 }"#).unwrap();
        assert!(Settings::load(&file).hidden);
        let mut s = usual("ro");
        s.pinned.push("C:\\x".into());
        s.save(&file).unwrap();
        assert_eq!(Settings::load(&file), s);
    }
}

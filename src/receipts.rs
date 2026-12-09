//! 入れた道具の記録（installed.toml）。

use anyhow::{Context, Result};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Receipt {
    pub commit: String,
    pub version: String,
    pub installed_at: String,
    pub path: PathBuf,
    #[serde(default)]
    pub links: Vec<PathBuf>,
}

#[derive(Debug, Default)]
pub struct Receipts {
    pub apps: IndexMap<String, Receipt>,
}

impl Receipts {
    pub fn load(path: &Path) -> Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let apps = toml::from_str(&text)
                    .with_context(|| format!("{} が読めません", path.display()))?;
                Ok(Self { apps })
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e).with_context(|| format!("{} が読めません", path.display())),
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = format!(
            "# Mizuya（水屋）が入れた道具の記録。手で直さなくてよい。\n\n{}",
            toml::to_string_pretty(&self.apps)?
        );
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_starts_empty() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state/installed.toml");
        assert!(Receipts::load(&path).unwrap().apps.is_empty());

        let mut r = Receipts::default();
        r.apps.insert(
            "chanoma".into(),
            Receipt {
                commit: "6ddd0d9".into(),
                version: "1.0.0".into(),
                installed_at: "2026-12-09T12:00:00+09:00".into(),
                path: "/Applications/Chanoma.app".into(),
                links: vec!["/opt/homebrew/bin/ma".into()],
            },
        );
        r.save(&path).unwrap();
        let back = Receipts::load(&path).unwrap();
        assert_eq!(back.apps["chanoma"], r.apps["chanoma"]);
    }
}

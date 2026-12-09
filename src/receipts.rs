//! 入れた道具の記録（installed.toml）。

use anyhow::{Context, Result};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// どこから入れたか。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    /// 手元（またはclone した）リポジトリからビルドした。
    #[default]
    Source,
    /// GitHub Releases のビルド済みの .app を落とした。
    Release,
}

impl Channel {
    pub fn label(self) -> &'static str {
        match self {
            Channel::Source => "ビルド",
            Channel::Release => "リリース",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Receipt {
    #[serde(default)]
    pub from: Channel,
    /// ビルドしたコミット（from = "source"）。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub commit: String,
    /// 落としたリリースのタグ（from = "release"）。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tag: String,
    pub version: String,
    pub installed_at: String,
    pub path: PathBuf,
    #[serde(default)]
    pub links: Vec<PathBuf>,
}

impl Receipt {
    /// 新旧を比べる値：ビルドならコミット、リリースならタグ。
    pub fn revision(&self) -> &str {
        match self.from {
            Channel::Source => &self.commit,
            Channel::Release => &self.tag,
        }
    }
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
                from: Channel::Source,
                commit: "6ddd0d9".into(),
                tag: String::new(),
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

    #[test]
    fn older_records_were_builds() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("installed.toml");
        std::fs::write(
            &path,
            "[kakemono]\ncommit = \"16808d5\"\nversion = \"0.1.0\"\ninstalled_at = \"x\"\npath = \"/Applications/Kakemono.app\"\n",
        )
        .unwrap();
        let r = &Receipts::load(&path).unwrap().apps["kakemono"];
        assert_eq!(r.from, Channel::Source);
        assert_eq!(r.revision(), "16808d5");
    }
}

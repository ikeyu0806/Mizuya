//! 道具の一覧（apps.toml）。

use anyhow::{bail, Context, Result};
use indexmap::IndexMap;
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// ビルドしたときのリポジトリにある apps.toml。起動のたびにここを読む。
pub const REPO_MANIFEST: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/apps.toml");
/// リポジトリが見つからないときに使う、ビルドに埋め込んだ一覧。
pub const EMBEDDED_MANIFEST: &str = include_str!("../apps.toml");

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub apps: IndexMap<String, App>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct App {
    /// .app の名前（拡張子なし）。
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// 手元のリポジトリ。`~` で始めてよい。
    pub repo: String,
    /// GitHub のリポジトリ（owner/name）。リリースを取ってくる先で、
    /// 手元にリポジトリがないときの clone 元にもなる。
    pub github: Option<String>,
    #[serde(default = "default_branch")]
    pub branch: String,
    pub bundle_id: String,
    /// リポジトリの直下で zsh に渡すビルドのコマンド。
    pub build: String,
    /// ビルドでできる .app の、リポジトリからの相対パス。
    pub product: String,
    /// PATH に張るコマンド名 → リポジトリからの相対パス。
    #[serde(default)]
    pub links: IndexMap<String, String>,
    /// 入れ替えたら終了させて開き直すか。
    #[serde(default)]
    pub restart: bool,
}

fn default_branch() -> String {
    "main".to_string()
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Self> {
        let manifest: Manifest = toml::from_str(text).context("apps.toml が読めません")?;
        for (key, app) in &manifest.apps {
            if !app.product.ends_with(".app") {
                bail!("apps.toml の {key}: product は .app で終わるパスにしてください");
            }
            if Path::new(&app.product).file_stem().and_then(|s| s.to_str()) != Some(&app.name) {
                bail!("apps.toml の {key}: product の .app の名前が name（{}）と違います", app.name);
            }
        }
        Ok(manifest)
    }

    /// リポジトリの apps.toml、なければ埋め込みの一覧を読む。
    pub fn load() -> Result<Self> {
        match std::fs::read_to_string(REPO_MANIFEST) {
            Ok(text) => Self::parse(&text).with_context(|| REPO_MANIFEST.to_string()),
            Err(_) => Self::parse(EMBEDDED_MANIFEST),
        }
    }

    pub fn get(&self, key: &str) -> Result<&App> {
        self.apps.get(key).with_context(|| {
            let names: Vec<_> = self.apps.keys().map(String::as_str).collect();
            format!("{key} というアプリは一覧にありません（{}）", names.join(", "))
        })
    }
}

impl App {
    pub fn repo_path(&self, home: &Path) -> PathBuf {
        expand_tilde(&self.repo, home)
    }

    pub fn app_file_name(&self) -> String {
        format!("{}.app", self.name)
    }

    /// リリースに添付する zip の名前。
    pub fn asset_name(&self) -> String {
        format!("{}.zip", self.name)
    }

    pub fn clone_url(&self) -> Option<String> {
        self.github.as_ref().map(|g| format!("https://github.com/{g}.git"))
    }
}

pub fn expand_tilde(path: &str, home: &Path) -> PathBuf {
    if path == "~" {
        home.to_path_buf()
    } else if let Some(rest) = path.strip_prefix("~/") {
        home.join(rest)
    } else {
        PathBuf::from(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_list_parses() {
        let m = Manifest::parse(EMBEDDED_MANIFEST).unwrap();
        let keys: Vec<_> = m.apps.keys().map(String::as_str).collect();
        assert_eq!(keys, ["temae", "chanoma", "sumidemae", "kaiki", "chashaku", "kakemono"]);
        for app in m.apps.values() {
            assert!(app.bundle_id.starts_with("dev.ikeyu."), "{}", app.name);
            assert_eq!(app.branch, "main");
        }
        assert!(m.get("kakemono").unwrap().restart);
        assert!(!m.get("temae").unwrap().restart);
        assert_eq!(m.get("chanoma").unwrap().links["ma"], "bin/ma");
        for app in m.apps.values() {
            assert_eq!(app.github.as_deref(), Some(format!("ikeyu0806/{}", app.name).as_str()));
        }
        assert_eq!(
            m.get("kaiki").unwrap().clone_url().as_deref(),
            Some("https://github.com/ikeyu0806/Kaiki.git")
        );
    }

    #[test]
    fn unknown_names_list_the_known_ones() {
        let m = Manifest::parse(EMBEDDED_MANIFEST).unwrap();
        let err = m.get("natsume").unwrap_err().to_string();
        assert!(err.contains("natsume") && err.contains("temae"), "{err}");
    }

    #[test]
    fn product_must_match_the_name() {
        let text = r#"
            [apps.x]
            name = "X"
            repo = "~/x"
            bundle_id = "dev.ikeyu.x"
            build = "true"
            product = "build/Y.app"
        "#;
        assert!(Manifest::parse(text).is_err());
    }

    #[test]
    fn unknown_keys_are_rejected() {
        let text = r#"
            [apps.x]
            name = "X"
            repo = "~/x"
            bundle_id = "dev.ikeyu.x"
            build = "true"
            product = "build/X.app"
            restrat = true
        "#;
        assert!(Manifest::parse(text).is_err());
    }

    #[test]
    fn tilde_expands_to_home() {
        let home = Path::new("/Users/someone");
        assert_eq!(expand_tilde("~/workspace/a", home), home.join("workspace/a"));
        assert_eq!(expand_tilde("~", home), home);
        assert_eq!(expand_tilde("/opt/a", home), PathBuf::from("/opt/a"));
    }
}

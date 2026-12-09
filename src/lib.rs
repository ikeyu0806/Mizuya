//! Mizuya（水屋）— 自作の macOS アプリを手元のリポジトリからビルドして入れる・新しくする。

pub mod git;
pub mod macos;
pub mod manifest;
pub mod receipts;

use anyhow::{bail, Context, Result};
use git::{short, Source};
use manifest::App;
use receipts::{Receipt, Receipts};
use std::path::{Path, PathBuf};
use std::process::Command;

/// 水屋が使う場所。テストでは一時フォルダに差し替える。
#[derive(Debug, Clone)]
pub struct Paths {
    pub home: PathBuf,
    /// 入れる先（/Applications）。
    pub applications: PathBuf,
    /// 作業場の親（~/Library/Caches/dev.ikeyu.mizuya/src）。
    pub workspaces: PathBuf,
    /// 記録（~/Library/Application Support/dev.ikeyu.mizuya/installed.toml）。
    pub receipts: PathBuf,
    /// コマンドを張る先（/opt/homebrew/bin か /usr/local/bin）。
    pub bin: PathBuf,
}

impl Paths {
    pub fn system() -> Result<Self> {
        let home = PathBuf::from(std::env::var_os("HOME").context("HOME が分かりません")?);
        let bin = if Path::new("/opt/homebrew/bin").is_dir() {
            PathBuf::from("/opt/homebrew/bin")
        } else {
            PathBuf::from("/usr/local/bin")
        };
        Ok(Self {
            applications: PathBuf::from("/Applications"),
            workspaces: home.join("Library/Caches/dev.ikeyu.mizuya/src"),
            receipts: home.join("Library/Application Support/dev.ikeyu.mizuya/installed.toml"),
            bin,
            home,
        })
    }
}

/// 一つの道具の今の様子。
#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    NotInstalled,
    /// .app はあるが水屋の記録がない（install.sh などで入れたもの）。
    Untracked,
    /// 記録はあるが .app がない（手で消したなど）。
    Missing,
    UpToDate,
    Outdated,
    /// リポジトリが読めず、最新のコミットが分からない。
    Unknown,
}

impl Status {
    pub fn needs_install(&self) -> bool {
        matches!(self, Status::Untracked | Status::Missing | Status::Outdated)
    }

    pub fn is_installed(&self) -> bool {
        !matches!(self, Status::NotInstalled)
    }

    pub fn label(&self) -> &'static str {
        match self {
            Status::NotInstalled => "入っていない",
            Status::Untracked => "記録なし（水屋の外で入れたもの）",
            Status::Missing => "記録はあるが .app がない",
            Status::UpToDate => "最新",
            Status::Outdated => "新しいコミットあり",
            Status::Unknown => "リポジトリが読めない",
        }
    }
}

pub fn classify(app_exists: bool, receipt: Option<&Receipt>, latest: Option<&str>) -> Status {
    match (app_exists, receipt, latest) {
        (false, None, _) => Status::NotInstalled,
        (false, Some(_), _) => Status::Missing,
        (true, None, _) => Status::Untracked,
        (true, Some(_), None) => Status::Unknown,
        (true, Some(r), Some(latest)) if r.commit == latest => Status::UpToDate,
        (true, Some(_), Some(_)) => Status::Outdated,
    }
}

pub struct AppState {
    pub dest: PathBuf,
    pub source: Result<Source, String>,
    pub latest: Result<String, String>,
    pub receipt: Option<Receipt>,
    pub status: Status,
}

#[derive(Debug, Default, Clone, Copy)]
pub struct InstallOptions {
    pub force: bool,
    pub restart: bool,
}

pub struct Mizuya {
    pub paths: Paths,
    pub receipts: Receipts,
}

impl Mizuya {
    pub fn open(paths: Paths) -> Result<Self> {
        let receipts = Receipts::load(&paths.receipts)?;
        Ok(Self { paths, receipts })
    }

    pub fn dest(&self, app: &App) -> PathBuf {
        self.paths.applications.join(app.app_file_name())
    }

    pub fn state(&self, key: &str, app: &App) -> AppState {
        let dest = self.dest(app);
        let source = Source::resolve(&app.repo_path(&self.paths.home), app.remote.as_deref())
            .map_err(|e| e.to_string());
        let latest = match &source {
            Ok(s) => s.latest_commit(&app.branch).map_err(|e| e.to_string()),
            Err(e) => Err(e.clone()),
        };
        let receipt = self.receipts.apps.get(key).cloned();
        let status = classify(dest.exists(), receipt.as_ref(), latest.as_deref().ok());
        AppState { dest, source, latest, receipt, status }
    }

    /// 入れる（入れ直す）。何もしなかったら false。
    pub fn install(&mut self, key: &str, app: &App, opts: InstallOptions) -> Result<bool> {
        let state = self.state(key, app);
        let source = state.source.map_err(anyhow::Error::msg)?;
        let latest = state.latest.map_err(anyhow::Error::msg)?;
        if state.status == Status::UpToDate && !opts.force {
            println!("{}: 最新です（{}）", app.name, short(&latest));
            return Ok(false);
        }

        let workspace = self.paths.workspaces.join(key);
        println!("==> {}: {} の {} を作業場にそろえます", app.name, source.describe(), app.branch);
        let commit = git::prepare_workspace(&source, &app.branch, &workspace)?;
        println!("==> {}: {} をビルドします（{}）", app.name, short(&commit), app.build);
        build(&workspace, &app.build)?;

        let product = workspace.join(&app.product);
        if !product.is_dir() {
            bail!("ビルドは終わりましたが {} がありません", product.display());
        }
        if let Some(id) = macos::plist_value(&product, "CFBundleIdentifier") {
            if id != app.bundle_id {
                eprintln!("注意: {} の bundle id は {id} で、apps.toml の {} と違います", app.name, app.bundle_id);
            }
        }

        let dest = state.dest;
        let staging = self.paths.applications.join(format!(".{}.mizuya-new", app.app_file_name()));
        remove_if_exists(&staging)?;
        macos::copy_bundle(&product, &staging)?;
        macos::remove_quarantine(&staging);
        if macos::ensure_signed(&staging)? {
            println!("    署名が通らなかったので、アドホック署名をし直しました");
        }

        let running = macos::is_running(&app.bundle_id);
        let mut restart = running && (opts.restart || app.restart);
        if restart && macos::running_inside(&dest) {
            println!("    mizuya が {} の中で動いているので、終了させずに入れ替えます", app.name);
            restart = false;
        }
        if restart {
            println!("==> {} を終了します", app.name);
            macos::quit(&app.bundle_id)?;
        }

        self.swap(&staging, &dest, app)?;
        let links = self.link(key, app, &source, &workspace)?;
        let version = macos::bundle_version(&dest).unwrap_or_else(|| "?".into());
        self.receipts.apps.insert(
            key.to_string(),
            Receipt {
                commit: commit.clone(),
                version: version.clone(),
                installed_at: chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false),
                path: dest.clone(),
                links,
            },
        );
        self.receipts.save(&self.paths.receipts)?;
        println!("==> {} {version}（{}）を {} に入れました", app.name, short(&commit), dest.display());

        if restart {
            macos::open(&dest)?;
            println!("    {} を開き直しました", app.name);
        } else if running {
            println!("    {} は起動中です。開き直すと新しい版になります", app.name);
        }
        Ok(true)
    }

    /// staging を dest に差し替える。古いほうはゴミ箱へ。
    fn swap(&self, staging: &Path, dest: &Path, app: &App) -> Result<()> {
        if !dest.exists() {
            std::fs::rename(staging, dest)?;
            return Ok(());
        }
        let old = self.paths.applications.join(format!(".{}.mizuya-old", app.app_file_name()));
        remove_if_exists(&old)?;
        std::fs::rename(dest, &old).with_context(|| format!("{} を動かせません", dest.display()))?;
        if let Err(e) = std::fs::rename(staging, dest) {
            let _ = std::fs::rename(&old, dest);
            return Err(e).with_context(|| format!("{} に入れられません", dest.display()));
        }
        macos::trash(&old, &self.paths.home, &app.app_file_name())
    }

    fn link(&self, key: &str, app: &App, source: &Source, workspace: &Path) -> Result<Vec<PathBuf>> {
        let base = match source {
            Source::Local(repo) => repo.as_path(),
            Source::Remote(_) => workspace,
        };
        let mut made = Vec::new();
        for (name, rel) in &app.links {
            let target = base.join(rel);
            let link = self.paths.bin.join(name);
            match std::fs::symlink_metadata(&link) {
                Ok(meta) if meta.file_type().is_symlink() => std::fs::remove_file(&link)?,
                Ok(_) => {
                    eprintln!("注意: {} はリンクではないファイルなので、そのままにします", link.display());
                    continue;
                }
                Err(_) => {}
            }
            std::os::unix::fs::symlink(&target, &link)
                .with_context(|| format!("{} を張れません（{key}）", link.display()))?;
            println!("    {} -> {}", link.display(), target.display());
            made.push(link);
        }
        Ok(made)
    }

    pub fn uninstall(&mut self, key: &str, app: &App) -> Result<()> {
        let dest = self.dest(app);
        let receipt = self.receipts.apps.get(key).cloned();
        if !dest.exists() && receipt.is_none() {
            println!("{} は入っていません", app.name);
            return Ok(());
        }
        if dest.exists() {
            if macos::is_running(&app.bundle_id) {
                bail!("{} は起動中です。終了してからもう一度実行してください", app.name);
            }
            macos::trash(&dest, &self.paths.home, &app.app_file_name())?;
            println!("==> {} をゴミ箱に移しました", dest.display());
        }
        for link in receipt.iter().flat_map(|r| &r.links) {
            if std::fs::symlink_metadata(link).map(|m| m.file_type().is_symlink()).unwrap_or(false) {
                std::fs::remove_file(link)?;
                println!("    {} を外しました", link.display());
            }
        }
        if self.receipts.apps.shift_remove(key).is_some() {
            self.receipts.save(&self.paths.receipts)?;
        }
        Ok(())
    }
}

fn remove_if_exists(path: &Path) -> Result<()> {
    if path.exists() {
        std::fs::remove_dir_all(path).with_context(|| format!("{} を消せません", path.display()))?;
    }
    Ok(())
}

fn build(dir: &Path, command: &str) -> Result<()> {
    let mut cmd = Command::new("/bin/zsh");
    cmd.arg("-c").arg(command).current_dir(dir);
    // 兄弟のリポジトリの install.sh と同じく、Xcode 本体のツールを使う。
    let xcode = "/Applications/Xcode.app/Contents/Developer";
    if std::env::var_os("DEVELOPER_DIR").is_none() && Path::new(xcode).is_dir() {
        cmd.env("DEVELOPER_DIR", xcode);
    }
    let status = cmd.status().context("zsh が実行できません")?;
    if !status.success() {
        bail!("ビルドに失敗しました（{command}）");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::tests::sh;
    use crate::manifest::Manifest;

    fn receipt(commit: &str) -> Receipt {
        Receipt {
            commit: commit.into(),
            version: "1.0.0".into(),
            installed_at: String::new(),
            path: PathBuf::new(),
            links: vec![],
        }
    }

    #[test]
    fn classify_compares_commits() {
        let r = receipt("abc");
        assert_eq!(classify(false, None, Some("abc")), Status::NotInstalled);
        assert_eq!(classify(false, Some(&r), Some("abc")), Status::Missing);
        assert_eq!(classify(true, None, Some("abc")), Status::Untracked);
        assert_eq!(classify(true, Some(&r), None), Status::Unknown);
        assert_eq!(classify(true, Some(&r), Some("abc")), Status::UpToDate);
        assert_eq!(classify(true, Some(&r), Some("def")), Status::Outdated);
        assert!(Status::Untracked.needs_install());
        assert!(!Status::UpToDate.needs_install());
        assert!(!Status::NotInstalled.is_installed());
    }

    /// 一時フォルダの中で、作ったリポジトリから偽の .app を入れ、新しくし、外す。
    #[test]
    fn install_update_uninstall_round_trip() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let home = root.join("home");
        let repo = home.join("workspace/fake");
        for dir in [&repo, &home.join(".Trash"), &root.join("Applications"), &root.join("bin")] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let build = r#"#!/bin/zsh
set -e
app=build/Fake.app
mkdir -p $app/Contents/MacOS
printf '#!/bin/sh\necho %s\n' "$(cat version)" > $app/Contents/MacOS/Fake
chmod +x $app/Contents/MacOS/Fake
cat > $app/Contents/Info.plist <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>dev.ikeyu.mizuya-test</string>
<key>CFBundleExecutable</key><string>Fake</string>
<key>CFBundleShortVersionString</key><string>$(cat version)</string>
</dict></plist>
EOF
"#;
        std::fs::write(repo.join("build.sh"), build).unwrap();
        sh(&repo, "chmod +x build.sh && mkdir bin && printf '#!/bin/sh\\n' > bin/fake && echo 0.1.0 > version \
            && printf 'build/\\n' > .gitignore && git init -q -b main && git add -A && git commit -qm one");

        let manifest = Manifest::parse(
            r#"
            [apps.fake]
            name = "Fake"
            repo = "~/workspace/fake"
            bundle_id = "dev.ikeyu.mizuya-test"
            build = "./build.sh"
            product = "build/Fake.app"
            links = { fake = "bin/fake" }
            "#,
        )
        .unwrap();
        let app = manifest.get("fake").unwrap();
        let paths = Paths {
            home: home.clone(),
            applications: root.join("Applications"),
            workspaces: root.join("cache/src"),
            receipts: root.join("state/installed.toml"),
            bin: root.join("bin"),
        };
        let dest = paths.applications.join("Fake.app");

        let mut m = Mizuya::open(paths.clone()).unwrap();
        assert_eq!(m.state("fake", app).status, Status::NotInstalled);
        assert!(m.install("fake", app, InstallOptions::default()).unwrap());
        assert_eq!(macos::bundle_version(&dest).as_deref(), Some("0.1.0"));
        assert_eq!(std::fs::read_link(root.join("bin/fake")).unwrap(), repo.join("bin/fake"));

        // 記録は読み直しても残っていて、もう一度 install しても何もしない。
        let mut m = Mizuya::open(paths.clone()).unwrap();
        assert_eq!(m.state("fake", app).status, Status::UpToDate);
        assert!(!m.install("fake", app, InstallOptions::default()).unwrap());

        // main が進むと outdated になり、update で入れ替わる。古いほうはゴミ箱へ。
        sh(&repo, "echo 0.2.0 > version && git commit -qam two");
        assert_eq!(m.state("fake", app).status, Status::Outdated);
        assert!(m.install("fake", app, InstallOptions::default()).unwrap());
        assert_eq!(macos::bundle_version(&dest).as_deref(), Some("0.2.0"));
        assert_eq!(m.state("fake", app).status, Status::UpToDate);
        let trashed = home.join(".Trash/Fake.app");
        assert_eq!(macos::bundle_version(&trashed).as_deref(), Some("0.1.0"));
        assert!(!paths.applications.join(".Fake.app.mizuya-new").exists());
        assert!(!paths.applications.join(".Fake.app.mizuya-old").exists());

        m.uninstall("fake", app).unwrap();
        assert!(!dest.exists());
        assert!(std::fs::symlink_metadata(root.join("bin/fake")).is_err());
        let m = Mizuya::open(paths).unwrap();
        assert!(m.receipts.apps.is_empty());
        assert_eq!(m.state("fake", app).status, Status::NotInstalled);
    }
}

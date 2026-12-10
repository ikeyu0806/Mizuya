//! Mizuya（水屋）— 自作の macOS アプリを入れる・新しくする。
//! 手元のリポジトリからビルドするか、GitHub Releases のビルド済みの .app を落とす。

pub mod git;
pub mod macos;
pub mod manifest;
pub mod receipts;
pub mod release;

use anyhow::{bail, Context, Result};
use git::{short, Source};
use manifest::App;
pub use receipts::Channel;
use receipts::{Receipt, Receipts};
use release::Release;
use std::path::{Path, PathBuf};
use std::process::Command;

/// 水屋が使う場所。テストでは一時フォルダに差し替える。
#[derive(Debug, Clone)]
pub struct Paths {
    pub home: PathBuf,
    /// 入れる先（/Applications）。
    pub applications: PathBuf,
    /// 作業場と落としたものの置き場（~/Library/Caches/dev.ikeyu.mizuya）。
    pub cache: PathBuf,
    /// 記録と、リリースから取ったコマンドの置き場（~/Library/Application Support/dev.ikeyu.mizuya）。
    pub support: PathBuf,
    /// コマンドを張る先（/opt/homebrew/bin か /usr/local/bin）。
    pub bin: PathBuf,
    /// GitHub の API（https://api.github.com）。
    pub github_api: String,
    /// リポジトリのファイルをそのまま取る先（https://raw.githubusercontent.com）。
    pub github_raw: String,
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
            cache: home.join("Library/Caches/dev.ikeyu.mizuya"),
            support: home.join("Library/Application Support/dev.ikeyu.mizuya"),
            bin,
            github_api: "https://api.github.com".into(),
            github_raw: "https://raw.githubusercontent.com".into(),
            home,
        })
    }

    pub fn receipts(&self) -> PathBuf {
        self.support.join("installed.toml")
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
    /// リポジトリやリリースが読めず、最新が分からない。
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
            Status::Untracked => "記録なし（Mizuya の外で入れたもの）",
            Status::Missing => "記録はあるが .app がない",
            Status::UpToDate => "最新",
            Status::Outdated => "新しい版あり",
            Status::Unknown => "最新が分からない",
        }
    }
}

/// `installed` は記録にある版（コミットかタグ）。
pub fn classify(app_exists: bool, installed: Option<&str>, latest: Option<&str>) -> Status {
    match (app_exists, installed, latest) {
        (false, None, _) => Status::NotInstalled,
        (false, Some(_), _) => Status::Missing,
        (true, None, _) => Status::Untracked,
        (true, Some(_), None) => Status::Unknown,
        (true, Some(i), Some(l)) if i == l => Status::UpToDate,
        (true, Some(_), Some(_)) => Status::Outdated,
    }
}

/// 入れるものの出どころ。
#[derive(Debug, Clone)]
pub enum Origin {
    Build(Source),
    Release(Release),
}

pub struct AppState {
    pub dest: PathBuf,
    pub channel: Channel,
    pub origin: Result<Origin, String>,
    /// 最新の版：ビルドならコミット、リリースならタグ。
    pub latest: Result<String, String>,
    pub receipt: Option<Receipt>,
    pub status: Status,
}

/// 版を短く見せる（コミットは 7 桁、タグはそのまま）。
pub fn show_revision(channel: Channel, revision: &str) -> String {
    match channel {
        Channel::Source => short(revision).to_string(),
        Channel::Release => revision.to_string(),
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct InstallOptions {
    pub force: bool,
    pub restart: bool,
    /// 出どころを決める（省くと、記録と同じ。記録がなければ手元のリポジトリの有無で決める）。
    pub channel: Option<Channel>,
}

pub struct Mizuya {
    pub paths: Paths,
    pub receipts: Receipts,
}

impl Mizuya {
    pub fn open(paths: Paths) -> Result<Self> {
        let receipts = Receipts::load(&paths.receipts())?;
        Ok(Self { paths, receipts })
    }

    pub fn dest(&self, app: &App) -> PathBuf {
        self.paths.applications.join(app.app_file_name())
    }

    fn has_local_repo(&self, app: &App) -> bool {
        app.repo_path(&self.paths.home).join(".git").exists()
    }

    /// 出どころ：指定があればそれ、なければ前に入れたときと同じ。
    /// はじめてなら、手元にリポジトリがあればビルド、なければリリース。
    pub fn channel(&self, key: &str, app: &App, requested: Option<Channel>) -> Channel {
        if let Some(c) = requested {
            return c;
        }
        if let Some(r) = self.receipts.apps.get(key) {
            return r.from;
        }
        if self.has_local_repo(app) || app.github.is_none() {
            Channel::Source
        } else {
            Channel::Release
        }
    }

    pub fn state(&self, key: &str, app: &App, requested: Option<Channel>) -> AppState {
        let dest = self.dest(app);
        let channel = self.channel(key, app, requested);
        let origin = match channel {
            Channel::Source => {
                Source::resolve(&app.repo_path(&self.paths.home), app.clone_url().as_deref()).map(Origin::Build)
            }
            Channel::Release => match &app.github {
                Some(repo) => release::latest(&self.paths.github_api, repo, &app.asset_name()).map(Origin::Release),
                None => Err(anyhow::anyhow!("apps.toml の {key} に github がないので、リリースから入れられません")),
            },
        }
        .map_err(|e| format!("{e:#}"));
        let latest = match &origin {
            Ok(Origin::Build(s)) => s.latest_commit(&app.branch).map_err(|e| format!("{e:#}")),
            Ok(Origin::Release(r)) => Ok(r.tag.clone()),
            Err(e) => Err(e.clone()),
        };
        let receipt = self.receipts.apps.get(key).cloned();
        // 出どころを変えるときは、版が同じでも入れ直す。
        let installed = receipt.as_ref().map(|r| if r.from == channel { r.revision() } else { "" });
        let status = classify(dest.exists(), installed, latest.as_deref().ok());
        AppState { dest, channel, origin, latest, receipt, status }
    }

    /// 入れる（入れ直す）。何もしなかったら false。
    pub fn install(&mut self, key: &str, app: &App, opts: InstallOptions) -> Result<bool> {
        let state = self.state(key, app, opts.channel);
        let origin = state.origin.map_err(anyhow::Error::msg)?;
        let latest = state.latest.map_err(anyhow::Error::msg)?;
        if state.status == Status::UpToDate && !opts.force {
            println!("{}: 最新です（{}）", app.name, show_revision(state.channel, &latest));
            return Ok(false);
        }

        let (product, commit, tag) = match &origin {
            Origin::Build(source) => {
                let workspace = self.paths.cache.join("src").join(key);
                println!("==> {}: {} の {} を作業フォルダに取得します", app.name, source.describe(), app.branch);
                let commit = git::prepare_workspace(source, &app.branch, &workspace)?;
                println!("==> {}: {} をビルドします（{}）", app.name, short(&commit), app.build);
                build(&workspace, &app.build)?;
                let product = workspace.join(&app.product);
                if !product.is_dir() {
                    bail!("ビルドは終わりましたが {} がありません", product.display());
                }
                (product, commit, String::new())
            }
            Origin::Release(rel) => {
                let repo = app.github.as_deref().unwrap_or_default();
                println!("==> {}: {repo} のリリース {} を落とします", app.name, rel.tag);
                let dir = self.paths.cache.join("downloads").join(key);
                let product = release::download(rel, &dir, &app.app_file_name())?;
                (product, String::new(), rel.tag.clone())
            }
        };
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
        let links = self.link(key, app, &origin, &tag)?;
        let version = macos::bundle_version(&dest).unwrap_or_else(|| "?".into());
        let receipt = Receipt {
            from: state.channel,
            commit,
            tag,
            version: version.clone(),
            installed_at: chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false),
            path: dest.clone(),
            links,
        };
        let shown = show_revision(receipt.from, receipt.revision());
        self.receipts.apps.insert(key.to_string(), receipt);
        self.receipts.save(&self.paths.receipts())?;
        println!("==> {} {version}（{shown}）を {} に入れました", app.name, dest.display());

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

    /// `links` のコマンドを張る。リンク先は手元のリポジトリ、なければ作業場。
    /// リリースから入れて手元にリポジトリもないときは、そのタグのスクリプトを GitHub から取ってくる。
    fn link(&self, key: &str, app: &App, origin: &Origin, tag: &str) -> Result<Vec<PathBuf>> {
        let local = app.repo_path(&self.paths.home);
        let mut made = Vec::new();
        for (name, rel) in &app.links {
            let target = match origin {
                _ if self.has_local_repo(app) => local.join(rel),
                Origin::Build(_) => self.paths.cache.join("src").join(key).join(rel),
                Origin::Release(_) => {
                    let repo = app.github.as_deref().unwrap_or_default();
                    let to = self.paths.support.join("bin").join(key).join(rel);
                    let url = format!("{}/{repo}/{tag}/{rel}", self.paths.github_raw);
                    if let Err(e) = release::download_file(&url, &to).and_then(|_| {
                        std::fs::set_permissions(&to, std::os::unix::fs::PermissionsExt::from_mode(0o755))
                            .map_err(Into::into)
                    }) {
                        eprintln!("注意: コマンド {name} を取ってこられませんでした: {e:#}");
                        continue;
                    }
                    to
                }
            };
            let link = self.paths.bin.join(name);
            match std::fs::symlink_metadata(&link) {
                Ok(meta) if meta.file_type().is_symlink() => std::fs::remove_file(&link)?,
                Ok(_) => {
                    eprintln!("注意: {} はリンクではないファイルなので、そのままにします", link.display());
                    continue;
                }
                Err(_) => {}
            }
            // コマンドは添え物なので、張れなくても .app を入れたことは取り消さない。
            if let Err(e) = std::os::unix::fs::symlink(&target, &link) {
                eprintln!("注意: {} を張れませんでした: {e}", link.display());
                continue;
            }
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
        remove_if_exists(&self.paths.support.join("bin").join(key))?;
        if self.receipts.apps.shift_remove(key).is_some() {
            self.receipts.save(&self.paths.receipts())?;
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

    #[test]
    fn classify_compares_revisions() {
        assert_eq!(classify(false, None, Some("abc")), Status::NotInstalled);
        assert_eq!(classify(false, Some("abc"), Some("abc")), Status::Missing);
        assert_eq!(classify(true, None, Some("abc")), Status::Untracked);
        assert_eq!(classify(true, Some("abc"), None), Status::Unknown);
        assert_eq!(classify(true, Some("abc"), Some("abc")), Status::UpToDate);
        assert_eq!(classify(true, Some("abc"), Some("def")), Status::Outdated);
        assert_eq!(classify(true, Some(""), Some("v1.0.0")), Status::Outdated);
        assert!(Status::Untracked.needs_install());
        assert!(!Status::UpToDate.needs_install());
        assert!(!Status::NotInstalled.is_installed());
    }

    const FAKE_BUILD: &str = r#"#!/bin/zsh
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

    const FAKE_MANIFEST: &str = r#"
        [apps.fake]
        name = "Fake"
        repo = "~/workspace/fake"
        github = "o/fake"
        bundle_id = "dev.ikeyu.mizuya-test"
        build = "./build.sh"
        product = "build/Fake.app"
        links = { fake = "bin/fake" }
    "#;

    /// 一時フォルダに home・/Applications・bin を作り、偽の道具のリポジトリを置く。
    fn sandbox(root: &Path) -> (Paths, PathBuf) {
        let home = root.join("home");
        let repo = root.join("repo");
        for dir in [&repo, &home.join(".Trash"), &root.join("Applications"), &root.join("bin")] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(repo.join("build.sh"), FAKE_BUILD).unwrap();
        sh(&repo, "chmod +x build.sh && mkdir bin && printf '#!/bin/sh\\necho fake\\n' > bin/fake && echo 0.1.0 > version \
            && printf 'build/\\n' > .gitignore && git init -q -b main && git add -A && git commit -qm one");
        let paths = Paths {
            home,
            applications: root.join("Applications"),
            cache: root.join("cache"),
            support: root.join("support"),
            bin: root.join("bin"),
            github_api: format!("file://{}", root.join("api").display()),
            github_raw: format!("file://{}", root.join("raw").display()),
        };
        (paths, repo)
    }

    /// 手元にリポジトリがあるとき：ビルドして入れ、新しくし、外す。
    #[test]
    fn build_install_update_uninstall() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let (paths, repo) = sandbox(root);
        // 手元のリポジトリを ~/workspace/fake に置く。
        std::fs::create_dir_all(paths.home.join("workspace")).unwrap();
        std::fs::rename(&repo, paths.home.join("workspace/fake")).unwrap();
        let repo = paths.home.join("workspace/fake");

        let manifest = Manifest::parse(FAKE_MANIFEST).unwrap();
        let app = manifest.get("fake").unwrap();
        let dest = paths.applications.join("Fake.app");

        let mut m = Mizuya::open(paths.clone()).unwrap();
        let s = m.state("fake", app, None);
        assert_eq!((s.channel, s.status), (Channel::Source, Status::NotInstalled));
        assert!(m.install("fake", app, InstallOptions::default()).unwrap());
        assert_eq!(macos::bundle_version(&dest).as_deref(), Some("0.1.0"));
        assert_eq!(std::fs::read_link(root.join("bin/fake")).unwrap(), repo.join("bin/fake"));

        // 記録は読み直しても残っていて、もう一度 install しても何もしない。
        let mut m = Mizuya::open(paths.clone()).unwrap();
        assert_eq!(m.state("fake", app, None).status, Status::UpToDate);
        assert!(!m.install("fake", app, InstallOptions::default()).unwrap());

        // main が進むと新しい版ありになり、update で入れ替わる。古いほうはゴミ箱へ。
        sh(&repo, "echo 0.2.0 > version && git commit -qam two");
        assert_eq!(m.state("fake", app, None).status, Status::Outdated);
        assert!(m.install("fake", app, InstallOptions::default()).unwrap());
        assert_eq!(macos::bundle_version(&dest).as_deref(), Some("0.2.0"));
        assert_eq!(m.state("fake", app, None).status, Status::UpToDate);
        let trashed = paths.home.join(".Trash/Fake.app");
        assert_eq!(macos::bundle_version(&trashed).as_deref(), Some("0.1.0"));
        assert!(!paths.applications.join(".Fake.app.mizuya-new").exists());
        assert!(!paths.applications.join(".Fake.app.mizuya-old").exists());

        m.uninstall("fake", app).unwrap();
        assert!(!dest.exists());
        assert!(std::fs::symlink_metadata(root.join("bin/fake")).is_err());
        let m = Mizuya::open(paths).unwrap();
        assert!(m.receipts.apps.is_empty());
        assert_eq!(m.state("fake", app, None).status, Status::NotInstalled);
    }

    /// 手元にリポジトリがないとき：リリースから入れ、新しいタグで入れ替える。
    #[test]
    fn release_install_and_update() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let (paths, repo) = sandbox(root);
        let manifest = Manifest::parse(FAKE_MANIFEST).unwrap();
        let app = manifest.get("fake").unwrap();
        let dest = paths.applications.join("Fake.app");

        // CI の代わりに、ここでビルドしてリリースに置く。コマンドのスクリプトも raw に置く。
        let publish = |tag: &str| {
            sh(&repo, "./build.sh");
            release::tests::publish(root, "o/fake", tag, &repo.join("build/Fake.app"), true);
            let raw = root.join("raw/o/fake").join(tag).join("bin");
            std::fs::create_dir_all(&raw).unwrap();
            std::fs::copy(repo.join("bin/fake"), raw.join("fake")).unwrap();
        };

        let mut m = Mizuya::open(paths.clone()).unwrap();
        let s = m.state("fake", app, None);
        assert_eq!(s.channel, Channel::Release);
        assert!(s.latest.is_err(), "まだリリースがない");
        assert!(m.install("fake", app, InstallOptions::default()).is_err());

        publish("v0.1.0");
        assert!(m.install("fake", app, InstallOptions::default()).unwrap());
        assert_eq!(macos::bundle_version(&dest).as_deref(), Some("0.1.0"));
        let r = &m.receipts.apps["fake"];
        assert_eq!((r.from, r.tag.as_str(), r.commit.as_str()), (Channel::Release, "v0.1.0", ""));
        let script = paths.support.join("bin/fake/bin/fake");
        assert_eq!(std::fs::read_link(root.join("bin/fake")).unwrap(), script);
        assert!(std::fs::read_to_string(&script).unwrap().contains("echo fake"));

        let m2 = Mizuya::open(paths.clone()).unwrap();
        assert_eq!(m2.state("fake", app, None).status, Status::UpToDate);

        sh(&repo, "echo 0.2.0 > version && git commit -qam two");
        publish("v0.2.0");
        assert_eq!(m.state("fake", app, None).status, Status::Outdated);
        assert!(m.install("fake", app, InstallOptions::default()).unwrap());
        assert_eq!(macos::bundle_version(&dest).as_deref(), Some("0.2.0"));
        assert_eq!(m.state("fake", app, None).status, Status::UpToDate);

        m.uninstall("fake", app).unwrap();
        assert!(!paths.support.join("bin/fake").exists());
        assert!(!dest.exists());
    }
}

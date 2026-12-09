//! macOS まわり：起動中かどうか、終了と起動、Info.plist、署名、ゴミ箱。

use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn osascript(script: &str) -> Option<String> {
    let out = Command::new("osascript").arg("-e").arg(script).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub fn is_running(bundle_id: &str) -> bool {
    // `is running` はアプリを起動しない。入っていないアプリならエラーになり false。
    osascript(&format!("application id \"{bundle_id}\" is running")).as_deref() == Some("true")
}

/// 終了させ、止まるまで待つ。
pub fn quit(bundle_id: &str) -> Result<()> {
    osascript(&format!("quit app id \"{bundle_id}\""));
    let start = Instant::now();
    while is_running(bundle_id) {
        if start.elapsed() > Duration::from_secs(20) {
            bail!("{bundle_id} が終了しません。手で終了してからもう一度実行してください");
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    Ok(())
}

pub fn open(app: &Path) -> Result<()> {
    let status = Command::new("open").arg(app).status()?;
    if !status.success() {
        bail!("{} を開けませんでした", app.display());
    }
    Ok(())
}

pub fn plist_value(app: &Path, key: &str) -> Option<String> {
    let out = Command::new("plutil")
        .args(["-extract", key, "raw", "-o", "-"])
        .arg(app.join("Contents/Info.plist"))
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub fn bundle_version(app: &Path) -> Option<String> {
    plist_value(app, "CFBundleShortVersionString")
}

/// 署名が通らなければアドホック署名をし直す。直したら true。
pub fn ensure_signed(app: &Path) -> Result<bool> {
    let ok = Command::new("codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(app)
        .stderr(Stdio::null())
        .status()?
        .success();
    if ok {
        return Ok(false);
    }
    let status = Command::new("codesign")
        .args(["--force", "--deep", "--sign", "-"])
        .arg(app)
        .stderr(Stdio::null())
        .status()?;
    if !status.success() {
        bail!("{} にアドホック署名ができませんでした", app.display());
    }
    Ok(true)
}

pub fn remove_quarantine(app: &Path) {
    let _ = Command::new("xattr")
        .args(["-dr", "com.apple.quarantine"])
        .arg(app)
        .stderr(Stdio::null())
        .status();
}

/// ditto で写す（リソースフォークや拡張属性、シンボリックリンクをそのまま保つ）。
pub fn copy_bundle(from: &Path, to: &Path) -> Result<()> {
    let status = Command::new("ditto").arg(from).arg(to).status().context("ditto が実行できません")?;
    if !status.success() {
        bail!("{} を {} に写せませんでした", from.display(), to.display());
    }
    Ok(())
}

/// ゴミ箱に移す。ゴミ箱に同じ名前があれば日時を付ける。移せなければ消す。
pub fn trash(path: &Path, home: &Path, display_name: &str) -> Result<()> {
    let trash = home.join(".Trash");
    if trash.is_dir() {
        let target = trash_target(&trash, display_name, |p| p.exists());
        if std::fs::rename(path, &target).is_ok() {
            return Ok(());
        }
    }
    std::fs::remove_dir_all(path).with_context(|| format!("{} を消せませんでした", path.display()))
}

pub(crate) fn trash_target(trash: &Path, name: &str, exists: impl Fn(&Path) -> bool) -> PathBuf {
    let plain = trash.join(name);
    if !exists(&plain) {
        return plain;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) => (s, format!(".{e}")),
        None => (name, String::new()),
    };
    let stamp = chrono::Local::now().format("%Y-%m-%d %H.%M.%S");
    trash.join(format!("{stem} {stamp}{ext}"))
}

/// 自分（mizuya）の親をたどり、`app` の中の実行ファイルから起動されていれば true。
/// Temae の中で `mizuya update temae --restart` を打ったとき、自分ごと終了しないために使う。
pub fn running_inside(app: &Path) -> bool {
    let mut pid = std::process::id();
    for _ in 0..64 {
        let Some(ppid) = ps(pid, "ppid=").and_then(|s| s.parse::<u32>().ok()) else { return false };
        if ppid <= 1 {
            return false;
        }
        if let Some(comm) = ps(ppid, "comm=") {
            if Path::new(&comm).starts_with(app) {
                return true;
            }
        }
        pid = ppid;
    }
    false
}

fn ps(pid: u32, field: &str) -> Option<String> {
    let out = Command::new("ps").args(["-o", field, "-p", &pid.to_string()]).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trash_names_do_not_collide() {
        let trash = Path::new("/t");
        assert_eq!(trash_target(trash, "Temae.app", |_| false), trash.join("Temae.app"));
        let other = trash_target(trash, "Temae.app", |_| true);
        let name = other.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with("Temae ") && name.ends_with(".app"), "{name}");
    }

    #[test]
    fn not_inside_an_app_that_is_not_our_parent() {
        assert!(!running_inside(Path::new("/Applications/NoSuchTool.app")));
    }

    #[test]
    fn unknown_apps_are_not_running() {
        assert!(!is_running("dev.ikeyu.mizuya-no-such-app"));
    }
}

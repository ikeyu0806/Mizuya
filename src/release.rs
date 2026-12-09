//! GitHub Releases から、ビルド済みの .app を取ってくる。

use anyhow::{bail, Context, Result};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Command;

/// 最新のリリース。
#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub tag: String,
    /// 添付の `<Name>.zip` の URL。
    pub url: String,
    /// GitHub が付ける `sha256:...`。あれば照らし合わせる。
    pub digest: Option<String>,
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    browser_download_url: String,
    digest: Option<String>,
}

/// `repo`（owner/name）の最新のリリースと、その `asset` を探す。
pub fn latest(api: &str, repo: &str, asset: &str) -> Result<Release> {
    let url = format!("{api}/repos/{repo}/releases/latest");
    let body = fetch(&url).map_err(|e| {
        anyhow::anyhow!("{repo} のリリースが見つかりません（まだタグを打っていないかもしれません）: {e}")
    })?;
    parse_latest(&body, repo, asset)
}

fn parse_latest(body: &str, repo: &str, asset: &str) -> Result<Release> {
    let rel: ApiRelease = serde_json::from_str(body).with_context(|| format!("{repo} のリリースの情報が読めません"))?;
    let Some(a) = rel.assets.into_iter().find(|a| a.name == asset) else {
        bail!("{repo} の {} に {asset} が添付されていません", rel.tag_name);
    };
    Ok(Release { tag: rel.tag_name, url: a.browser_download_url, digest: a.digest })
}

/// zip を落として `dir` に展開し、中の `<app_file_name>` を返す。
pub fn download(release: &Release, dir: &Path, app_file_name: &str) -> Result<PathBuf> {
    if dir.exists() {
        std::fs::remove_dir_all(dir)?;
    }
    std::fs::create_dir_all(dir)?;
    let zip = dir.join("download.zip");
    curl(&release.url, &["-o", &zip.display().to_string()])?;
    if let Some(digest) = &release.digest {
        if let Some(expected) = digest.strip_prefix("sha256:") {
            let actual = sha256(&zip)?;
            if actual != expected {
                bail!("{} の sha256 が合いません（{actual}、期待は {expected}）", release.url);
            }
        }
    }
    let status = Command::new("ditto").args(["-x", "-k"]).arg(&zip).arg(dir).status()?;
    if !status.success() {
        bail!("{} を展開できませんでした", release.url);
    }
    std::fs::remove_file(&zip)?;
    let app = dir.join(app_file_name);
    if !app.is_dir() {
        bail!("{} の中に {app_file_name} がありません", release.url);
    }
    Ok(app)
}

/// 一つのファイルを落とす（コマンドのスクリプトなど）。
pub fn download_file(url: &str, to: &Path) -> Result<()> {
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir)?;
    }
    curl(url, &["-o", &to.display().to_string()]).map(|_| ())
}

fn fetch(url: &str) -> Result<String> {
    curl(url, &[])
}

fn curl(url: &str, extra: &[&str]) -> Result<String> {
    let mut cmd = Command::new("curl");
    cmd.args(["-fsSL", "--retry", "2"]);
    // 認証は API にだけ付ける（ダウンロードの先は別のホストへ転送される）。
    if url.starts_with("https://api.github.com/") {
        cmd.args(["-H", "Accept: application/vnd.github+json"]);
        if let Some(token) = std::env::var_os("GITHUB_TOKEN") {
            cmd.arg("-H").arg(format!("Authorization: Bearer {}", token.to_string_lossy()));
        }
    }
    let out = cmd.args(extra).arg(url).output().context("curl が実行できません")?;
    if !out.status.success() {
        bail!("{url} を取れませんでした: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn sha256(path: &Path) -> Result<String> {
    let out = Command::new("shasum").args(["-a", "256"]).arg(path).output()?;
    if !out.status.success() {
        bail!("{} の sha256 を計算できません", path.display());
    }
    Ok(String::from_utf8_lossy(&out.stdout).split_whitespace().next().unwrap_or("").to_string())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// `api` の下に、GitHub の API と同じ形でリリースを置く（file:// で読む）。
    pub fn publish(root: &Path, repo: &str, tag: &str, app_dir: &Path, digest: bool) -> String {
        let assets = root.join("assets").join(repo).join(tag);
        std::fs::create_dir_all(&assets).unwrap();
        let name = format!("{}.zip", app_dir.file_stem().unwrap().to_str().unwrap());
        let zip = assets.join(&name);
        let _ = std::fs::remove_file(&zip);
        let ok = Command::new("ditto")
            .args(["-c", "-k", "--sequesterRsrc", "--keepParent"])
            .arg(app_dir)
            .arg(&zip)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        let digest = if digest { format!("\"sha256:{}\"", sha256(&zip).unwrap()) } else { "null".into() };
        let api = root.join("api");
        let latest = api.join("repos").join(repo).join("releases");
        std::fs::create_dir_all(&latest).unwrap();
        std::fs::write(
            latest.join("latest"),
            format!(
                r#"{{"tag_name":"{tag}","assets":[{{"name":"{name}","browser_download_url":"file://{}","digest":{digest}}}]}}"#,
                zip.display()
            ),
        )
        .unwrap();
        format!("file://{}", api.display())
    }

    #[test]
    fn finds_the_named_asset() {
        let body = r#"{"tag_name":"v1.2.0","assets":[
            {"name":"other.zip","browser_download_url":"https://x/other.zip","digest":null},
            {"name":"Temae.zip","browser_download_url":"https://x/Temae.zip","digest":"sha256:ab"}]}"#;
        let rel = parse_latest(body, "ikeyu0806/Temae", "Temae.zip").unwrap();
        assert_eq!(rel.tag, "v1.2.0");
        assert_eq!(rel.url, "https://x/Temae.zip");
        assert_eq!(rel.digest.as_deref(), Some("sha256:ab"));
        assert!(parse_latest(body, "ikeyu0806/Temae", "Kaiki.zip").is_err());
    }

    #[test]
    fn downloads_and_checks_the_digest() {
        let tmp = tempfile::tempdir().unwrap();
        let app = tmp.path().join("src/Fake.app");
        std::fs::create_dir_all(app.join("Contents")).unwrap();
        std::fs::write(app.join("Contents/marker"), "hi").unwrap();
        let api = publish(tmp.path(), "o/fake", "v1", &app, true);

        let rel = latest(&api, "o/fake", "Fake.zip").unwrap();
        assert_eq!(rel.tag, "v1");
        let got = download(&rel, &tmp.path().join("dl"), "Fake.app").unwrap();
        assert_eq!(std::fs::read_to_string(got.join("Contents/marker")).unwrap(), "hi");

        let bad = Release { digest: Some("sha256:00".into()), ..rel };
        assert!(download(&bad, &tmp.path().join("dl2"), "Fake.app").is_err());
        assert!(latest(&api, "o/none", "Fake.zip").is_err());
    }
}

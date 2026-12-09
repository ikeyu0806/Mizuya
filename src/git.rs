//! 道具のリポジトリと、水屋の作業場。

use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

/// どこから取ってくるか。
#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    /// 手元のリポジトリ。
    Local(PathBuf),
    /// 手元にないので remote から。
    Remote(String),
}

impl Source {
    pub fn resolve(repo: &Path, remote: Option<&str>) -> Result<Self> {
        if repo.join(".git").exists() {
            Ok(Source::Local(repo.to_path_buf()))
        } else if let Some(url) = remote {
            Ok(Source::Remote(url.to_string()))
        } else {
            bail!("{} にリポジトリがなく、github も書かれていません", repo.display())
        }
    }

    fn url(&self) -> String {
        match self {
            Source::Local(path) => path.display().to_string(),
            Source::Remote(url) => url.clone(),
        }
    }

    pub fn describe(&self) -> String {
        match self {
            Source::Local(path) => path.display().to_string(),
            Source::Remote(url) => format!("{url}（手元になし）"),
        }
    }

    /// `branch` の先頭のコミット。
    pub fn latest_commit(&self, branch: &str) -> Result<String> {
        match self {
            Source::Local(path) => git(
                Some(path),
                &["rev-parse", "--verify", &format!("refs/heads/{branch}^{{commit}}")],
            )
            .with_context(|| format!("{} に {branch} ブランチがありません", path.display())),
            Source::Remote(url) => {
                let out = git(None, &["ls-remote", url, &format!("refs/heads/{branch}")])?;
                match out.split_whitespace().next() {
                    Some(hash) => Ok(hash.to_string()),
                    None => bail!("{url} に {branch} ブランチがありません"),
                }
            }
        }
    }
}

/// 作業場 `dir` を `branch` の先頭のコミットにそろえ、そのコミットを返す。
/// 作業場の ignore されたファイル（ビルドの結果）は残すので、二回目からのビルドは速い。
pub fn prepare_workspace(source: &Source, branch: &str, dir: &Path) -> Result<String> {
    if !dir.join(".git").exists() {
        if let Some(parent) = dir.parent() {
            std::fs::create_dir_all(parent)?;
        }
        git(None, &["clone", "--quiet", "--no-checkout", &source.url(), &dir.display().to_string()])?;
    }
    git(Some(dir), &["fetch", "--quiet", "--force", &source.url(), &format!("refs/heads/{branch}")])?;
    let commit = git(Some(dir), &["rev-parse", "FETCH_HEAD^{commit}"])?;
    git(Some(dir), &["checkout", "--quiet", "--force", "--detach", &commit])?;
    git(Some(dir), &["clean", "--quiet", "-fd"])?;
    Ok(commit)
}

pub fn short(commit: &str) -> &str {
    &commit[..commit.len().min(7)]
}

fn git(dir: Option<&Path>, args: &[&str]) -> Result<String> {
    let mut cmd = Command::new("git");
    if let Some(dir) = dir {
        cmd.arg("-C").arg(dir);
    }
    // 認証が要るときに、端末で尋ねて止まらないようにする。
    cmd.env("GIT_TERMINAL_PROMPT", "0");
    let out = cmd.args(args).output().context("git が実行できません")?;
    if !out.status.success() {
        bail!(
            "git {} に失敗しました: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn sh(dir: &Path, script: &str) {
        let status = Command::new("/bin/zsh")
            .arg("-c")
            .arg(script)
            .current_dir(dir)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@example.com")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@example.com")
            .status()
            .unwrap();
        assert!(status.success(), "{script}");
    }

    #[test]
    fn workspace_follows_main_not_the_working_tree() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        sh(&repo, "git init -q -b main && echo one > a && git add a && git commit -qm one");

        let source = Source::resolve(&repo, None).unwrap();
        assert_eq!(source, Source::Local(repo.clone()));
        let first = source.latest_commit("main").unwrap();

        // 作業中の変更や、ほかのブランチのチェックアウトは入らない。
        sh(&repo, "git switch -qc feature && echo two > a && git commit -qam two && echo dirty > a");
        assert_eq!(source.latest_commit("main").unwrap(), first);

        let ws = tmp.path().join("cache/src/x");
        assert_eq!(prepare_workspace(&source, "main", &ws).unwrap(), first);
        assert_eq!(std::fs::read_to_string(ws.join("a")).unwrap(), "one\n");

        // main が進めば、作業場もそれに付いていく。ビルドの結果（ignore）は残る。
        sh(&repo, "git checkout -q -- a && git switch -q main && echo three > a && git commit -qam three");
        sh(&ws, "echo build > out && echo stray > stray");
        std::fs::write(ws.join(".git/info/exclude"), "out\n").unwrap();
        let third = prepare_workspace(&source, "main", &ws).unwrap();
        assert_ne!(third, first);
        assert_eq!(third, source.latest_commit("main").unwrap());
        assert_eq!(std::fs::read_to_string(ws.join("a")).unwrap(), "three\n");
        assert!(ws.join("out").exists());
        assert!(!ws.join("stray").exists());
    }

    #[test]
    fn missing_repo_falls_back_to_remote() {
        let tmp = tempfile::tempdir().unwrap();
        let none = tmp.path().join("none");
        assert!(Source::resolve(&none, None).is_err());
        assert_eq!(
            Source::resolve(&none, Some("https://example.com/x.git")).unwrap(),
            Source::Remote("https://example.com/x.git".into())
        );
    }
}

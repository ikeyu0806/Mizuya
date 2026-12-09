use anyhow::{bail, Result};
use clap::{Parser, Subcommand};
use mizuya::git::short;
use mizuya::manifest::Manifest;
use mizuya::{InstallOptions, Mizuya, Paths, Status};

/// 水屋 — 自作の macOS アプリを手元のリポジトリからビルドして入れる・新しくする
#[derive(Parser)]
#[command(name = "mizuya", version)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// 一覧のすべての道具と、入っている版
    #[command(alias = "ls")]
    List,
    /// 一つの道具の詳しいこと
    Info { app: String },
    /// 入れる
    Install {
        apps: Vec<String>,
        /// 一覧のすべてを入れる
        #[arg(long)]
        all: bool,
        /// 最新でも入れ直す
        #[arg(long)]
        force: bool,
        /// 起動中なら終了させて、入れ替えたあと開き直す
        #[arg(long)]
        restart: bool,
    },
    /// 新しいコミットがある道具だけを並べる
    Outdated,
    /// 新しいコミットがあれば入れ直す。名前を省くと入っている道具すべて
    #[command(alias = "upgrade")]
    Update {
        apps: Vec<String>,
        /// 起動中なら終了させて、入れ替えたあと開き直す
        #[arg(long)]
        restart: bool,
    },
    /// .app をゴミ箱に移し、張ったコマンドと記録を消す
    #[command(alias = "remove")]
    Uninstall { apps: Vec<String> },
}

fn main() {
    if let Err(e) = run(Cli::parse()) {
        eprintln!("mizuya: {e:#}");
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> Result<()> {
    let manifest = Manifest::load()?;
    let mut m = Mizuya::open(Paths::system()?)?;
    match cli.command {
        Cmd::List => {
            let width = manifest.apps.keys().map(|k| k.len()).max().unwrap_or(0);
            for (key, app) in &manifest.apps {
                let s = m.state(key, app);
                let (commit, version) = match &s.receipt {
                    Some(r) if s.status != Status::Missing => (short(&r.commit).to_string(), r.version.clone()),
                    _ => ("-".into(), "-".into()),
                };
                let mut label = s.status.label().to_string();
                if s.status == Status::Outdated {
                    if let Ok(latest) = &s.latest {
                        label = format!("{label} → {}", short(latest));
                    }
                }
                println!("{key:width$}  {version:8} {commit:7}  {label}");
            }
        }
        Cmd::Info { app: key } => {
            let app = manifest.get(&key)?;
            let s = m.state(&key, app);
            println!("{}（{key}）  {}", app.name, app.description);
            match &s.source {
                Ok(source) => println!("  リポジトリ  {}", source.describe()),
                Err(e) => println!("  リポジトリ  {e}"),
            }
            match &s.latest {
                Ok(c) => println!("  {:10}  {}", app.branch, short(c)),
                Err(e) => println!("  {:10}  {e}", app.branch),
            }
            println!("  ビルド      {}", app.build);
            println!("  できるもの  {}", app.product);
            println!("  入れる先    {}", s.dest.display());
            println!("  bundle id   {}", app.bundle_id);
            if !app.links.is_empty() {
                let names: Vec<_> = app.links.keys().map(String::as_str).collect();
                println!("  コマンド    {}", names.join(", "));
            }
            println!("  状態        {}", s.status.label());
            if let Some(r) = &s.receipt {
                println!("  入れた版    {} （{}、{}）", r.version, short(&r.commit), r.installed_at);
            }
        }
        Cmd::Install { apps, all, force, restart } => {
            let keys: Vec<String> = if all { manifest.apps.keys().cloned().collect() } else { apps };
            if keys.is_empty() {
                bail!("入れる道具の名前を書いてください（一覧は mizuya list、すべてなら --all）");
            }
            for key in &keys {
                manifest.get(key)?;
            }
            for key in &keys {
                m.install(key, manifest.get(key)?, InstallOptions { force, restart })?;
            }
        }
        Cmd::Outdated => {
            let mut any = false;
            for (key, app) in &manifest.apps {
                let s = m.state(key, app);
                if s.status.needs_install() {
                    any = true;
                    let from = s.receipt.as_ref().map(|r| short(&r.commit).to_string());
                    let to = s.latest.as_deref().map(short).unwrap_or("?");
                    println!("{key}  {} → {to}  （{}）", from.as_deref().unwrap_or("-"), s.status.label());
                } else if s.status == Status::Unknown {
                    eprintln!("{key}: {}", s.latest.as_ref().err().map(String::as_str).unwrap_or(""));
                }
            }
            if !any {
                println!("入っている道具はどれも最新です");
            }
        }
        Cmd::Update { apps, restart } => {
            let explicit = !apps.is_empty();
            let keys: Vec<String> = if explicit {
                for key in &apps {
                    manifest.get(key)?;
                }
                apps
            } else {
                manifest.apps.keys().filter(|k| m.state(k, &manifest.apps[*k]).status.is_installed()).cloned().collect()
            };
            let mut done = 0;
            for key in &keys {
                let app = manifest.get(key)?;
                if explicit && !m.state(key, app).status.is_installed() {
                    println!("{}: 入っていません（mizuya install {key}）", app.name);
                    continue;
                }
                if m.install(key, app, InstallOptions { force: false, restart })? {
                    done += 1;
                }
            }
            if done == 0 && !explicit {
                println!("入っている道具はどれも最新です");
            }
        }
        Cmd::Uninstall { apps } => {
            if apps.is_empty() {
                bail!("外す道具の名前を書いてください");
            }
            for key in &apps {
                m.uninstall(key, manifest.get(key)?)?;
            }
        }
    }
    Ok(())
}

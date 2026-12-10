use anyhow::{bail, Result};
use clap::{Args, Parser, Subcommand};
use mizuya::manifest::Manifest;
use mizuya::{show_revision, Channel, InstallOptions, Mizuya, Paths, Status};

/// 自作の macOS アプリを入れる・新しくする（手元でビルド、または GitHub Releases から）
#[derive(Parser)]
#[command(name = "mizuya", version)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// 一覧のすべてのアプリと、入っている版
    #[command(alias = "ls")]
    List,
    /// 一つのアプリの詳細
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
        #[command(flatten)]
        how: How,
    },
    /// 新しい版があるアプリだけを並べる
    Outdated,
    /// 新しい版があれば入れ直す。名前を省くと入っているアプリすべて
    #[command(alias = "upgrade")]
    Update {
        apps: Vec<String>,
        #[command(flatten)]
        how: How,
    },
    /// .app をゴミ箱に移し、張ったコマンドと記録を消す
    #[command(alias = "remove")]
    Uninstall { apps: Vec<String> },
}

#[derive(Args)]
struct How {
    /// 起動中なら終了させて、入れ替えたあと開き直す
    #[arg(long)]
    restart: bool,
    /// 手元のリポジトリ（なければ GitHub から clone）でビルドする
    #[arg(long, conflicts_with = "release")]
    source: bool,
    /// GitHub Releases のビルド済みの .app を落とす
    #[arg(long)]
    release: bool,
}

impl How {
    fn channel(&self) -> Option<Channel> {
        if self.source {
            Some(Channel::Source)
        } else if self.release {
            Some(Channel::Release)
        } else {
            None
        }
    }

    fn options(&self, force: bool) -> InstallOptions {
        InstallOptions { force, restart: self.restart, channel: self.channel() }
    }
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
                let s = m.state(key, app, None);
                let (rev, version) = match &s.receipt {
                    Some(r) if s.status != Status::Missing => (show_revision(r.from, r.revision()), r.version.clone()),
                    _ => ("-".into(), "-".into()),
                };
                let mut label = s.status.label().to_string();
                if s.status == Status::Outdated {
                    if let Ok(latest) = &s.latest {
                        label = format!("{label} → {}", show_revision(s.channel, latest));
                    }
                }
                println!("{key:width$}  {:4}  {version:8} {rev:8}  {label}", s.channel.label());
            }
        }
        Cmd::Info { app: key } => {
            let app = manifest.get(&key)?;
            let s = m.state(&key, app, None);
            println!("{}（{key}）  {}", app.name, app.description);
            println!("  出どころ    {}", s.channel.label());
            println!("  リポジトリ  {}", app.repo_path(&m.paths.home).display());
            if let Some(g) = &app.github {
                println!("  GitHub      https://github.com/{g}");
            }
            match &s.latest {
                Ok(c) => println!("  最新        {}", show_revision(s.channel, c)),
                Err(e) => println!("  最新        {e}"),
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
                println!(
                    "  入れた版    {}（{}、{}、{}）",
                    r.version,
                    r.from.label(),
                    show_revision(r.from, r.revision()),
                    r.installed_at
                );
            }
        }
        Cmd::Install { apps, all, force, how } => {
            let keys: Vec<String> = if all { manifest.apps.keys().cloned().collect() } else { apps };
            if keys.is_empty() {
                bail!("入れるアプリの名前を書いてください（一覧は mizuya list、すべてなら --all）");
            }
            for key in &keys {
                manifest.get(key)?;
            }
            let mut failed = Vec::new();
            for key in &keys {
                if let Err(e) = m.install(key, manifest.get(key)?, how.options(force)) {
                    eprintln!("mizuya: {key}: {e:#}");
                    failed.push(key.as_str());
                }
            }
            if !failed.is_empty() {
                bail!("入れられなかったアプリがあります: {}", failed.join(", "));
            }
        }
        Cmd::Outdated => {
            let mut any = false;
            for (key, app) in &manifest.apps {
                let s = m.state(key, app, None);
                if s.status.needs_install() {
                    any = true;
                    let from = s.receipt.as_ref().map(|r| show_revision(r.from, r.revision()));
                    let to = s.latest.as_ref().map(|l| show_revision(s.channel, l)).unwrap_or_else(|_| "?".into());
                    println!("{key}  {} → {to}  （{}、{}）", from.as_deref().unwrap_or("-"), s.channel.label(), s.status.label());
                } else if s.status == Status::Unknown {
                    eprintln!("{key}: {}", s.latest.as_ref().err().map(String::as_str).unwrap_or(""));
                }
            }
            if !any {
                println!("入っているアプリはどれも最新です");
            }
        }
        Cmd::Update { apps, how } => {
            let explicit = !apps.is_empty();
            let keys: Vec<String> = if explicit {
                for key in &apps {
                    manifest.get(key)?;
                }
                apps
            } else {
                manifest
                    .apps
                    .iter()
                    .filter(|(k, app)| m.state(k, app, None).status.is_installed())
                    .map(|(k, _)| k.clone())
                    .collect()
            };
            let mut done = 0;
            let mut failed = Vec::new();
            for key in &keys {
                let app = manifest.get(key)?;
                if explicit && !m.state(key, app, None).status.is_installed() {
                    println!("{}: 入っていません（mizuya install {key}）", app.name);
                    continue;
                }
                match m.install(key, app, how.options(false)) {
                    Ok(true) => done += 1,
                    Ok(false) => {}
                    Err(e) => {
                        eprintln!("mizuya: {key}: {e:#}");
                        failed.push(key.as_str());
                    }
                }
            }
            if !failed.is_empty() {
                bail!("更新できなかったアプリがあります: {}", failed.join(", "));
            }
            if done == 0 && !explicit {
                println!("入っているアプリはどれも最新です");
            }
        }
        Cmd::Uninstall { apps } => {
            if apps.is_empty() {
                bail!("削除するアプリの名前を書いてください");
            }
            for key in &apps {
                m.uninstall(key, manifest.get(key)?)?;
            }
        }
    }
    Ok(())
}

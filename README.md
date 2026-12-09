# Mizuya（水屋）— 自作アプリをそろえて入れる・新しくする道具

Temae や Chanoma など、自作の macOS アプリを Homebrew のように一つのコマンドで入れたり新しくしたりするための CLI です。Rust で書いています。

```sh
mizuya list              # 道具の一覧と、入っている版
mizuya install kaiki     # 会記を入れる
mizuya outdated          # 新しいコミットがある道具
mizuya update            # 入っている道具をまとめて新しくする
```

## 名前

水屋は、茶室の裏にある準備の場所です。点前に使う道具をそろえ、洗い、また棚にしまいます。客の目には触れませんが、ここが整っていないと席が始まりません。釜（Temae）や茶碗（Chanoma）、炭（Sumidemae）、会記（Kaiki）、掛物（Kakemono）といった道具を、裏でそろえて席（`/Applications`）に出しておく役目からこの名前にしました。

## 扱う道具

道具の一覧は、このリポジトリの [`apps.toml`](apps.toml) です。一覧も git で管理し、ほかの場所に設定ファイルは置きません。道具を増やすときは `apps.toml` に一節足してコミットします。

| 名前 | アプリ | リポジトリ | 作り方 |
| --- | --- | --- | --- |
| `temae` | Temae（点前、ターミナル） | `~/workspace/self-made-terminal` | Flutter |
| `chanoma` | Chanoma（茶の間、レビュー用エディタ） | `~/workspace/self-made-editor` | Flutter |
| `sumidemae` | Sumidemae（炭手前、アクティビティモニタ） | `~/workspace/self-made-activity-monitor` | Flutter |
| `kaiki` | Kaiki（会記、作業日誌） | `~/workspace/self-made-work-journal` | Flutter |
| `kakemono` | Kakemono（掛物、季節の掛軸） | `~/workspace/self-made-seasonal-widget` | Swift Package（`scripts/bundle.sh`） |

一節はこのような形です。

```toml
[apps.chanoma]
name = "Chanoma"                                  # .app の名前
description = "AI コードレビュー用のエディタ"
repo = "~/workspace/self-made-editor"             # 手元のリポジトリ
remote = "https://github.com/ikeyu0806/Chanoma.git" # 手元になければここから clone（任意）
branch = "main"                                   # 入れるブランチ（省略すると main）
bundle_id = "dev.ikeyu.ma"
build = "flutter build macos --release"           # リポジトリの直下で実行する
product = "build/macos/Build/Products/Release/Chanoma.app"
links = { chanoma = "bin/chanoma", ma = "bin/ma" } # コマンドとして PATH に張るもの（任意）
restart = false                                   # 入れ替えたら開き直すか（任意）
```

`mizuya` は起動のたびに、ビルドしたときのリポジトリにある `apps.toml` を読みます。一覧を直したら、作り直さずにそのまま使えます。リポジトリが見つからないときは、ビルドに埋め込んだ一覧を使います。

## どこから取ってくるか

手元のリポジトリからビルドします。GitHub Releases は使いません。

1. 道具のリポジトリ（`repo`）の `branch` の先頭のコミットを入れる版とします。手元にリポジトリがなければ `remote` を使います。
2. そのコミットを、水屋の作業場 `~/Library/Caches/dev.ikeyu.mizuya/src/<名前>` に取ってきます（初回は clone、二回目からは fetch して切り替えるだけ）。
3. 作業場で `build` を実行し、できた `product` の .app を `/Applications` に入れます。

作業場は手元のリポジトリとは別の場所なので、作業中の変更や、ほかのブランチをチェックアウトしていることには影響されません。入るのは、いつもコミット済みの `main` です。作業場のビルド結果は残しておくので、二回目からのビルドは速くなります。

## 版の見分け方

入れた道具の、コミット・版（Info.plist の `CFBundleShortVersionString`）・入れた日時を `~/Library/Application Support/dev.ikeyu.mizuya/installed.toml` に記録します。

- **新しくする必要があるか**は、記録したコミットと、リポジトリの `branch` の先頭のコミットを比べて決めます。Flutter のアプリは `pubspec.yaml` の版をあまり上げないので、版の番号では比べません。
- 水屋を使わずに入れたもの（各リポジトリの `scripts/install.sh` など）は、「記録なし」として扱い、`update` で入れ直します。

## コマンド

| コマンド | すること |
| --- | --- |
| `mizuya list` | 一覧のすべての道具と、入っているコミット・版、新しいコミットがあるかを並べる |
| `mizuya info <名前>` | 一つの道具の詳しいこと（リポジトリ、作り方、入っている場所、記録） |
| `mizuya install <名前>...` | 入れる。もう入っていて新しいコミットがなければ何もしない（`--force` で入れ直す）。`--all` で一覧のすべて |
| `mizuya outdated` | 入っている道具のうち、新しいコミットがあるものだけを並べる |
| `mizuya update [名前...]` | 新しいコミットがあれば入れ直す。名前を省くと、入っている道具すべて |
| `mizuya uninstall <名前>` | .app をゴミ箱に移し、張ったコマンドと記録を消す。アプリの設定やデータ（`~/Library/Application Support/dev.ikeyu.*`）は残す |

`install` と `update` には `--restart` を付けられます（後述）。

## 入れ方の細かいところ

- **入れる先**は `/Applications/<name>.app` です。
- **入れ替え**は、新しい .app をいったん `/Applications` の隠しフォルダに写してから、名前を付け替えて差し替えます。途中で失敗しても、古い .app は残ります。古いほうはゴミ箱に移します。
- **起動中のとき**は、終了させずに中身だけ入れ替え、「開き直すと新しい版になります」と知らせます。`--restart` を付けたとき、または `apps.toml` で `restart = true` の道具（メニューバーに常駐する Kakemono）は、終了させてから入れ替え、もう一度開きます。ただし `mizuya` 自身がその道具の中で動いているとき（Temae の中で `mizuya update temae --restart` を打ったときなど）は、自分ごと終わってしまうので開き直しません。
- **署名**：Flutter の release ビルドと Kakemono の `bundle.sh` は、どちらもアドホック署名済みです。入れたあとに `codesign --verify` で確かめ、通らなければアドホック署名（`codesign --force --deep --sign -`）をし直します。
- **quarantine 属性**：手元でビルドしたものには付きませんが、念のため `com.apple.quarantine` を外します。
- **コマンド**：`links` に書いたスクリプトは、`/opt/homebrew/bin`（なければ `/usr/local/bin`）にシンボリックリンクを張ります。リンク先は手元のリポジトリ（なければ作業場）です。

## 入れ方（水屋そのもの）

```sh
cargo install --path .
```

`~/.cargo/bin/mizuya` に入ります。Flutter（`flutter`）と Xcode のコマンドラインツールが必要です。

## 開発

```sh
cargo test
cargo run -- list
```

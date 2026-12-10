# Mizuya（水屋）— 自作アプリをそろえて入れる・新しくする道具

Temae や Chanoma など、自作の macOS アプリを Homebrew のように一つのコマンドで入れたり新しくしたりするための CLI です。Rust で書いています。

開発している Mac では手元のリポジトリからビルドし、ほかの Mac では GitHub Releases のビルド済みの .app を落として入れます。ほかの Mac には Xcode も Flutter もいりません。

```sh
mizuya list              # アプリの一覧と、入っている版
mizuya install kaiki     # Kaiki を入れる
mizuya outdated          # 新しい版があるアプリ
mizuya update            # 入っているアプリをまとめて新しくする
```

## 名前

水屋は、茶室の裏にある準備の場所です。点前に使う道具をそろえ、洗い、また棚にしまいます。客の目には触れませんが、ここが整っていないと席が始まりません。釜（Temae）や茶碗（Chanoma）、炭（Sumidemae）、会記（Kaiki）、茶杓（Chashaku）、掛物（Kakemono）といった道具を、裏でそろえて席（`/Applications`）に出しておく役目からこの名前にしました。

## ほかの Mac で使う

ほかの Mac では、次の一行で Mizuya を入れます。Rust も Xcode もいりません。

```sh
curl -fsSL https://raw.githubusercontent.com/ikeyu0806/Mizuya/main/install.sh | sh
```

Mizuya の最新のリリースの `mizuya` が、Homebrew があれば `/opt/homebrew/bin` に、なければ `~/.local/bin` に入ります（PATH に入っていなければ、足し方を表示します）。あとはアプリを入れるだけです。

```sh
mizuya install --all     # リリースのあるアプリをすべて入れる
mizuya update            # 新しいリリースがあれば入れ直す
```

手元にアプリのリポジトリがない Mac では、自動で GitHub Releases から入れます。Mizuya を新しくするときも、同じ一行をもう一度実行します。

## 扱うアプリ

アプリの一覧は、このリポジトリの [`apps.toml`](apps.toml) です。一覧も git で管理し、ほかの場所に設定ファイルは置きません。アプリを増やすときは `apps.toml` に一節足してコミットします。

| 名前 | アプリ | リポジトリ | 作り方 |
| --- | --- | --- | --- |
| `temae` | Temae（点前、ターミナル） | `~/workspace/self-made-terminal` | Flutter |
| `chanoma` | Chanoma（茶の間、レビュー用エディタ） | `~/workspace/self-made-editor` | Flutter |
| `sumidemae` | Sumidemae（炭手前、アクティビティモニタ） | `~/workspace/self-made-activity-monitor` | Flutter |
| `kaiki` | Kaiki（会記、作業日誌） | `~/workspace/self-made-work-journal` | Flutter |
| `chashaku` | Chashaku（茶杓、Claude Code の使用量モニタ） | `~/workspace/self-made-usage-monitor` | Flutter |
| `kakemono` | Kakemono（掛物、季節の掛軸） | `~/workspace/self-made-seasonal-widget` | Swift Package（`scripts/bundle.sh`） |

一節はこのような形です。

```toml
[apps.chanoma]
name = "Chanoma"                                  # .app の名前。リリースの zip は Chanoma.zip
description = "AI コードレビュー用のエディタ"
repo = "~/workspace/self-made-editor"             # 手元のリポジトリ
github = "ikeyu0806/Chanoma"                      # リリースを取る先。手元にないときの clone 元にもなる
branch = "main"                                   # ビルドするブランチ（省略すると main）
bundle_id = "dev.ikeyu.ma"
build = "flutter build macos --release"           # リポジトリの直下で実行する
product = "build/macos/Build/Products/Release/Chanoma.app"
links = { chanoma = "bin/chanoma", ma = "bin/ma" } # コマンドとして PATH に張るもの（任意）
restart = false                                   # 入れ替えたら開き直すか（任意）
```

`cargo install --path .` で入れた `mizuya` は、起動のたびにこのリポジトリの `apps.toml` を読みます。一覧を直したら、作り直さずにそのまま使えます。`install.sh` で入れた `mizuya` は、リリースのときの一覧を中に持っています。

## どこから取ってくるか

出どころは二つあります。

- **ビルド**：手元のリポジトリの `branch` の先頭のコミットを、Mizuya の作業フォルダ `~/Library/Caches/dev.ikeyu.mizuya/src/<名前>` に取ってきてビルドします。作業フォルダは手元のリポジトリとは別の場所なので、作業中の変更や、ほかのブランチをチェックアウトしていることには影響されません。入るのは、いつもコミット済みの `main` です。作業フォルダのビルド結果は残しておくので、二回目からは速くなります。Xcode と Flutter が必要です。
- **リリース**：`github` のリポジトリの最新のリリースから `<name>.zip` を落とし、`~/Library/Caches/dev.ikeyu.mizuya/downloads/<名前>` に展開します。GitHub が付ける sha256 と照らし合わせます。

どちらを使うかは、次の順に決めます。

1. `--source`（ビルド）か `--release`（リリース）を付けたら、それ。
2. 前に入れたことがあれば、そのときと同じ。
3. はじめてなら、手元にリポジトリがあればビルド、なければリリース。

## 版の見分け方

入れたアプリの、出どころ・コミットかタグ・版（Info.plist の `CFBundleShortVersionString`）・入れた日時を `~/Library/Application Support/dev.ikeyu.mizuya/installed.toml` に記録します。

- **ビルド**で入れたものは、記録したコミットと、リポジトリの `branch` の先頭のコミットを比べます。Flutter のアプリは `pubspec.yaml` の版をあまり上げないので、版の番号では比べません。
- **リリース**で入れたものは、記録したタグと、最新のリリースのタグを比べます。`main` に push されるたびに、新しいリリースができます。
- Mizuya を使わずに入れたもの（各リポジトリの `scripts/install.sh` など）は、「記録なし」として扱い、`update` で入れ直します。

## コマンド

| コマンド | すること |
| --- | --- |
| `mizuya list` | 一覧のすべてのアプリと、出どころ・入っている版・新しい版があるかを並べる |
| `mizuya info <名前>` | 一つのアプリの詳しいこと（リポジトリ、GitHub、作り方、入っている場所、記録） |
| `mizuya install <名前>...` | 入れる。もう入っていて新しい版がなければ何もしない（`--force` で入れ直す）。`--all` で一覧のすべて |
| `mizuya outdated` | 入っているアプリのうち、新しい版があるものだけを並べる |
| `mizuya update [名前...]` | 新しい版があれば入れ直す。名前を省くと、入っているアプリすべて |
| `mizuya uninstall <名前>` | .app をゴミ箱に移し、張ったコマンドと記録を消す。アプリの設定やデータ（`~/Library/Application Support/dev.ikeyu.*`）は残す |

`install` と `update` には `--restart`（後述）と、`--source` / `--release`（出どころ）を付けられます。

## 入れ方の細かいところ

- **入れる先**は `/Applications/<name>.app` です。
- **入れ替え**は、新しい .app をいったん `/Applications` の隠しフォルダに写してから、名前を付け替えて差し替えます。途中で失敗しても、古い .app は残ります。古いほうはゴミ箱に移します。
- **起動中のとき**は、終了させずに中身だけ入れ替え、「開き直すと新しい版になります」と知らせます。`--restart` を付けたとき、または `apps.toml` で `restart = true` のアプリ（メニューバーに常駐する Kakemono）は、終了させてから入れ替え、もう一度開きます。ただし `mizuya` 自身がそのアプリの中で動いているとき（Temae の中で `mizuya update temae --restart` を打ったときなど）は、自分ごと終わってしまうので開き直しません。
- **署名**：Flutter の release ビルドと Kakemono の `bundle.sh` は、どちらもアドホック署名です（Apple の証明書は使っていません）。入れたあとに `codesign --verify` で確かめ、通らなければアドホック署名をし直します。
- **quarantine 属性**：ブラウザで落としたアプリには quarantine 属性が付き、アドホック署名のアプリは Gatekeeper に止められます。Mizuya は curl で落とすので付きませんが、念のため `com.apple.quarantine` を外します。そのため、公証（notarization）していないアプリでもそのまま開けます。人に配るときは、Apple Developer Program（年 $99）で Developer ID の署名と公証をする必要があります。
- **コマンド**：`links` に書いたスクリプトは、`/opt/homebrew/bin`（なければ `/usr/local/bin`）にシンボリックリンクを張ります。リンク先は手元のリポジトリです。手元にない場合、ビルドなら作業フォルダ、リリースならそのタグのスクリプトを GitHub から `~/Library/Application Support/dev.ikeyu.mizuya/bin/` に取ってきて、そこへ張ります。

## リリースの出し方

GitHub Releases は、リポジトリごとの配布用のファイル置き場です。git のタグ（`v1.0.0` など）ごとに一つのリリースを作り、ビルド済みのファイルを添付できます。public のリポジトリなら、誰でもログインなしで落とせます。

各アプリのリリースは、GitHub Actions（GitHub の macOS のマシン）でビルドして作ります。ビルドの手順は、このリポジトリの共通のワークフロー [`.github/workflows/release-app.yml`](.github/workflows/release-app.yml) にまとめてあり、各アプリのリポジトリからはそれを呼ぶだけです。

### はじめに一度だけ：アプリのリポジトリにワークフローを置く

[`templates/release.yml`](templates/release.yml) を、アプリのリポジトリの `.github/workflows/release.yml` に写します。`name` / `build` / `product` を `apps.toml` のそのアプリの値に合わせ、Swift Package のアプリでは `flutter: false`、`test: swift test` にします。

```yaml
jobs:
  release:
    permissions:
      contents: write
    uses: ikeyu0806/Mizuya/.github/workflows/release-app.yml@main
    with:
      name: Kakemono
      build: scripts/bundle.sh
      product: build/Kakemono.app
      flutter: false
      test: swift test
```

コミットして push しておきます。

### 版を出す：main に push する

`main` に push すると Actions が動き、テストを通してからビルドし、数分で `<name>.zip` の付いたリリースができます。版は、いちばん新しいタグのパッチ番号を一つ上げたもの（`v1.0.1` の次は `v1.0.2`）になり、アプリの版もそれに合います。進み具合はリポジトリの「Actions」タブか `gh run watch` で見られます。できたら、ほかの Mac で `mizuya update` すれば入れ替わります。

- 文書だけの変更（`*.md` と `docs/`）と、コミットメッセージに `[skip ci]` を入れた push では、リリースしません。
- テストかビルドに失敗すると、リリースは作られません。直してもう一度 push します。
- `v1.1.0` のように大きく上げたいときは、コミットとタグを一緒に push します（`git tag v1.1.0 && git push origin main v1.1.0`）。
- 出したリリースに問題があったら、そのリリースを消すと（`gh release delete v1.0.2 --cleanup-tag`）、一つ前が最新に戻ります。ほかの Mac で `mizuya update` すると、前の版に戻ります。

### Mizuya そのもののリリース

`src` や `apps.toml` などを変えて `main` に push すると、[`.github/workflows/release.yml`](.github/workflows/release.yml) が Apple シリコンと Intel の両方で動く `mizuya` を `mizuya-macos.tar.gz` にして、同じように版を上げたリリースに添付します。`install.sh` はこれを落とします。`apps.toml` にアプリを足したときは、ほかの Mac で `install.sh` の一行をもう一度実行すると、一覧に入ります。

## 入れ方（開発している Mac）

```sh
cargo install --path .
```

`~/.cargo/bin/mizuya` に入ります（`~/.cargo/bin` を PATH に入れておきます）。ビルドで入れるには Flutter（`flutter`）と Xcode が必要です。

## 開発

```sh
cargo test
cargo run -- list
```

テストは一時フォルダの中に `/Applications` やリリース（`file://`）の代わりを作って、ビルド・リリースそれぞれの入れる・新しくする・外すを確かめます。

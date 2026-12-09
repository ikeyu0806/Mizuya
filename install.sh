#!/bin/sh
# Mizuya（水屋）の最新のリリースを入れる。Rust も Xcode もいらない。
#
#   curl -fsSL https://raw.githubusercontent.com/ikeyu0806/Mizuya/main/install.sh | sh
#
# Homebrew があれば /opt/homebrew/bin に、なければ ~/.local/bin に入れる。
set -eu

url=https://github.com/ikeyu0806/Mizuya/releases/latest/download/mizuya-macos.tar.gz

if [ -w /opt/homebrew/bin ]; then
  bin_dir=/opt/homebrew/bin
else
  bin_dir="$HOME/.local/bin"
  mkdir -p "$bin_dir"
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
curl -fsSL "$url" -o "$tmp/mizuya.tar.gz"
tar -xzf "$tmp/mizuya.tar.gz" -C "$tmp"
install -m 755 "$tmp/mizuya" "$bin_dir/mizuya"
echo "$bin_dir/mizuya を入れました"

case ":$PATH:" in
  *":$bin_dir:"*) ;;
  *)
    echo
    echo "$bin_dir が PATH に入っていません。~/.zshrc に次の一行を足してください:"
    echo "  export PATH=\"$bin_dir:\$PATH\""
    ;;
esac

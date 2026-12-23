#!/bin/sh
# 用 Verus 证明同步合并的正确性。验证的 merge.rs 就是产品编译的那个文件。
# 首次运行会下载固定版本的 Verus 并核对校验和，另需一套它指定的 Rust 工具链。
set -e
cd "$(dirname "$0")/../core"
V=0.2026.12.20.7c69201
SUM=2b4d17369c8e8e19d20455cda8ac057685c0f0735483ea964f99f4c7ba56627c
RUST=1.100.1-aarch64-apple-darwin
D="$HOME/.cache/verus/$V"
if [ ! -x "$D/verus-arm64-macos/verus" ]; then
  mkdir -p "$D"
  curl -fsSL -o "$D/v.zip" "https://github.com/verus-lang/verus/releases/download/release/$V/verus-$V-arm64-macos.zip"
  echo "$SUM  $D/v.zip" | shasum -a 256 -c -
  unzip -q "$D/v.zip" -d "$D"
fi
rm -f "$D/v.zip"
rustup toolchain list | grep -q "^$RUST" || rustup toolchain install "$RUST" --profile minimal -c rustc-dev,llvm-tools
# --no-cheating：出现 assume / admit 之类跳过证明的写法就算失败
exec "$D/verus-arm64-macos/verus" verify/main.rs --no-cheating "$@"

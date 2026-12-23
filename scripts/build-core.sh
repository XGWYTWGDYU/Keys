#!/bin/sh
# 由 Xcode 调用：为当前平台编译 Rust 核心
set -eu
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
case "$PLATFORM_NAME" in
  iphonesimulator) T=aarch64-apple-ios-sim; export IPHONEOS_DEPLOYMENT_TARGET ;;
  iphoneos) T=aarch64-apple-ios; export IPHONEOS_DEPLOYMENT_TARGET ;;
  macosx) T=aarch64-apple-darwin; export MACOSX_DEPLOYMENT_TARGET ;;
  *) echo "不支持的平台 $PLATFORM_NAME" >&2; exit 1 ;;
esac
# Xcode 注入的 SDKROOT 会让（在本机运行的）构建脚本误用 iOS SDK；Mac 目标则必须有
unset SDKROOT
[ "$PLATFORM_NAME" != macosx ] || { SDKROOT="$(xcrun --sdk macosx --show-sdk-path)"; export SDKROOT; }
cd "$SRCROOT/core"
cargo build --target-dir ../build/core --release --target "$T" -p keys-core --lib
OUT="$SRCROOT/build/core/apple/$PLATFORM_NAME"
mkdir -p "$OUT"
cmp -s "../build/core/$T/release/libkeys_core.a" "$OUT/libkeys_core.a" || cp "../build/core/$T/release/libkeys_core.a" "$OUT/"

#!/bin/sh
# 构建本机签名的 macOS 版（不需要开发者账号；没有系统自动填充）：scripts/mac.sh
# 产物：build/mac/Build/Products/Release/Keys.app
cd "$(dirname "$0")/.." && mkdir -p build && xcodegen generate -q || exit 1
xcodebuild -project Keys.xcodeproj -scheme KeysMac -configuration Release -destination "platform=macOS,arch=arm64" -derivedDataPath build/mac -quiet \
  CODE_SIGN_STYLE=Manual CODE_SIGN_IDENTITY=- CODE_SIGN_ENTITLEMENTS="$PWD/app/Mac/Local.entitlements" build 2>&1 | grep -E "error|warning: (var|unused|imm)|\*\*" | sort -u | head -60

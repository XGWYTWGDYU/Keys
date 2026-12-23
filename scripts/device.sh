#!/bin/sh
# 构建并签名真机版：scripts/device.sh <开发者团队 ID>
# 首次要先用 Xcode 打开一次工程的签名页，让它在账号里登记共享数据组和 iCloud 容器。
# 产物：build/device/Build/Products/Release-iphoneos/Keys.app
[ -n "$1" ] || { echo "用法：scripts/device.sh <团队 ID>"; exit 1; }
cd "$(dirname "$0")/.." && mkdir -p build && xcodegen generate -q || exit 1
xcodebuild -project Keys.xcodeproj -scheme Keys -configuration Release -destination "generic/platform=iOS" -derivedDataPath build/device -quiet \
  -allowProvisioningUpdates DEVELOPMENT_TEAM="$1" build 2>&1 | grep -E "error|\*\*" | sort -u | head -40

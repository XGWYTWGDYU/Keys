#!/bin/sh
# 构建 iOS 模拟器版本：scripts/ios.sh [模拟器 UDID]
D="name=iPhone 17"; [ -z "$1" ] || D="id=$1"
cd "$(dirname "$0")/.." && mkdir -p build && xcodegen generate -q || exit 1
xcodebuild -project Keys.xcodeproj -scheme Keys -destination "platform=iOS Simulator,$D" -derivedDataPath build/ios -quiet build 2>&1 | grep -E "error:|warning: (var|unused|imm)|BUILD|\*\*" | sort -u | head -60

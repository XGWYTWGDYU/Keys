#!/bin/sh
# scripts/package.sh [mac|ios]，不写则两个都打
# 打包到 build/dist/：Mac dmg（仅 arm64，本机签名）和 iOS ipa（未签名，需自行签名后安装）
set -eu
cd "$(dirname "$0")/.."
V=$(sed -n 's/.*MARKETING_VERSION: "\(.*\)"/\1/p' project.yml)
W=${1:-all}
mkdir -p build
T=$(mktemp -d "$PWD/build/tmp.XXXXXX"); trap 'rm -rf "$T"' EXIT
rm -rf build/dist; mkdir -p build/dist "$T/dmg" "$T/ipa/Payload"
# 不把本机的用户目录写进安装包
for t in AARCH64_APPLE_IOS AARCH64_APPLE_DARWIN; do export "CARGO_TARGET_${t}_RUSTFLAGS=--remap-path-prefix=$HOME=~"; done
export CFLAGS="-ffile-prefix-map=$HOME=~"
xcodegen generate -q

if [ "$W" != ios ]; then
xcodebuild -project Keys.xcodeproj -scheme KeysMac -configuration Release -destination "generic/platform=macOS" -derivedDataPath build/package -quiet \
  DEPLOYMENT_POSTPROCESSING=YES ARCHS=arm64 CODE_SIGN_STYLE=Manual CODE_SIGN_IDENTITY=- CODE_SIGN_ENTITLEMENTS="$PWD/app/Mac/Local.entitlements" build
M=build/package/Build/Products/Release/Keys.app
codesign --verify --deep --strict "$M"
[ "$(lipo -archs "$M/Contents/MacOS/Keys")" = arm64 ]
ditto "$M" "$T/dmg/Keys.app"
ln -s /Applications "$T/dmg/Applications"
hdiutil create -quiet -volname Keys -srcfolder "$T/dmg" -format UDZO "build/dist/Keys-$V-arm64.dmg"
fi

if [ "$W" != mac ]; then
xcodebuild -project Keys.xcodeproj -scheme Keys -configuration Release -destination "generic/platform=iOS" -derivedDataPath build/package -quiet \
  DEPLOYMENT_POSTPROCESSING=YES CODE_SIGNING_ALLOWED=NO build
ditto build/package/Build/Products/Release-iphoneos/Keys.app "$T/ipa/Payload/Keys.app"
ditto -c -k --norsrc --keepParent "$T/ipa/Payload" "build/dist/Keys-$V.ipa"
fi

(cd build/dist && shasum -a 256 Keys-*)

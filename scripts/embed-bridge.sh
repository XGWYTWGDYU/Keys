#!/bin/sh
# 仅 macOS：把原生消息宿主放进 App 包并用同一身份签名
set -eu
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:$PATH"
SDKROOT="$(xcrun --sdk macosx --show-sdk-path)"; export SDKROOT
cd "$SRCROOT/core"
cargo build --target-dir ../build/core --release --target aarch64-apple-darwin -p keys-bridge
D="$TARGET_BUILD_DIR/$CONTENTS_FOLDER_PATH/Helpers"
mkdir -p "$D"
cp ../build/core/aarch64-apple-darwin/release/keys-bridge "$D/"
# 它只连本机套接字，不需要任何权限声明
[ -z "${EXPANDED_CODE_SIGN_IDENTITY:-}" ] || codesign --force --options runtime -s "$EXPANDED_CODE_SIGN_IDENTITY" "$D/keys-bridge"

# 浏览器扩展也随 App 分发。版本号后两段取自内容，内容一变版本就变，浏览器里的扩展据此自己更新
X="$TARGET_BUILD_DIR/$UNLOCALIZED_RESOURCES_FOLDER_PATH/extension"
rm -rf "$X"; mkdir -p "$X"
cp -R "$SRCROOT/extension/" "$X/"
find "$X" -name .DS_Store -delete
H=$(cd "$X" && find . -type f | LC_ALL=C sort | xargs shasum -a 256 | shasum -a 256)
V="$((0x$(printf %s "$H" | cut -c1-4))).$((0x$(printf %s "$H" | cut -c5-8)))"
sed -i '' -E "s/(\"version\": \"[0-9]+\.[0-9]+)\"/\1.$V\"/" "$X/manifest.json"

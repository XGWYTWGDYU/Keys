#!/bin/sh
# 由 XcodeGen 在生成工程后调用：直接用 Xcode 打开工程时，产物也放进 build/
# Xcode 只认个人设置里的这一项，写在共享设置里无效
set -eu
D="Keys.xcodeproj/project.xcworkspace/xcuserdata/$(id -un).xcuserdatad"
mkdir -p "$D"
F="$D/WorkspaceSettings.xcsettings"
[ -f "$F" ] || plutil -create xml1 "$F"
plutil -replace DerivedDataLocationStyle -string WorkspaceRelativePath "$F"
plutil -replace DerivedDataCustomLocation -string build/xcode "$F"

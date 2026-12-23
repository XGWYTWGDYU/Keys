# Keys

基于 Rust 核心的本地密码管理器，支持存储 SSH 密钥、银行卡和助记词等内容。通过本地局域网同步，支持 iCloud 备份和 Apple 密码管理器一键导入。

<p>
  <img src="docs/list.png" width="24%" alt="条目列表">
  <img src="docs/login.png" width="24%" alt="登录详情">
  <img src="docs/card.png" width="24%" alt="银行卡">
  <img src="docs/generator.png" width="24%" alt="密码生成器">
</p>

## 下载

在 [Releases](../../releases) 下载，需要 iOS 26 或 macOS 26。

- **Mac**：dmg，仅支持 Apple 芯片。没有公证，首次打开要在「系统设置 → 隐私与安全性」里放行；不含系统自动填充。
- **iPhone / iPad**：ipa 未签名，需自行签名后安装。

## 构建

需要 Xcode 27、[XcodeGen](https://github.com/yonaskolb/XcodeGen) 和 Rust。

```bash
brew install xcodegen
rustup target add aarch64-apple-ios aarch64-apple-ios-sim aarch64-apple-darwin

scripts/ios.sh                # iOS 模拟器
scripts/mac.sh                # Mac
scripts/device.sh <团队 ID>   # iPhone / iPad 真机
scripts/package.sh            # 打包 dmg 和 ipa
```

所有编译产物都在 `build/`，安装包在 `build/dist/`。

真机签名前，把代码里的 `app.jorh5c95ec` 全部换成自己的标识。

## 许可

[MIT](LICENSE)

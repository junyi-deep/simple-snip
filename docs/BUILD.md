# 构建与本地打包

## macOS ARM64

安装 Rust Stable 1.99+ 与 Xcode；保持 Cargo.lock，禁止独立升级某一个 gpui-pre snapshot。

```sh
MACOSX_DEPLOYMENT_TARGET=15.0 cargo build --locked --release --target aarch64-apple-darwin
python3 scripts/notices.py --target aarch64-apple-darwin
bash packaging/macos/bundle.sh release
```

生成 `dist/DeskFacet.app`、`DeskFacet_<version>_macos-arm64_unsigned.zip` 和同名 DMG，版本取自 Info.plist。脚本断言 ARM64，嵌入原创图标和 Info.plist，校验 ad-hoc 签名；这是本地测试签名，**未公证**。原始 `assets/icons/app.svg` 与 `scripts/make-icons.py` 独立设计，无专有图片资源。

本地包重建会改变 ad-hoc 代码身份，已有 TCC 录屏条目可能仍绑定旧程序；请移除旧条目并重新添加当前 `.app`。本机 `security find-identity -v -p codesigning` 返回 0 个有效身份，不能交付持久的正式签名。脚本支持通过 `DESKFACET_SIGN_IDENTITY` 指定已有有效身份（hardened runtime / timestamp），不会生成证书或降低系统权限要求。

如果安装在 `/Applications`，请从菜单栏退出 DeskFacet，在「系统设置 → 隐私与安全性 → 屏幕与系统音频录制」中用 `−` 移除旧条目，再用 `+` 添加 `/Applications/DeskFacet.app` 并开启。重新打开应用后按 F1，或在「偏好设置 → 关于」点击「重新验证」。关闭设置窗口后应用仍在菜单栏运行。

支持录屏清理的应用内更新器会用当前安装包的签名要求验证新版。确认要求不兼容时，旧进程退出并成功替换应用后，更新助手会尝试清除当前用户的 DeskFacet 录屏授权，再打开新版。新版会提示清理结果并提供系统设置入口，录屏授权由用户重新确认。清理失败时可直接在系统设置移除旧条目并添加新版。兼容的签名升级会保留旧授权。已经安装的旧版更新器需要先升级一次，下一次应用内更新才会执行该流程。

正式分发流程已接入打包脚本和标签流水线：配置有效 Developer ID Application 身份与公证凭据后，自动签名、公证、staple 并校验应用和 DMG。详见 [macOS 签名与公证](MACOS_SIGNING.md)。当前未提供证书或公证凭据，未执行真实公证；未配置时仍为 `_unsigned` 测试包。下载后出现 Apple 无法验证提示的原因是分发签名 / 公证缺失，与录屏权限不同。

### 日常 Debug 与录屏授权

先从托盘退出已有进程，再在仓库根目录执行：

```sh
bash packaging/macos/bundle.sh debug
open -n \
  --env 'RUST_LOG=DeskFacet=debug,snip_platform=debug' \
  --env 'RUST_BACKTRACE=1' \
  --stdout /tmp/deskfacet-debug.stdout.log \
  --stderr /tmp/deskfacet-debug.stderr.log \
  "$PWD/dist/DeskFacet.app"
tail -f /tmp/deskfacet-debug.{stdout,stderr}.log
```

Debug 模式使用 `target/aarch64-apple-darwin/debug/DeskFacet`，只封装并签名 `.app`，不生成 ZIP / DMG。权限在系统设置中添加当前 `dist/DeskFacet.app`；不要混用其他预览包、下载包或 `target/debug` 裸程序。完成授权后保持该构建不变，完整退出并重新启动后测试截图。

若开关已开仍被拒绝，检查当前签名：

```sh
codesign -d -r- 'dist/DeskFacet.app'
```

2026-11-01 本机实际遇到 TCC 日志 `Failed to match existing code requirement`：授权记录要求旧 cdhash，当前包已经是另一 cdhash。重启或只看开关不能证明当前代码已获得授权。确认该原因、并同意撤销本应用已有录屏授权后，可仅重置这一条服务：

```sh
tccutil reset ScreenCapture dev.deskfacet.desktop
```

随后启动当前包，在「隐私与安全 → 录屏与系统录音」重新添加当前 `.app` 并开启；文件选择框必须选中应用并点击「打开」，最后完成系统要求的退出 / 重开。系统触控 ID / 密码和最终授权由用户完成。不要重置所有应用权限，也不要在每次启动脚本中自动执行 reset。

如果 `tccutil` 返回 `Failed to reset`，在系统日志中检查 TCC 的具体错误。2026-11-26 本机从 tty7 运行时，`tccd` 已找到应用 ID，但报 `Failed to create attribution chain from message`，旧录屏条目仍在。当时完全退出旧版应用后，从 macOS 自带的「终端」重新执行上述定向命令，实际返回重置成功。

固定 `.app` 路径不能让 ad-hoc 身份跨构建稳定。长期调试应使用同一有效 Apple Development 签名身份；机制见 [Apple TN3127](https://developer.apple.com/documentation/technotes/tn3127-inside-code-signing-requirements)。现有证书分支会启用 hardened runtime，若需要 LLDB 附加还需调试专用的 `get-task-allow`，不能带入 Release。

## Windows AMD64

Windows 10 2004+ / Windows 11、VS 2022 C++ Build Tools、Windows SDK、CMake、Rust MSVC。

```powershell
cargo build --locked --release --target x86_64-pc-windows-msvc
python scripts/notices.py --target x86_64-pc-windows-msvc
./packaging/windows/package.ps1
```

生成 `DeskFacet_<version>_win-amd64_unsigned.zip`，入口为 `DeskFacet.exe`。GUI 程序启动时不显示控制台，构建时嵌入图标和产品元数据。GPUI 的 manifest 声明 PerMonitorV2。

本机从 macOS 执行完整 Windows GUI cargo check 时，GPUI build.rs 报 `NotAttempted("llvm-rc")`，因此未生成 Windows 可执行文件。平台库已能通过 `cargo check -p snip-platform --target x86_64-pc-windows-msvc`。应在 CI / Windows 原生环境完成资源编译、链接和运行测试，不能把 Rust target 已安装等同于平台构建完成。

## 品牌升级兼容性

macOS 应用使用 `dev.deskfacet.desktop`，可执行文件为 `DeskFacet.app/Contents/MacOS/DeskFacet`。Windows ZIP 仅包含一个 `DeskFacet.exe`。从 v0.1.1 及更早版本升级时，请退出旧应用，手动下载并安装新版。macOS 可能需要重新授权录屏、辅助功能和登录项。已有的偏好设置和截图历史会继续读取。

## CI

`.github/workflows/build.yml` 只包含 Windows AMD64 / macOS ARM64：fmt、check、Clippy、单元测试、release、许可证通知与本地测试包。系统级测试需桌面 / 权限，标记 ignored 并提供人工步骤，不会在无头 CI 中冒充通过。

## GitHub 标签发布

公开仓库：junyi-deep/DeskFacet。推送标签、PR 和手动分发会执行检查；普通 main 文档提交不重复构建。修改 Cargo 版本和 macOS Info.plist，执行 `python3 scripts/validate-release.py v0.0.1`（未来替换为新版本），提交并推送同名标签。Workflow 仅在两个原生平台的 fmt / check / Clippy / test / Release / 打包全部成功后创建 Release，生成每个安装包的 SHA256SUMS 并上传。GitHub Actions 只有发布 job 获得 contents:write，普通构建 contents:read。macOS runner 明确断言 ARM64。

默认包标注 unsigned；配置 `MACOS_SIGNED_RELEASE=true` 及所需 Secrets 后，标签流水线才会生成经过公证验证的 macOS 包。代码签名证书未提供时，不能称公证发行版。机器原始验证日志保留本地且被 .gitignore 排除，仓库公开可复现步骤及结果摘要。

Windows 运行要求：Windows ZIP 中的程序实际导入 VCRUNTIME140.dll；首次运行前需安装微软官方 x64 Visual C++ v14 运行库（https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist ）。当前 ZIP 不捆绑该运行库。另导入系统 icuuc.dll，Windows 10 早于 1703 不满足这一依赖；该下界来自 DLL/API，不能替代完整最低系统真机验收。

# 实际测试记录

## 2026-12-08 · DeskFacet 品牌、文字标注和新装默认值

在 GPUI 的贴图编辑器里以 50% 缩放输入「国Wii」。旧逻辑输入首字后向左滚动 4 个逻辑像素。输入框与提交后的宽度分别为 78 和 93 个逻辑像素，高度分别为 33.15 和 39 个逻辑像素。修复后该回归通过。macOS Retina 原生截图中首字完整可见，输入和提交后的蓝框位置与 291×156 物理像素尺寸一致。可用 `target/debug/deskfacet --docs-demo text-entry` 和 `--docs-demo text-committed` 复现。

配置测试覆盖首次安装默认开启蓝粉柔光丝带和输入法指示器，以及沿用旧配置目录和已保存的关闭选项。macOS ARM64 通过格式化、编译、Clippy 及工作区 169 项测试，另有 4 项交互用例默认跳过。Release 测试包通过应用签名、ZIP 解包和 DMG 校验，托盘、贴图窗口和截图工具栏原生冒烟均通过。新旧安装包的原生冒烟均记录到既有 GPUI `RefCell already borrowed` 日志。Windows AMD64 平台库和更新器通过交叉编译检查，原生 GUI 未在 Windows 桌面运行。 [官网验证记录](WEBSITE.md)

v0.1.0 标签指向 `5c04d329de9db8ec703007c25b9105c59a7ff7b2`。Windows AMD64 原生 CI 通过 168 项测试、Release 构建和打包，3 项交互用例默认跳过。GitHub 两次未能分配 macOS ARM64 托管运行器，本次 macOS 发行包由同一标签源码在本机原生构建，169 项 Rust 测试和 6 项分发流程测试通过。三个公开制品均返回 HTTP 200，SHA-256 与 GitHub 资产摘要及公开清单一致。已核对 Windows GUI 架构、旧版升级副本、macOS ARM64 架构、版本号和旧版可执行路径。macOS 发行包未公证。 [公开发行版](https://github.com/junyi-deep/simple-snip/releases/tag/v0.1.0) [标签流水线](https://github.com/junyi-deep/simple-snip/actions/runs/47872557362)

## 2026-12-04 · macOS 文本光标指示灯的位置

在本机 48 点字的原生 `NSTextView` 合成测试框中，系统辅助功能返回的零长度选区顶部为 216 点，原生插入光标顶部为 272 点、底部为 328 点。旧版指示灯从 276 点开始，落在光标范围内。回归测试用这组坐标复现偏差，也覆盖空白编辑区、原本正确的光标矩形和屏幕底边避让。

macOS ARM64 工作区 167 项 Rust 测试通过，4 项需交互环境的用例默认跳过。格式、编译、Clippy、Release 构建、临时签名和 DMG 校验通过。本机已替换为修复版，系统日志记录新版首次启动时辅助功能预检被拒绝。按用户要求，本次跳过重新授权后的安装版桌面复测。

v0.0.35 的 Windows AMD64 原生 CI 通过 166 项 Rust 测试，3 项交互用例默认跳过。macOS ARM64 首次因 GIF 重复帧测试的实测延时低于断言区间而失败，同一提交重试后 167 项通过，4 项交互用例默认跳过。两个平台均通过格式、编译、Clippy、Release 构建和打包。 [标签流水线](https://github.com/junyi-deep/simple-snip/actions/runs/47237733322)

公开发行的三个制品均已下载，SHA-256 与发布清单及 GitHub 资产摘要一致。两个 ZIP 的完整性、Windows AMD64 GUI、macOS ARM64 及双版本号通过校验。macOS ZIP 与 DMG 内的主程序和 Info.plist 完全相同，临时签名和 DMG 校验通过。macOS 发行包未公证。 [公开发行版](https://github.com/junyi-deep/simple-snip/releases/tag/v0.0.35)

## 2026-12-03 · macOS 清风输入法和浏览器文本光标

本机清风 0.135.0 的只读菜单回报英文时，系统仍报告 `to.feng.inputmethod.WindInput.mode` 和 `zh-Hans`，旧版浮窗实拍为中文黄色。原生源码使用清风的精简系统输入菜单查询，仅解释「英文」项是否勾选。回归覆盖同一连接的中英文应答、未知协议项回退及普通输入源隔离。 [清风对接源码](https://github.com/huanfeng/WindInput/tree/v0.135.0/wind_macos)

修复版直接连入本机运行中的清风，两次读取同一连接均返回英文。打包并替换本机应用后，系统输入源始终为 `zh-Hans`，清风切换时浮窗实拍分别显示英文蓝色 RGB `(53,169,239)` 和中文黄色 RGB `(255,200,62)`。macOS ARM64 工作区 163 项 Rust 测试通过，4 项系统交互用例默认跳过。格式、编译、Clippy、Release 构建、DMG 和应用签名完整性通过。

系统日志确认旧版进程当前签名已获辅助功能许可。「文本编辑」的合成文档中旧版成功定位插入点。在 Chrome 的合成普通输入框和富文本区中，普通浏览器实例的旧版指示点跟随鼠标，开启完整渲染器辅助功能的隔离 Chrome 实例可随两个插入点切换。修复版在已授权的 Chromium 前台应用缺少坐标时请求网页辅助功能，并校验可见坐标及采用备用焦点属性。 [Chromium 实现](https://chromium.googlesource.com/chromium/src.git/+/refs/heads/main/chrome/browser/chrome_browser_application_mac.mm)

用户为安装后的修复版授予辅助功能权限，系统日志返回允许。修复版在普通 Chrome 实例中随合成测试页的普通输入框和富文本框切换，诊断日志标记为文本光标跟随，鼠标保持原位。「文本编辑」的合成文档也通过定位复测。

## v0.0.31 · Issue #7 标注、OCR 与剪贴板贴图

`cargo test --locked pending_ocr_keeps_the_pin_editor_when_focus_changes` 在旧逻辑复现扫描中失焦关闭工具栏，修复后通过。GPUI 事件回归验证 OCR 默认与工具栏等宽，Ctrl+C 或 Command+C 只复制选中的字符，结果面板保持打开；独立拖动结果框仍通过回归。透明 PNG 水印回归覆盖本地文件解码、仅依赖图片的合成、保留 alpha、旋转、重复密度、切换文字水印和撤销。

带 1600×1030 图片的贴图事件通过尺寸回归。macOS Retina 的原生调试窗口用 1440×960 合成图复测，窗口实拍为 1488×1008，扣除四周各 24 个物理像素的阴影留边后，图像区为原始的 1440×960。可用 `target/debug/simple-snip --docs-demo clipboard-pin` 复现。`--docs-demo watermark-image` 原生窗口截图看到了水印控件首帧，锁屏时截图未捕获异步重绘的水印像素，最终图像的水印由合成回归验证。Windows 托盘物理双击和 macOS 文件选择器人工交互未计为已验收。

首次打标签后，Windows 的 GPUI 测试窗口没有通过 Win32 `WM_SIZE` 同步视口，尺寸回归读到了旧值，流水线停在测试阶段。无原生句柄时现在显式同步尺寸并激活窗口。失败标签 `v0.0.30` 没有发布，修正使用 `v0.0.31`。 [首次构建日志](https://github.com/junyi-deep/simple-snip/actions/runs/46605560690)

Windows AMD64 和 macOS ARM64 原生 CI 各通过 154 项 Rust 测试，分别有 3 项和 4 项需要桌面的用例默认跳过。两边均通过格式、编译、Clippy、Release 构建及打包。macOS 的 6 项分发流程测试通过。 [构建日志](https://github.com/junyi-deep/simple-snip/actions/runs/46607255174)

已下载三个公开安装包并核对 SHA-256，与发布校验文件和 GitHub 资产摘要一致。Windows AMD64 GUI、macOS ARM64 与版本号、两个 ZIP 的完整性、DMG 校验和 macOS 临时签名均通过。 [公开发行版](https://github.com/junyi-deep/simple-snip/releases/tag/v0.0.31)

## v0.0.29 · 输入法状态、光标定位与设置样式

在系统仍报告简体鼠须管输入源时，实际运行鼠须管 1.1.2 的 `--getascii`，确认其内部状态为 ASCII。旧版浮窗仍是中文配色。前台 Chrome 中的旧版浮窗还回退到了鼠标位置。回归覆盖鼠须管的状态优先级、普通输入源回退、零宽光标矩形、浏览器文本标记、相邻字形及负坐标显示器上的位置。

macOS 原生窗口实拍复查了最小尺寸深色设置的 12 个页面，以及常规尺寸的浅色「通用」和「输入法指示器」。确认侧栏的最后一项、各页图标、六个色板和辅助功能提示可见。复现命令为 `target/debug/simple-snip --docs-demo settings-light 11` 或 `target/debug/simple-snip --docs-demo settings-dark 11`。查看 [浅色实拍](ui-screenshots/v0.0.29-ime-light.png) 和 [最小尺寸深色实拍](ui-screenshots/v0.0.29-ime-dark.png)。

用 `target/debug/simple-snip --docs-demo ime` 复现浮窗首次呈现时的全透明画面。窗口初始化时直接载入当前指示样式后，同一环境的原生窗口截图显示蓝色 EN 指示点和透明背景，原生窗口属性确认置顶、鼠标穿透，窗口原点相对当前鼠标坐标的偏移符合预期。查看 [指示器实拍](ui-screenshots/v0.0.29-ime-badge.png)。

修复后尝试前台应用实测时，本机处于锁屏状态。鼠须管物理切换及 ChatGPT 输入框文本光标跟随仍需解锁后，在当前签名具有辅助功能授权的情况下复测。先开启偏好设置中的「显示输入法指示器」，然后用「仅文本光标」在普通文本框排除鼠标回退，再切换鼠须管中英文，观察光标下方指示点。

[标签流水线](https://github.com/junyi-deep/simple-snip/actions/runs/46563472308) 在 Windows AMD64 和 macOS ARM64 原生运行器均通过格式化、编译检查、Clippy、测试、发布构建和打包。两边各有 150 项 Rust 自动测试通过，Windows 有 3 项、macOS 有 4 项需真实桌面的测试默认跳过。macOS 的 6 项分发流程测试通过。构建标签指向 `9475670e166b8b22db06842618eb7167deee0995`。

[公开发行版](https://github.com/junyi-deep/simple-snip/releases/tag/v0.0.29) 的三个安装包均已下载，SHA-256 同时匹配 GitHub 资产摘要和发布校验清单。两个 ZIP 的完整性、Windows AMD64 GUI、macOS ARM64 架构与版本、DMG 校验和 macOS 临时签名完整性均通过。只读挂载 DMG 后确认其二进制和 Info.plist 与 ZIP 中的文件逐字节一致。macOS 安装包未经 Apple 公证。

## 2026-11-30 · 开机自启动与输入法指示器

在 macOS ARM64 上用独立应用包验证 `SMAppService.mainApp` 注册为 Enabled 后可注销回 NotRegistered。测试项已注销，没有修改已安装的 Simple Snip。另用 `target/debug/simple-snip --docs-demo ime` 验证真实 GPUI 设置窗口和约 58×32 逻辑像素的置顶指示器创建，原生日志确认窗口透明且鼠标穿透。测试期间系统处于锁屏状态，未验收物理鼠标移动、文本光标跟随或输入源切换的目视效果。

macOS workspace 146 项 Rust 自动测试通过，覆盖旧配置默认开启自启动、保留关闭状态、输入法设置自动保存、大写锁定优先级、鼠标回退和负坐标屏幕边界。格式检查和 Clippy 通过。Windows AMD64 的平台 crate 通过交叉编译检查和 Clippy。完整 Windows GUI 交叉检查停在 GPUI 资源编译缺少 `llvm-rc`，Windows 桌面操作未验收。

桌面验收时，在「通用」关闭或开启自启动，核对系统登录项并重新登录。打开输入法指示器，分别切换中文、英文和 Caps Lock，检查鼠标与文本光标模式，在屏幕边缘确认位置后分别执行截图和 GIF 录制。macOS 的文本光标模式还需分别检查辅助功能授权及未授权时的回退。

## v0.0.28 发布与本机安装

[标签流水线](https://github.com/junyi-deep/simple-snip/actions/runs/46016713804) 在 Windows AMD64 和 macOS ARM64 原生运行器通过格式化、编译检查、Clippy、测试、发布构建和打包。Windows 144 项、macOS 142 项 Rust 自动测试通过，分别有 3 项和 4 项需真实桌面的测试默认跳过。macOS 的 6 项分发流程测试通过。发布标签指向 `b4af6f649e8f2d4360bcf98d8b5422bf94244aa8`。

[公开发行版](https://github.com/junyi-deep/simple-snip/releases/tag/v0.0.28) 的三个安装包已下载，SHA-256 同时匹配校验文件和 GitHub 资产摘要。ZIP 完整性、Windows AMD64 GUI、macOS ARM64 和双版本号、DMG 校验及 macOS 临时签名完整性均通过。

本机使用已核验的公开 ZIP 和标签中的更新助手替换了 `/Applications/Simple Snip.app`。签名身份比较确认旧要求不兼容，系统返回录屏授权重置成功。已核对主程序与发布包逐字节一致，并确认 v0.0.28 从安装路径启动，收到清理成功的参数，当前只运行一个实例。复查时 Mac 处于锁屏状态，尚未完成用户重新授权后的截图验收。

## 2026-11-27 · macOS 应用内升级与录屏权限

使用两个签名不同的临时测试应用，在本机 Apple Silicon 验证升级助手等待旧进程退出、替换应用并启动新版。隔离应用位于用户应用程序目录，没有使用 Simple Snip 的录屏授权。真实 `tccutil` 返回重置成功，新版收到成功提示参数。在临时目录试跑时，Launch Services 未找到测试应用的 Bundle ID，重置失败后新版仍启动并收到失败提示参数。测试没有操作已安装的 Simple Snip，也没有验收在系统设置授予新版权限后的实际截图。

升级回归使用真实 `codesign` 比较签名要求，并覆盖签名兼容时保留授权、替换失败时跳过重置、重置失败时继续安装。重置失败走系统设置入口。

本机 macOS workspace 142 项 Rust 测试通过，4 项需桌面的用例按既有条件跳过。workspace 格式检查、Clippy `-D warnings`、升级脚本语法检查和 Windows AMD64 的 `snip-update` 交叉编译检查通过。

## 2026-11-27 · v0.0.27 发布核验

[发布流水线](https://github.com/junyi-deep/simple-snip/actions/runs/45990476926) 在 Windows AMD64 和 macOS ARM64 原生运行器上通过格式化、编译检查、Clippy、测试、Release 构建及打包。Windows 144 项、macOS 140 项 Rust 自动测试通过，分别有 3 项和 4 项需真实桌面的测试默认跳过。macOS 的 6 项签名与公证流程测试通过。

Windows 原生回归检查无边框窗口缩放后的客户区尺寸，以及系统指针绘制到采集区域边缘时的裁剪。GPUI 回归覆盖截图编辑时输入水印并按回车、角度连续调整的撤销、新截图清空文字并保留角度、OCR 拖动缩放及工具栏实测高度。配置回归验证 GIF 鼠标指针默认开启且能保存关闭状态。Windows 弹窗外观尚未在交互桌面目视验收。本机 macOS 尝试比对指针开关时，系统会话处于锁屏状态，真实桌面采集仍待验收。

[公开发行版](https://github.com/junyi-deep/simple-snip/releases/tag/v0.0.27) 的三个安装包已下载并核对 SHA-256，与发布校验文件和 GitHub 资产摘要一致。两个 ZIP 的完整性、Windows AMD64 GUI、macOS ARM64 和双版本号均已验证，DMG 校验和与 macOS 临时签名完整性通过。macOS 安装包未经 Apple 公证。

## 2026-11-27：v0.0.26 发布核验

`v0.0.25` 标签的流水线已取消。当天本机复跑时，直接调用 Vision 的旧预设测试超过 60 秒仍未返回。`v0.0.26` 将该测试改为走应用的有界 OCR 子进程，正常返回的精确结果仍检查中文，回退时单独记录精确中文未验证。

[发布流水线](https://github.com/junyi-deep/simple-snip/actions/runs/45928627099) 的 Windows AMD64、macOS ARM64 和发布任务均成功，标签指向 `06266554f641a56e52b725fe8cc8a06696eea1c7`。Windows 140 项、macOS 137 项 Rust 测试通过，各有 3 项需要桌面权限的测试默认跳过。macOS 的 6 项签名和公证流程命令替身测试通过。

[公开发行版](https://github.com/junyi-deep/simple-snip/releases/tag/v0.0.26) 的三个安装包均已下载，SHA-256 与发布校验清单及 GitHub 资产摘要一致。ZIP 完整性、Windows AMD64 GUI、macOS ARM64 和双版本号、临时签名完整性及 DMG 校验通过。使用该发布 ZIP 替换了本机 `/Applications/Simple Snip.app`，已核对主程序字节、启动日志和 OCR 快速模式读出合成代码图的 32 行。此次安装尚未复测重新授权后的实际截图。

## 2026-11-26：OCR 结果代码编辑与模式记忆

macOS ARM64 全 workspace 130 项通过、3 项按既有条件跳过；Clippy、格式检查和 Debug 构建通过。新增回归覆盖贴图编辑器重建后恢复识别模式、偏好持久化、代码语言切换、文字修改、格式化撤销、复制以及手动重新识别确认取消后的文本保留。JSON 用例检查国际化文本、占位符、重复键、键顺序和数值原样保留；原生 Apple Vision 三个识别预设仍通过。

[原生窗口实拍](ui-screenshots/ocr-code-editor.png)展示内置示例中的自动 JSON 高亮、四行和工具条。在调试构建运行 `target/debug/simple-snip --docs-demo ocr-code` 复现。本次未运行 Windows 原生验证。


## 2026-11-23：v0.0.23 设置、更新与标注

格式化、编译、Clippy 和 124 项 macOS workspace 测试通过。新增回归覆盖启动与每小时间隔检查、关闭检查后不再请求、无效草稿时独立保存更新开关、通知去重及点击导航、OCR 复制前保留剪贴板、结果框两个方向的溢出与拖动、半透明水印合成与撤销。原生 Vision 在合成截图中识别 5 行。

检查了设置默认浅色、最小深色、标注快捷键、箭头和水印的真实 GPUI 首帧。macOS 锁屏时 `screencapture` 无法取得动态重绘，用内置 OCR 数据检查了结果框布局，通知点击和拖动以 GPUI 事件回归为准。复现：`target/debug/simple-snip --docs-demo settings-dark 9`、`--docs-demo update-toast`、`--docs-demo ocr-result`（原生识别）、`--docs-demo ocr-preview`（合成五行文本）或 `--docs-demo watermark`。

实拍：[通用设置](ui-screenshots/v0.0.23-settings.png)、[深色外观](ui-screenshots/v0.0.23-appearance.png)、[OCR 结果框](ui-screenshots/v0.0.23-ocr.png)、[文字水印](ui-screenshots/v0.0.23-watermark.png)。

## 2026-11-19：UI 重设计

本机 Apple Silicon 的真实 GPUI 窗口截图、尺寸与待验收项见 [ui-visual-verification.md](ui-visual-verification.md)。模拟双屏回归覆盖启动时两窗口共存、跨屏首拖即取得活动选区、开始框选后锁定、Esc 释放冻结帧。macOS Debug 原生 smoke 通过托盘、置顶/透明贴图、点击穿透恢复、多次创建与回收和采集控制栏生命周期。额外运行 `cargo test --locked -p snip-platform --test native -- --ignored`，3 项通过：真实桌面连续采集、Retina 区域边界和中英混合 OCR。未记录真实桌面图像。

`cargo fmt --all -- --check`、`cargo check --locked --workspace`、`cargo clippy --locked --workspace --all-targets -- -D warnings`、`cargo test --locked --workspace`（119 项常规测试通过）与 macOS ARM64 Release 构建通过。`block 0.1.6` 仍由工具链报告既有的未来兼容警告。

尝试在 macOS 执行 `cargo check --locked --workspace --target x86_64-pc-windows-msvc`，锁定依赖 `gpui-pre` 的资源编译在 `NotAttempted("llvm-rc")` 处停止；本次没有 Windows 构建或桌面验收结果。

## 2026-11-01：本地 Debug 录屏授权身份修复

用户反馈当前 Debug `.app` 已添加录屏开关但仍被拒绝。本机只读检查确认代码签名有效、签名方式为 ad-hoc；系统 tccd 日志明确显示 `Failed to match existing code requirement`，旧授权记录绑定的 cdhash 与当前构建不一致。不能将开关 on 当作当前代码已经获得授权，也不是通过绕过预检修复。

取得用户明确授权后，仅执行 `tccutil reset ScreenCapture dev.simplesnip.desktop`，系统返回成功；没有重置其他应用或其他隐私服务。启动已有的 `dist/Simple Snip.app`（0.0.12），通过截图入口进入系统设置。触控 ID 验证、最终添加应用和开启权限由用户手动完成；文件选择器中曾停留在尚未提交的阶段，选中当前应用并点击「打开」后才写入新授权。系统随后重开了应用。

保持该应用构建和签名不变，实际截图已显示冻结桌面的 Overlay，可用 Esc 取消；系统 tccd 日志确认当前 cdhash 校验 `status: 0`，`kTCCServiceScreenCapture` 返回 `Allowed (System Set)`。这是当前构建 / 单显示器的授权恢复验证，不代表 ad-hoc 授权跨重新编译稳定。未保存、上传桌面图像或提交系统原始日志，未修改 Rust 源码、重新签名或构建应用。调试及身份失配排查步骤补充在 BUILD.md。

## 2026-10-30：v0.0.6 发布复核

已推送注释标签 `v0.0.6`，目标提交 `6666f571f376a986fa0a6e42d8ff220bcd3b1d00`。[流水线 40913442851](https://github.com/junyi-deep/simple-snip/actions/runs/40913442851) 的 Windows、macOS、Release job 全部成功；实际日志为 Windows 54 项、macOS 53 项自动测试通过，两平台各另有 3 项系统测试默认 ignored。两个原生目标均通过 fmt / check / Clippy / Release / 打包和资产上传。

[v0.0.6 Release](https://github.com/junyi-deep/simple-snip/releases/tag/v0.0.6) 已发布，非草稿、非预发布。已实际下载三个公开安装包及 SHA256SUMS，哈希同时匹配校验文件和 GitHub digest；两个 ZIP 完整性、Windows AMD64 / PE32+ / GUI subsystem、macOS ARM64 Mach-O 与 Info.plist 双版本 0.0.6 均通过。未运行下载的发布二进制；本机原生 smoke 使用源码 Debug 构建，未在 Windows 上执行 DMG 挂载或 macOS 签名验证。完整目视 / 混合 DPI 矩阵仍不计为通过。

## 2026-10-30：v0.0.6 功能与性能回归

Windows 本机最终执行 54 项自动测试通过（18 GUI/颜色转换 + 29 core + 3 Windows 原生属性 + 4 updater），另 3 项系统测试默认 ignored。fmt、Clippy -D warnings、版本一致性校验通过。新增普通设置窗口 APPWINDOW / 非 TOOLWINDOW / 非 TOPMOST 原生属性回归。

修复设置窗口激活观察者重新置顶，以及所有窗口样式强制 TOOLWINDOW 的问题；设置创建 / 重开均为非置顶 APPWINDOW。移除贴图双击隐藏。文字输入使用 appearance(false) / bordered(false) 透明原位编辑，保留一层蓝色边框和回车 / Esc；修改旧文字时临时渲染不含旧文字的文档，取消恢复。标号显示下一序号，支持加减并自动递增，新增 6、7、调整到 3 后下一个为 4 的事件回归。长截图 / GIF 控制栏期间显示穿透区域边框，关闭会清理；选区工具栏改用统一右下角避让布局。

Windows 截图窗口按显示器复用，Root 替换释放旧文档；取消事件测试改为检查 Root 已更换。大图颜色转换最多使用 4 个后台线程，新增奇数尺寸 / 分块边界 / alpha / 源图不变回归。Debug 原生探测实际输出 SMOKE PASS：三轮完整采集 / 取消 / 拖尾可见，贴图位置及客户区尺寸、设置非置顶、透明度和穿透恢复、文档释放、控制栏生命周期通过。分段日志：采集约 280–463ms，颜色转换约 95–129ms，首次 Overlay 根节点创建 282ms，复用 0–1ms；完整采集 / 呈现 / 取消约 793–868ms，含人为呈现等待。不是受控性能对比或 Release 时延承诺。

## 2026-10-30：Windows 窗口交互回归修复（工作区）

设置窗口创建及重开均使用非置顶样式；拖尾在鼠标所在显示器检查并恢复 Z-order，覆盖设置 / 任务栏后抬高且不激活窗口。Windows 成功设置 WDA_EXCLUDEFROMCAPTURE 后，截图 / 录制时保持拖尾可见；系统拒绝排除时保留暂停回退，避免污染导出图片。贴图改用原生客户区拖动消息，窗口显示前移除 WS_CAPTION 等原生边框并精确定位，缩放同样使用精确尺寸。

本机 Windows workspace 51 项测试通过，另有 3 项系统测试保持 ignored；新增回归检查无原生边框的定位 / 缩放尺寸，以及截图排除成功时拖尾保持可见。fmt、Clippy（-D warnings）和 Debug 构建通过。原生 smoke 实际得到 SMOKE PASS：截图期间拖尾可见，设置窗口非置顶，贴图呈现后的原点 / 宽高与指定选区精确匹配，窗口客户区等于外部尺寸；其他透明度 / 穿透恢复 / 文档释放检查通过。

原生探测曾抓到首次激活重放 GPUI initial_placement 覆盖定位的问题；现改为在挂载图像前消费初始定位、隐藏窗口，再无边框定位和显示，复测通过。物理鼠标拖动手感、设置与其他应用切换、任务栏动态覆盖和混合 DPI 多屏的完整目视矩阵仍未计为已验收。本节是当前工作区验证，非既有 v0.0.5 发布包的结果。

## 2026-10-28：v0.0.5 发布复核

已推送 `v0.0.5` 注释标签，目标提交为 `075ce15ecc145127a8049f9b4096b47be5c0f838`。[流水线 40714940524](https://github.com/junyi-deep/simple-snip/actions/runs/40714940524) 的 Windows AMD64、macOS ARM64 和 Release job 全部成功；实际日志为 Windows 49 项、macOS 50 项测试通过，两平台各有 3 项系统测试默认 ignored。两个目标的 fmt / check / Clippy / Release / 打包 / 上传均通过。

[v0.0.5 Release](https://github.com/junyi-deep/simple-snip/releases/tag/v0.0.5) 已发布，非草稿、非预发布。已实际下载公开的三个安装包与 `SHA256SUMS`，每个安装包的 SHA-256 同时匹配校验文件和 GitHub 资产 digest；两个 ZIP 完整性、Windows AMD64 / PE32+ / GUI subsystem、macOS ARM64 Mach-O 与 Info.plist 双版本 `0.0.5` 均通过。未执行下载的二进制；本机 Windows 原生探测使用本地构建，未在 Windows 上声称执行 DMG 挂载 / macOS 签名验证。

## 2026-10-28：Windows 拖尾、贴图窗口与响应优化

Windows 原生客户区坐标转换新增隐藏窗口回归，覆盖负坐标和 100% / 125% / 150% / 200% 比例；GUI 回归覆盖截图暂停时清空轨迹、恢复时不连接旧轨迹。Windows workspace 共 49 项自动测试通过，3 项系统测试默认 ignored，未计为通过。

本机实际执行 `--smoke-test` 并得到 SMOKE PASS：三轮完整桌面采集 / Overlay 呈现 / 取消 / 拖尾恢复，检查拖尾窗口保持可见、置顶和穿透；通过实际 Pin 事件创建并呈现合成图片，检查系统按钮标志；三轮贴图透明度、穿透 / 恢复、设置重开、文档释放和采集控制栏生命周期通过。测试模式使用独立实例锁和默认配置，不注册全局热键，可与已运行的用户实例并存。探测为属性和生命周期检查，不是物理鼠标动态目视验收。

截图和剪贴板贴图的 RGBA/BGRA 转换移到后台，Windows 吸附改为只枚举矩形，关闭拖尾时省略截图前等待、开启时等待从 70ms 调整为 35ms。Debug 探测中的完整采集 / 呈现 / 取消周期约 1.2–1.3 秒，包含人为呈现等待和窗口创建；不能作为 Release 性能基准。真实混合 DPI 多屏、热插拔和性能基准仍待验收，本次未执行 macOS 桌面回归。

## 2026-10-27：v0.0.4 发布复核

v0.0.4 标签为 a91da91f502e99a73765f3ea5785649831bb201c。[流水线 40528736685](https://github.com/junyi-deep/simple-snip/actions/runs/40528736685) 原生 Windows AMD64、macOS ARM64 与自动 Release job 全部成功，实际日志为 macOS 15 + 29 + 1 + 4 = 49 项、Windows 14 + 29 + 0 + 4 = 47 项，均另有 3 项系统桌面测试 ignored。fmt / check / Clippy `-D warnings` / Release / 打包与资产上传全部成功。

[Release](https://github.com/junyi-deep/simple-snip/releases/tag/v0.0.4) 于北京时间 2026-10-27 23:18:23 发布，非草稿、非预发布。已实际下载公开的 macOS ARM64 DMG / ZIP、Windows AMD64 ZIP 与 SHA256SUMS，全部哈希同时匹配校验文件和 GitHub 资产 digest；两个 ZIP 完整性、Windows AMD64 / PE32+ / GUI subsystem、macOS ARM64 Mach-O / Info.plist 双版本 0.0.4 和 DMG `hdiutil verify` 均通过。没有执行下载的发布二进制；下面的桌面验收使用本地修复测试包，签名 / 版本身份可能不同。

## 2026-10-27：v0.0.4 修复与桌面补验

用户解锁后继续桌面验证，并要求截图固定不改变位置和尺寸。实际定位到截图导出事件只传图像、PinView 总是居中并适配至 680×500 的问题；改为传递可选桌面逻辑 Bounds，截图使用当前选区，剪贴板 / 历史仍走自动放置。

`cargo test --locked --workspace` 49 项通过（15 GUI、29 core、1 原生内存像素、4 updater），另 3 项桌面测试 ignored。新增测试覆盖负原点显示器、Retina 物理 / 逻辑比例、调整后的选区及超过旧适配上限的内容尺寸，验证阴影留白在选区外侧。workspace Clippy `-D warnings` 和 ARM64 Release 构建通过。

已实际打开现有 v0.0.3 的截图 Overlay 与设置页；900×660 设置窗口的长截图说明完整换行。最初桌面工具对 Overlay 拖拽返回 windowNotFoundAtPosition，且选中了偏好设置或透明拖尾窗口。用户协助打开控制栏后，临时关闭拖尾、隐藏设置，并在新进程同步 AX 目标，后续实际完成如下补验。

- 修复版 `dist/placement-preview/Simple Snip.app`：在桌面物理坐标 (1000,500) 至 (1800,1100) 框选 800×600，实际点击「贴到桌面」。原生窗口为 x=488、top=238、424×324 逻辑像素，去掉外侧 12px 留白后内容正好为 (500,250)、400×300；目视同一内容和蓝色选中框，随后 Esc 正常关闭。截图权限实际通过，没有修改 TCC。
- 原生 smoke 新增两轮贴图目标 Bounds 检查，等待异步移动后读取实际 NSWindow frame；位置 / 尺寸断言通过，窗口复用 / 资源释放和原有控制栏断言仍通过。该属性检查与上述真实截图固定链路分别记录。
- 用户协助打开的 GIF 选区为 1728×894：实际点击开始、暂停、继续、停止保存和系统预览，控制栏持续可操作，界面显示 8.8 秒、保存成功。生成本地 `Snip_20261027_225126_588.gif`，ffprobe 为 1280×663、58 帧、8.72 秒，ffmpeg 全帧解码无错误；系统预览实际打开且可查看多帧。没有据此宣称 15 FPS 达标，也未将本地屏幕内容提交或上传。
- 上述 GIF 控制栏位于选区外侧；后续另行完成内侧排除测试。初始长截图尝试读到前台 Codex，不能代替稳定页面验证；用户把离线网格页切到真实前台后才执行下面的拼接验收。

用户随后把离线网格页实际切到前台。长截图已补验：框选 (500,400) 至 (1700,1300) 的 1200×900 物理像素区域，控制栏显示首帧 1 段；向下滚动后为 1200×1232 / 2 段，向上回滚不重复增大；通过浏览器水平滚动条向右移动后为 1593×1232 / 3 段，向左回滚仍保持尺寸和段数。暂停 / 继续检测可用，实际点击「完成 / 编辑」进入原位标注并用 Command+S 导出 PNG。PNG 实测 1593×1232 RGBA，网格行列连续；未访问的 393×332 右下区域恰为 130476 个透明像素，其余像素不透明。混合方向缺口策略符合已记录限制。

自动滚动实测被 macOS 辅助功能权限拦截，界面明确提示系统设置路径及手动滚动替代方式，已有 3 段结果保留并可正常完成导出。没有更改系统权限，自动输入滚动成功路径仍未验收。

用户实际将设置窗口缩至最小：原生 frame 为 760×572，content 为 760×540。目视检查长截图、GIF、关于 / 更新与权限三页，说明完整换行，FPS 按钮、输入框及保存栏不裁切，内容仍可滚动。

另以 A 选择完整 2880×1800 显示器录制 GIF，右下控制栏位于采集区域内。录制过程中控制栏实际可见可操作，保存的 `Snip_20261027_230834_858.gif` 为 1280×800、48 帧、14.26 秒；ffmpeg 完整解码通过，提取首帧目视确认右下控制栏未进入画面。此前一次全屏录制误点取消，实际验证取消后未生成最终 GIF，随后重新开始完成保存；没有把被取消的录制当作保存通过。这里只确认本机的控制栏排除，不推断 Windows 或多显示器行为。

用户新增默认开启拖尾要求，TrailConfig 默认改为 true；现有默认配置测试同时确认开启且仍只有 F1/F3，原子保存测试补验用户主动关闭后重载仍为 false。本机 49 项测试、Clippy、ARM64 Release 再次通过。测试临时关闭的拖尾已通过设置开关恢复为 on，配置已持久化；本轮测试页已关闭，未上传屏幕图像或 GIF。

修复提交 7fd6a9d 的[双平台预检 40523548563](https://github.com/junyi-deep/simple-snip/actions/runs/40523548563) 完整成功，两个目标均完成 fmt / check / Clippy / tests / Release / 打包，Release job 因手动预检而跳过。后续原生几何探测补充不改变截图固定的运行逻辑。

## 2026-10-27：v0.0.3 标签发布与制品复核

用户要求先发布、后补桌面验证。v0.0.3 标签指向 6b4ef06ff5a6d4a2d61b9b108781ed30829f8c8e；[标签流水线 40449003057](https://github.com/junyi-deep/simple-snip/actions/runs/40449003057) 的两个原生平台和 Release job 全部成功，均完成 fmt / check / Clippy / tests / Release / 打包。公开 [Release](https://github.com/junyi-deep/simple-snip/releases/tag/v0.0.3) 于 04:23:33 UTC 发布，非草稿，GitHub latest API 已返回 v0.0.3。

实际下载公开资产到本机临时目录后验证：

- macOS ARM64 DMG、ZIP 与 Windows AMD64 ZIP 的 SHA256 均匹配 SHA256SUMS 和 GitHub 返回的资产 digest。
- 两个 ZIP 的完整性检查通过；Windows 可执行文件为 AMD64 / PE32+ / GUI subsystem；macOS Info.plist 为 0.0.3，主程序为原生 ARM64 Mach-O。
- `hdiutil verify` 确认下载的 DMG 校验有效。没有运行下载的二进制，也没有将包结构检查当成桌面交互验收。

macOS 仍为 ad-hoc，未完成 Developer ID 签名 / 公证。新图标外观、长截图 / GIF 控制栏的实际交互和采集排除、最小设置窗口目视继续待验收。下面发布前记录保留为历史，不再阻止本次发布。

## 2026-10-27：v0.0.3 发布前检查

发布安排已按用户最新要求调整为先发布、后补桌面验证。下列待验收项目仍保持未验证状态；发布不代表这些项目已通过。

用户已确认新贴图在其他应用与贴图间切换后能正常选中并关闭。此前修复的双平台工作流 [40355265508](https://github.com/junyi-deep/simple-snip/actions/runs/40355265508) 已成功完成完整编译、Clippy、测试和打包；那次运行对应 4652e57，不能代替本次新增功能的 CI。

本次代码的本机结果：fmt / Clippy `-D warnings` 通过，47 项自动测试通过（13 GUI / macOS 键映射、29 core、1 CoreGraphics 像素转换、4 updater），3 项 native 测试仍 ignored；Windows 平台模块 MSVC target 类型检查通过。新增四方向 / 回滚 / 换轴透明区域、周期性纹理拒绝、失败 / 内存上限保留已有结果测试，以及控制栏右侧 / 底部避让、窄屏几何测试。CoreGraphics 纯内存原生转换实际执行，确认 RGBA 通道和行序。ARM64 Release 与 ad-hoc 打包已成功，后续窗口生命周期变动仍需最终重建。

最终本机重建与 ad-hoc 签名验证已成功。原生 smoke 实际通过，新增控制栏的置顶 / 可交互属性与关闭后清除活动会话断言，未出现 RefCell / panic / ERROR。DMG 以只读、不打开 Finder 的方式挂载，确认根目录为完整 Simple Snip.app 后卸载。以上是窗口属性与包结构检查，不代表锁屏期间完成了视觉或视频采集。

预检工作流 [40427251004](https://github.com/junyi-deep/simple-snip/actions/runs/40427251004) 对 a0ed074 的两个目标均完成完整编译、Clippy、测试、Release 与打包，Release job 因不是标签而跳过。随后补充的自动滚动重置、回访时不误判到底、完成等待当前帧、内存预留与特效协作改动已再次通过本机 47 项测试和 Clippy；最终标签流水线仍需在桌面验收后运行。

最终源码 893d573 的预检工作流 [40429397908](https://github.com/junyi-deep/simple-snip/actions/runs/40429397908) 两个平台全部成功。实际日志为 macOS 13 + 29 + 1 + 4 = 47 项，Windows 12 + 29 + 0 + 4 = 45 项；均另有 3 项 native 桌面测试 ignored。完整 check / Clippy / Release / 包生成及上传成功，Release job 仍按条件跳过。再次调用桌面工具仍明确返回 Mac 锁屏，因此尚未创建 v0.0.3 标签或 Release；新控制栏的实际采集 / 排除和最小设置窗口目视仍待解锁。

Mac 再次锁屏，已请求用户解锁。新图标的菜单栏外观、长截图 / GIF 的控制栏点击及采集排除、设置说明在最小窗口的目视尚未通过。准备了完全离线的 `tests/fixtures/scroll-grid.html` 双轴滚动页；浏览器插件不可连接本机 Chrome，IAB 无法连接本机 localhost，拟在解锁后用原生浏览器操作。不得将这些尝试当成已完成桌面验收。

## 2026-10-27：贴图选中与关闭回归（主分支，尚未发布）

用户已实际确认 v0.0.2 中「有贴图时菜单栏打开偏好设置」和 F1 截图正常；这两项不再标为待反馈。Shift+Esc 的外部冲突来源未确认，不增加全局拦截或绑定。

- 修复贴图点击时只设置画布焦点的问题：显式激活应用 / 窗口，监听激活恢复浏览焦点并更新选中外框。默认未选中时不画边框，选中显示配置的蓝边，编辑工具条聚焦时保留所属贴图高亮。
- GPUI 输入测试实际执行：从第二张贴图切到第一张、判断第一张选中 / 第二张失焦、Esc 事件只关闭第一张、释放文档实体且保留第二张；编辑画布与独立工具条的 Command+W / Ctrl+W 均分发到所属贴图。
- `cargo fmt --all -- --check`、workspace Clippy `-D warnings` 通过；workspace 共 42 项通过（11 GUI / macOS 键映射、27 core、4 updater）；3 项原生桌面测试仍 ignored。ARM64 Release 构建成功，原生 smoke 再次通过。
- 独立本地测试包 `dist/pin-focus-preview/Simple Snip.app`：目视选中蓝边；右键菜单实际出现「关闭贴图」并成功关闭；点击聚焦后分别以 Esc、Command+W 实际关闭。跨应用真实失焦的最终目视仍需人工确认，定向窗口事件不能证明系统焦点切换。Windows Ctrl+W 的真实桌面行为未验收。
- 重启前通过原应用的保存操作保留了两张测试贴图，位于本机 Pictures/Simple Snip；未提交图像或屏幕内容。v0.0.2 应用包、标签与发布资产均未覆盖。

日志：`/tmp/simple-snip-pin-focus-{tests,workspace,clippy,build,smoke,ui}.log`。本地包是未发布、ad-hoc 测试版，不代表新的正式 Release。

## 2026-10-26：v0.0.2 解锁后桌面补验

使用现有 `dist/Simple Snip.app`（0.0.2）测试，未重建或重新签名。

- 实际捕获到系统拒绝录屏后的原生提示。系统设置的 Simple Snip 开关为 on，用户确认移除旧条目并重新添加当前应用；随后重启测试。最终调试日志为 `screen capture permission: legacy preflight granted`，并实际展示冻结桌面 Overlay。不能仅凭开关 on 推断正在运行的应用已获准，也未通过日志确定先前拒绝的全部系统原因。
- 拖动选区为 990×500 像素，绘制矩形后拖动右下手柄改为 1190×800，再改为 1240×1128；尺寸提示随之变化，既有矩形保留。
- 工具条在有空间时紧贴图片下方右侧；选区接近屏幕底部后，工具条实际转到图片底边内侧，右边沿仍对齐。
- 点击「贴到桌面」实际生成独立贴图。另从本地原创图标测试文件创建贴图，细蓝边目视正常，滚轮缩放有效。
- 自动化的定向 F1 输入未产生全局截图，不能替代物理 F1 / Fn 验收。后续人工操作期间，日志于本地 23:42:04 实际收到 `global hotkey received id=160`，随后屏幕授权通过并于 23:42:08 生成第二张贴图，证实全局事件已到达采集链路。具体物理组合键以及菜单栏重开设置的可见性仍等待人工反馈；原生可见性探测结果另见既有记录。

原始后端日志留在本机 `/tmp/simple-snip-002-unlocked.log`；不提交桌面截图和用户屏幕内容。此轮仅补交互验证记录，没有修改发布二进制。

日期：2026-10-25。设备为 Apple Silicon macOS 27.0.1，Rust 1.99.0 / Cargo 1.99.0，Xcode 27.0。以下区分模型测试、原生 API、真实桌面交互和未验证项目。

## 本机执行

| 检查 | 实际结果 |
|---|---|
| `cargo fmt --all -- --check` | 通过 |
| `cargo check --workspace` | 通过 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 通过 |
| `cargo test --workspace` | 24 个核心测试 + 7 个 GUI 状态 / 输入测试通过；3 个依赖系统桌面的测试默认 ignored，未计为通过 |
| `MACOSX_DEPLOYMENT_TARGET=15.0 cargo build --locked --release --target aarch64-apple-darwin` | 通过 |
| `cargo check -p snip-platform --target x86_64-pc-windows-msvc` | 通过，只验证平台模块类型检查 |
| `cargo clippy -p snip-platform --all-targets --target x86_64-pc-windows-msvc -- -D warnings` | 通过，只验证平台模块 |
| 完整 Windows GUI 交叉 `cargo check --target x86_64-pc-windows-msvc --workspace` | 失败于 GPUI 资源编译：`NotAttempted("llvm-rc")`，没有 Windows SDK 原生链接 / 运行验收 |
| `cargo tree -i gpui-pre --depth 2` | Kit / tray 共用 gpui-pre 0.3.9，无第二套 GPUI |

第三方 `block 0.1.6` 存在 future-incompatibility 提示，未冒充为本项目 Clippy 警告，也未修改上游源码规避检查。

## 原生测试（实际另行显式执行）

`cargo test -p snip-platform --test native -- --ignored --nocapture` 曾实际执行：

- CoreGraphics 连续三次抓取成功：2880×1800 物理像素，对应 1440×900 逻辑坐标。
- Apple Vision 对程序生成的本地中英文测试图识别为 `Offline 2026 测试文字`，文本和非空位置数据断言通过。测试不使用用户识别文本。

新增原生区域回归单独执行：

```sh
cargo test -p snip-platform --test native native_region_retina_odd_pixel_bounds -- --ignored --nocapture
```

通过：Retina 下 x=13 / y=17、257×129 奇数像素区域，输出尺寸精确为 257×129。

原生窗口探测程序 `cargo run -- --smoke-test` 已运行并输出 SMOKE PASS：托盘创建、设置窗口创建、无边框透明置顶、50% 透明度、穿透 / 恢复、隐藏 / 显示；新版探测额外执行三轮贴图与截图窗口复用，断言 macOS 原生句柄相同、关闭贴图的 WeakEntity 失效。探测确实输出 SMOKE PASS。旧版同一事件循环开关曾有 4 条 GPUI `RefCell already borrowed` 日志；主队列异步移动后的最新探测没有该日志，见 verification/macos-window-pool-smoke.txt。此探测**不代表整个产品验收通过**。

## 核心测试覆盖

反向框选与裁剪、负坐标混合 DPI 正反映射、旋转 / 翻转坐标、Z-order 窗口吸附、标注源像素不变、撤销重做、像素滤镜边界、OCR 跨行反向选择、原子配置保存与损坏恢复、默认仅 F1/F3、配置冲突 / 资源限制、重叠拼接与去重、失败保留、GIF 时间戳、真实 GIF 编码 / 解码、重复帧时长、历史保留不删除导出文件、工具栏下方 / 内侧定位、负坐标屏幕小图定位、拖尾缓存上限与静止自然停止。

## 实际桌面观察

使用原生桌面自动化实际打开 `.app`：设置窗口和中文内容可显示；未经授权时截图被阻止并给出系统设置说明。用户随后手动授权屏幕录制。

旧交互版本中实际观察到：冻结屏幕 / 遮罩 / 像素放大镜、框选后进入图像视图、剪贴板生成独立贴图、旋转、滚轮缩放与空格切换编辑。其间实际出现一次 AppKit Touch Bar KVO 崩溃，已记录并加入公开 API 缓解措施；之后一次截图到编辑的短时复测成功，不能推断长期修复。

用户随后要求取消独立编辑框，改为截图 / 贴图原位标注和右下浮动工具条。用户解锁后真实执行：

- 640×400 合成剪贴板图创建独立贴图；空格原位编辑，Tab 聚焦工具浮窗，选择矩形后回到原图绘制。
- 目视确认矩形出现；Command+Z 撤销消失、Command+Shift+Z 重做恢复；空格完成保留标注，再次编辑、按钮取消恢复原贴图。
- 截图选区内绘制箭头；确认工具条右对齐紧贴下方。
- 底部选区暴露原点未更新导致工具条出屏，修复为显式逻辑 Bounds + 延迟布局同步；复测靠底边选区，工具条实际位于图片下边框内侧，展开颜色 / 线宽后仍可见。
- 复制带箭头的截图，Overlay 退出；从“剪贴板贴图”入口新建，箭头保留；原位编辑 Tab → Esc 后回到原贴图，第二次 Esc 关闭，进程继续运行。
- 取消工具窗、复制退出 Overlay 都曾复现 KVO 崩溃；改为空原生窗口池后，上述结束链路短时通过。未声称长期根治。

全局 F1/F3 注册成功；自动化定向 F1 未观察到触发，物理按键 / Fn 仍需人工确认，实际链路使用应用入口。macOS 27 的全屏 Overlay 约 30 逻辑像素白带，已定位为 titled 窗口的系统约束；全屏 Overlay 的 borderless + 异步重新定位复测中白带消失。未完成全部工具组合、深色主题、小图、多屏与 Windows 回归。代码复核发现的滚动取消、OCR 选区越界、剪贴板错误反馈、工具控件可访问性四项问题已修正，并仅在源码范围复核通过。

## 可复现人工验收

1. 在已解锁桌面启动应用；检查菜单栏 / 托盘，关闭偏好设置后进程继续运行。
2. 按 F1（macOS 必要时 Fn/Globe）；拖选图像，检查冻结背景、遮罩、放大镜和像素信息。Esc 取消并重复 10 次。检查按键确实触发本应用而非系统功能。
3. 再次框选，直接在同一截图画面选择矩形 / 箭头等工具，绘制、撤销、重做。工具栏贴近选区右下方；拖到屏幕底部的选区应将工具条放在下边框内侧。
4. 复制图片，按 F3，确认新建的是独立置顶贴图；创建 3 张，分别缩放、旋转、翻转和关闭，检查资源释放。
5. 贴图按空格，确认图片没有迁移到新编辑窗口，只有工具浮条。绘制文字 / 模糊 / 马赛克，完成后再次进入编辑，原标注应可选择修改。测试小图、跨屏、边缘位置与透明背景。
6. 设置贴图半透明，T 启用穿透，检查下层应用能点击；从托盘恢复交互，隐藏 / 显示全部贴图。检查多次切换、失焦和 Spaces。
7. 在图上 OCR，拖选跨行文字复制，验证缩放 / 旋转 / 镜像后的框。重新识别与修正旧选区应无崩溃。无语言包时应清晰报错。
8. 对稳定文档长截图：手动逐帧、监测手动滚动、自动滚动 / 暂停 / 取消；导出已有结果。固定页头避开选区。取消后不得继续注入滚动。
9. 选择 GIF 区域，启动后控制栏隐藏；从托盘暂停、继续、停止，验证文件循环 / 延迟、大小、空录制、磁盘写失败与取消清理。
10. 开启拖尾并移动 / 静止，检查穿透、淡出；截图时隐藏。退出后窗口和任务不残留。
11. 两系统分别执行混合 DPI / Retina、多显示器负原点、热插拔、睡眠、权限撤销、全屏应用、剪贴板空 / 异常文件、保存失败和热键占用回归。Windows 必须在原生 Windows 10/11 AMD64 桌面运行，不能用交叉检查替代。

## 本地测试制品

已实际生成 `.app`、便携 ZIP 与 DMG；`file` 确认 ARM64，`vtool` 确认 minOS 15.0，`plutil -lint` 与 ad-hoc `codesign --verify --deep --strict` 通过。DMG 已实际执行校验。制品标注 local-test，不含正式 Developer ID / 公证声明。最新源码的 Release 窗口属性探测也实际再次输出 SMOKE PASS；这仍不替代完整产品和双平台验收。

## 后续回归（2026-10-25 晚）

- 新增并实际通过 2 项 headless GPUI 状态测试：在绝对位置 (450,650)、显示尺寸 620×215 的真实嵌入布局中映射到 1240×430 原图；切换 OCR / 标注取消旧 OCR，但保持导出会话有效，关闭窗口后使导出会话失效。
- 使用与 Kit 相同的 `gpui-pre =0.3.9` 的 dev-only `test-support`，未引入第二套 GPUI。尝试 Kit 的 `test-support` 聚合 feature 时 Cargo 解析到可选 gpui-fast / cocoa 版本冲突，改用当前后端的测试支持，未为测试降级生产依赖。
- 桌面实际验证修正后的全屏覆盖、矩形 / 箭头、带标注复制并创建贴图；复制不再停留在“正在合成”。颜色控件改为真实色块，白色也有边界。
- 后续贴图工具浮窗回归遇到外部输入与焦点变化，停止测试实例。为限制风险，实际 borderless override 最终仅用于全屏 Overlay，贴图 / 工具浮窗回归 GPUI 原有行为；不声称完成全部交互矩阵。

## 0.1.1 权限 / 标注 / 拖尾反馈回归

实际执行 fmt、workspace check、Clippy（-D warnings）、workspace tests：24 个核心 + 7 个 GUI 测试通过，3 个原生桌面测试仍为默认 ignored，本批不将它们计为通过。新增测试覆盖箭头轮廓 / 三种样式 / 零长度、标号导出与命中、选中滚轮合并撤销、图片坐标文本输入提交和修改、挂载后真实键盘输入、Kit Root 透明覆盖、同一窗口事件内取消以及贝塞尔共享切线。曾发现文字初次点击不聚焦、取消时同窗口重入两项问题，修复后测试和桌面回归通过。Clippy 曾报告新代码 collapsible_if，已修正后再次通过，无压制警告。

本机 `.app` 的实际观察：

- 原生权限消息框通过 `--permission-dialog-test` 注入拒绝事件显示；点击「打开系统设置」到正确录屏隐私页面，Simple Snip 开关为 on。未修改 / 撤销用户权限，不将事件注入称为真实 OS 拒绝测试。
- 新 debug 和 Release 包均成功进入完整截图 Overlay；Release 调试日志明确为 legacy preflight granted，因此本机成功采集不能证明 SCK fallback 路径已实测。
- 连续标号 1/2、头宽尾细红箭头、选择框与滚轮调粗细、中文原位文字实际合成到独立贴图。随后下一帧焦点修复版本中，点击图片即输入「焦点测试成功」，回车提交显示，无需第二次点输入框。
- Release 中点击取消标注后，Overlay 确实退出，回到偏好设置。原生窗口复用 / 资源释放 smoke 再次输出 SMOKE PASS。
- 用户实际移动物理鼠标，明确回复「拖尾正常」，确认全屏透明显示。用户另外反馈明显采样圆点与淡出过长；移除重复端点圆形并将默认 / 本机临时设置改为 300ms。最后这两项动态效果需物理鼠标复查。
- CUA 仅能抓取单个应用窗口，并将透明截图转为无 alpha 的 JPEG；空白特效窗口显示白底不能据此断言桌面合成白屏。定向事件不会可靠移动全局鼠标，动态拖尾由用户观察区分。

第三方许可证通知按 macOS 目标重新生成，共 515 个解析包。没有有效代码签名身份；依然是 ad-hoc 本地测试包，正式签名 / 公证未完成。Windows 平台库 check 通过，完整 GUI 和真实交互仍未验收。

新增人工步骤：无权限时截图应显示系统消息框，取消后可继续操作；打开设置按钮必须到录屏页面；本地包升级后检查当前应用身份。文字工具点击图片直接输入并回车、Esc 取消新输入、点击旧文字修改；连续编号、三种箭头，选中后滚轮 / 撤销。马赛克 / 模糊 / 橡皮的圆形范围应随粗细变化且不导出。拖尾开启后在其他应用移动鼠标，应无白底、无采样亮点，停止后约 300ms 淡出；截图时拖尾自动隐藏。

最终 0.1.1 ARM64 Release 再次构建通过；`.app` 的严格 ad-hoc 签名、Info.plist 和 DMG 校验通过。当前制品 `SimpleSnip_0.1.1_macos-arm64_local-test.zip` / `.dmg`，校验和在 `dist/SHA256SUMS`。最终原生拖尾属性日志回读为 opaque=false、background_alpha=0.0001、click_through=true；Kit Root 背景另有自动测试。各项日志见 `verification/*0.1.1*`。

## 0.0.1 发布准备

实际运行新增 4 项 updater 测试，涵盖 SemVer 新旧 / 预发布过滤、默认系统 / 直连 / 自定义代理构造、真实 loopback HTTP CONNECT 和 Proxy-Authorization（虚构测试凭据、不发往源站）、校验清单 / 平台资产 / 初始下载地址限制。workspace 总计 35 项通过。Clippy -D warnings 通过。连续带几何测试验证点上限、端点、单位法线和时间单调；新增字段兼容既有配置。

原始机器日志不提交到公开仓库，仅保留本地；此文档提供可复现步骤。正式签名与系统全交互矩阵仍不宣称完成。版本检查只有用户主动触发才联网，代理密码不写配置。

本机 0.0.1 `.app` 实际打开更新页面，系统代理检查返回当前无新版本；HTTP 模式显示可选用户名和 secure text field，空代理地址点击检查显示格式错误；恢复系统代理后可重新检查。35 项测试通过，macOS ARM64 Release 构建通过。连续渐变仍需用户物理鼠标目视确认。

## 0.0.2 实际回归（2026-10-26）

40 项本机测试通过（macOS 条件键映射测试 1 项，Windows 对应不执行；其余平台无关 39 项）；fmt / workspace check / Clippy 通过。新增选区反向边界 / 最小 1px、保留撤销坐标、旧配置默认蓝边 / 错误颜色和宽度验证、真实 GPUI 鼠标按下 / 移动 / 松开拖动手柄和 Shift+Right 调宽。Native smoke 实际执行三次「有置顶贴图 → 隐藏设置 → 重开设置」，断言设置窗口可见，其他透明 / 穿透 / 窗口复用断言通过。热键成功注册，但物理 F1 / Fn 仍待解锁桌面人工验证。

首次公开 CI：macOS ARM64 和 Windows AMD64 均完成 check / Clippy / test / Release；Windows 许可证输出 cp1252 错误已修复为 UTF-8，后续 v0.0.1 标签流水线成功发布。编译运行测试和实际桌面交互仍分开记录。

人工补充：创建贴图并关闭设置，从托盘重新打开，确认设置位于贴图前方；切到其他应用按真实 F1 / 必要时 Fn+F1，检查日志 global hotkey received 和 Overlay。配置不同颜色 / 粗细 / 阴影保存，现有贴图立即变化，复制内容不含外框。截图绘制后拖动角和边改变宽高，确认标注保持位置、撤销正常，工具条末尾紧靠图片右边。

0.0.2 最终发布确认：GitHub Actions 40251248659 的 macOS ARM64、Windows AMD64 和 Release job 全部成功。远程日志实际为 macOS 9 GUI/键映射 + 27 core + 4 updater = 40；Windows 8 GUI + 27 core + 4 updater = 39，均 0 失败；3 项依赖桌面的 native 测试仍 ignored。三份制品的 GitHub digest 与 SHA256SUMS 一致。实际下载 Windows ZIP 并校验哈希，读取 PE 确认为 AMD64 / GUI subsystem；依赖 VCRUNTIME140.dll，运行库要求已补充到文档和发布说明。更新模块实际读取最新 v0.0.2、下载 DMG 并通过 SHA256。最终本地 `.app` 严格签名检查、Info.plist、DMG 校验及原生 smoke 均通过。桌面仍锁屏，未将 F1/Fn 真实输入和最终目视操作标记通过。


## 0.0.7 Issue #1 回归（2026-10-30）

Windows 本机实际执行 fmt / workspace check / Clippy（-D warnings）/ workspace test / Debug build。62 项常规自动测试通过：22 GUI / 像素转换、30 core、4 Windows、6 updater。新增覆盖形状和曲线导出、折线 Enter 收尾、按下即涂抹及整笔撤销、字体像素调整、实际光标行高、OCR 字符 / 跨行选择及 Ctrl+C / 只读保护、更新归档的单引号路径和多程序拒绝。安装准备阶段断言原可执行文件不变。

另外显式运行 3 项默认 ignored 的原生测试，全部通过。首次 OCR 实测识别为 `Offline 2026 测 试 文 字`，发现 Windows 引擎字间空格问题；修复后输出 `Offline 2026 测试文字` 并通过原有断言，没有放宽测试。新单测确认拉丁单词和双空格 / 制表符保持不变。

原生 `--smoke-test` 输出 SMOKE PASS，验证三次实际截图 / 取消和拖尾可见、贴图物理边界和无系统按钮、设置窗口非置顶、复用句柄 / 释放文档和采集工具栏生命周期。Debug 探测：首轮 Overlay 根节点创建 259ms，复用 0–1ms；截图 / 取消含采集、纹理准备、100ms 展示等待等总用时 817 / 603 / 666ms，不视为 Release 基准。普通应用启动还验证了滚轮监听和热键注册无初始化错误；没有据此声称范围外滚轮已完成物理交互验收。

Windows UI 自动化因无法确认浏览器 URL 而停止。自动审批阻止了在临时目录执行安装替换 / 回滚的端到端测试；只完成格式检查、下载 / 哈希、归档准备及不提前覆盖原程序的测试。未执行用户实际安装目录的升级。多屏、真实拖动与动态拖尾、完整编辑组合和自动升级后重启仍需后续实机复查。

复现操作：F1 框选，首个模式下拉或 L / G 切换；检查区域边框和右下控制栏，输入 FPS / 毫秒，数字键操作且编辑数值时不误触动作。贴图选中后将鼠标移出，滚轮缩放、Ctrl+滚轮透明度；点击其他应用后应释放全局滚轮。形状子选项、折线点击节点 / Enter、实时马赛克 / 一次撤销、数值框 / 加减 / 滚轮、OCR 字符选择 / Ctrl+C、系统另存为和目录记忆都应在解锁桌面进一步交互复查。旧版先手动安装 0.0.7，此后检查到新版本才能使用升级并重启。

0.0.7 最终发布确认：[GitHub Actions 41066825747](https://github.com/junyi-deep/simple-snip/actions/runs/41066825747) 的 macOS、Windows 和 Release 任务全部成功，标签对应提交 `41dffc0`。远程日志实际为 Windows 22 GUI + 30 core + 4 platform + 6 updater = 62，macOS 23 GUI / 键映射 + 30 core + 1 platform + 5 updater = 59，均 0 失败；CI 的 3 项桌面测试仍 ignored，本机另外显式执行通过。实际下载公开 Release 的三份安装包和 SHA256SUMS，所有文件的尺寸、SHA256 清单与 GitHub asset digest 一致；ZIP CRC 检查、Windows AMD64 / PE32+ / GUI subsystem、macOS ARM64 和 Info.plist 两处 0.0.7 版本通过。下载的程序未执行。PowerShell 安装准备及替换脚本另经只读 AST 语法检查通过，仍不等同于完整安装重启验收。


## 0.0.9 编辑交互与发布验证（2026-10-31）

本地 fmt / Clippy（-D warnings）/ workspace tests 通过。Windows 71 项：29 GUI / 路由 / 纹理、32 core、4 platform、6 updater。新增测试覆盖 F3 优先取得当前截图编辑器而非剪贴板、toast 自动到期与禁用、消息不改变工具栏高度、OCR 原图状态、七种新箭头导出 / 空心保留背景、切换工具不覆盖保存的箭头粗细，以及箭头 / 提示偏好的文件恢复。toast 使用 GPUI 时钟测试到期，测试不依赖实际等待。F3 测试验证命令目标路由，不能当作物理全局按键或真实桌面导出验收。

[GitHub Actions 41209833257](https://github.com/junyi-deep/simple-snip/actions/runs/41209833257) 的 macOS、Windows、Release 任务全部成功；标签 `v0.0.9` 对应 `8ea2437`。远程日志确认 Windows 71、macOS 68（30 GUI / 键映射 + 32 core + 1 platform + 5 updater）通过、0 失败；3 项桌面原生测试仍 ignored，本批不计为通过。实际下载 Windows ZIP、macOS ZIP / DMG 和 SHA256SUMS，文件尺寸、清单 SHA256 与 GitHub digest 全部一致；ZIP CRC、Windows AMD64 / PE32+ / GUI、macOS ARM64 和 Info.plist 双版本 0.0.9 检查通过。下载程序未执行。完整桌面目视、多屏及复杂 OCR 字符边界仍需更多实机复查。

复查步骤：F1 框选后 F3 固定当前选区（包括标注，保留位置）；未截图时 F3 仍读剪贴板。开启 OCR 后应保留原图颜色和文字显示，在识别文字上拖选、Ctrl/Cmd+C 复制、Ctrl/Cmd+A 全选。图片复制后保留编辑画面，以显示 toast 并继续 F3 贴图；Esc 取消。提示贴近图片上沿内侧，默认 2 秒消失，「提示」菜单可关闭或设置 1/2/3/5 秒，退出后仍记住。选择七种箭头头形并导出，检查空心内图像不被涂白；修改粗细后切换工具、选旧箭头改颜色、重进编辑和重启，粗细不应被无关属性覆盖。


## 0.0.10 栈溢出定位与组件回归（2026-10-31）

实际检查两份用户本机 Windows 崩溃转储和 Application 事件：23:00 前的两次 Debug simple-snip.exe 回调异常为 0xc000041d，故障偏移 0x2a4c5c7，经原构建 PDB / llvm-symbolizer 定位到 `_alloca_probe`；故障线程栈转储约 1,014,832 字节，返回地址包含 `DropdownMenu::dropdown_menu` 和 `EditorView::toolbar`。没有上传原始转储，也没有将其中的用户数据写入仓库。结论是 Debug 工具栏构建的栈压力耗尽 Windows 默认 1MB 主线程栈，不能仅用此前 headless 测试未崩溃认定桌面正确。

修复采用三个下拉组件独立构建并擦除中间类型、应用开发代码 opt-level=1，以及 Windows PE 8MB 栈保留。PE 实测 reserve=8388608。渲染快照移除无关撤销历史，BGRA 准备移到后台；画笔 / 曲线增加采样距离和点数上限。Rust panic 写入用户配置目录 panic.log；原生异常仍依赖系统转储。

本机 fmt / Clippy（-D warnings）/ cargo build / workspace tests 通过，共 75 项：32 GUI / 键映射 / 热键、33 core、4 platform、6 updater。新增实际 RegisterHotKey 冲突持有 / 释放 / 再注册测试，确认另一正常组合键持续注册；ColorPicker 颜色变更更新标注并保存；非法设置保存通过 Notification 显示错误（测试不写用户配置）；渲染快照像素相同但不携带历史。系统 API 不提供可靠的热键占用应用查询，提示仅显示确定的组合键与系统错误，不推断前台应用为占用方。

原生 smoke 已增强为自动进入截图编辑并显示箭头工具栏和 ColorPicker。0.0.10 最终前台独立测试输出 SMOKE PASS、正常退出，无 panic；三轮实际截图 / 编辑 / 取消含拖尾显示与贴图 / 设置 / 窗口复用通过。最后测量中开发版首轮编辑根节点创建 534ms，复用后 84 / 80ms，整轮（含采集、纹理与展示等待）1254 / 928 / 844ms；这是带编辑器的 Debug 探测，不与旧版仅遮罩探测直接作速度比较，也不声称 Release FPS 达标。组合后台测试命令曾被自动审批拦截，改为独立前台原生命令后完成了最终验证。原始日志保留本地 verification/v0010-final-smoke.log。

设置窗口通过 Notification 显示保存、更新、冲突与恢复，更新通知使用固定 id 避免进度堆叠；打开设置可重看当前注册错误。失败快捷键每 5 秒重试，成功项不重复注销 / 注册；退出时停止重试。贴图边框和编辑颜色都使用 ColorPicker。完整多屏、长时间运行、全部弹层和跨应用物理按键组合仍需更多实机回归。


0.0.10 最终发布确认：[GitHub Actions 41214519865](https://github.com/junyi-deep/simple-snip/actions/runs/41214519865) 的 Windows、macOS 与 Release 任务均成功，标签对应 `35ea280`。日志确认 Windows 32 GUI / 热键 + 33 core + 4 platform + 6 updater = 75；macOS 32 GUI / 键映射 + 33 core + 1 platform + 5 updater = 71，均 0 失败，3 项默认原生桌面测试仍 ignored。实际下载三份公开安装包与 SHA256SUMS，文件尺寸、清单 SHA256 和 GitHub digest 一致；ZIP CRC、macOS ARM64 / 双版本 0.0.10、Windows AMD64 / PE32+ / GUI 通过。额外检查实际发布 Windows EXE 的 SizeOfStackReserve=8388608，确认栈修复进入安装包。下载程序未执行，最终本地 native smoke 另有独立成功日志。

## 0.0.11 标注与 GIF 分阶段操作回归（2026-11-01）

Windows 本机 fmt / Clippy（-D warnings）通过，81 项常规测试通过：38 GUI / 快捷键 / 文件流程、33 core、4 platform、6 updater。新增验证打开颜色面板后的工具栏窗口空间、箭头单行高度、文字提交后即时预览直到渲染完成、OCR 修正输入框焦点下的真实 Copy action、F3 选中已有贴图编辑器且不增加贴图数量、GIF 数字键暂停 / 停止而不永久保存、逐帧 BGRA 像素 / 40ms 与 80ms 时序、关闭接收队列唤醒解码线程、显式保存不删除临时源文件及原子覆盖。最初一轮已有代理 CONNECT 测试遇到握手超时，单项和全量复跑通过；未为此放宽断言。

普通 Debug 可执行文件被用户现有实例占用，故使用 `cargo rustc --locked --bin simple-snip -- -C extra-filename=-v0011` 构建独立程序，保留用户实例运行。前台执行该程序 `--smoke-test` 输出 SMOKE PASS：三轮实际截图进入箭头编辑器、取消 / 拖尾恢复，贴图 / 设置原生样式和窗口生命周期均通过。常规测试的 3 项默认 ignored 桌面测试在本次未单独执行，不计为通过。日志保留本地 `verification/v0011-final-smoke.log`。该探测不等于实际展开每个弹层或目视验收。

人工复查步骤：截图与贴图编辑分别打开 ColorPicker 的调色板 / HSLA，确认面板完整且工具栏不跳位；箭头样式、颜色、线宽同排。文字输入时检查黑白插入光标，回车或点其他工具后无消失间隙，再次编辑旧文字和中文 IME。设置「基本」修改提示开关与时间，标注工具栏不再出现「提示」。OCR 拖选后在画布和修正输入框焦点下分别 Ctrl/Cmd+C，检查剪贴板文字。贴图编辑中 F3 只关闭工具栏、保留位置和贴图数量。

长截图 / GIF 控制栏聚焦后使用数字键；编辑帧率 / 间隔时数字不触发动作，Enter 回控制栏、Esc 取消。GIF 录制后按 3 只停止并编码到会话临时目录，4 在原选区循环预览 / 关闭预览，5 打开原生另存为；取消保存可继续预览和保存。长帧间隔下关闭预览也应立即释放解码线程。关闭录制控制栏或重新录制会清理未保存结果，已另存为文件保留。完整多屏 / 缩放、物理按键、全部弹层、IME 与原生保存对话框仍需实机交互补充，不用 headless 断言代替。

0.0.11 最终发布确认：[GitHub Actions 41220517991](https://github.com/junyi-deep/simple-snip/actions/runs/41220517991) 的 Windows、macOS 和 Release 任务全部成功，标签对应提交 `682bdac`。实际日志确认 Windows 38 GUI / 交互 + 33 core + 4 platform + 6 updater = 81；macOS 38 GUI / 交互 + 33 core + 1 platform + 5 updater = 77，均 0 失败，3 项桌面 native 测试仍 ignored。实际下载公开 Windows ZIP、macOS ZIP / DMG 和 SHA256SUMS，所有文件尺寸、SHA256 清单与 GitHub asset digest 一致；ZIP CRC、Windows AMD64 / GUI / 8MB 栈保留和 macOS ARM64 / Info.plist 双版本 0.0.11 检查通过。下载程序未执行，本地独立构建的最终 native smoke 再次输出 SMOKE PASS。

## 0.0.12 贴图交互、长截图与动态 GIF 压测（2026-11-01）

Windows 本机 fmt / Clippy（-D warnings）/ workspace tests 通过，共 89 项：44 GUI / 资源 / 像素、35 core、4 platform、6 updater。新增覆盖贴图 → 工具栏 → 小图独立右键菜单切换不误结束编辑、切到其他窗口时完成编辑且不抢焦点、每张贴图的边框 / 阴影独立配置及源像素不变、形状在过期渲染期间保留预览、文字框实际布局与光标范围、OCR 真实鼠标拖动经过空白并复制、字符选择 / 跨行末端夹取、GIF readonly 帧率焦点下的暂停 / 停止数字键、长截图未拼接时不输出普通截图、拼接结果尺寸导出、暂停时关闭解码队列和临时目录回收、显示纹理缩小但导出原像素不变。

长截图先加入白底稀疏文字、固定页头和滚动条测试，原算法实际将 67px 滚动误识别为 1px。改为有界边缘采样、裁剪误差异常值和多分辨率搜索；260 / 620px 高视口均正确匹配连续 67 / 65px 滚动，保留已有重叠内容，原有水平 / 回滚 / 换轴、周期拒绝和内存上限测试继续通过。它仍是稳定内容注册，不能宣称支持全部动画、虚拟列表和任意固定区域。

显式执行默认 ignored 的 3 项原生截图 / OCR 测试，均通过。最终本机 Release `--smoke-test` 输出 SMOKE PASS，三轮实际截图 / 编辑 / 取消总耗时 311 / 281 / 295ms（含主动展示等待），首轮编辑根节点约 23ms、复用约 4ms；不是录制 FPS 或纯输入延迟基准。日志保留本地 `verification/v0012-final-smoke.log`。

Release 动态贴图基线、首轮优化和最终版分别执行两轮真实原生窗口压测：50 张独立 1080p 图 + 10 个动态 GIF，包含单独静态、60 窗口混合、关闭静态后仅 GIF、全部关闭阶段。最终私有内存峰值从 4833.0 降至 947.4 MiB；全部关闭后均值约 119 MiB；最终小 GIF 不做逐帧软件缩放，CPU 回到约 5–6%，消除了首轮优化的 CPU 翻倍。50 张批量打开平均仍多约 0.44 秒，未隐藏这个取舍。[完整性能报告](PERFORMANCE.md) 包含基线性质、分辨率 / 素材、CPU 口径、稳定窗口、源像素成本、驱动回收和显存 / 实际呈现帧率未测的限制。测试模式不加载用户配置，原始采样保留本地。

复查：右键 60×40 小贴图，菜单完整显示、各项可操作，切换阴影时图片位置保持；编辑画布、工具条、右键菜单之间切换，再切到其他应用，确认保存标注且焦点留在其他应用。OCR 从单词内部拖到字间、行间空白并越过末行，检查选区 / 复制结果。文本含 W/i/中文，缩放后检查蓝框 / 光标与输入文本，提交形状 / 文字不出现空白间隙。长截图实际应用逐步滚动 / 自动滚动后完成，录制 FPS 框输入后启动并使用 2 / 3，保存 GIF 再在历史中多次打开播放。完整 IME / 多屏、所有原生对话框、常见应用长截图与 macOS 实机资源仍需后续补充。

0.0.12 发布确认：[GitHub Actions 41309448948](https://github.com/junyi-deep/simple-snip/actions/runs/41309448948) 双平台与 Release 任务均成功，标签对应 `04106d3`。远程实际日志为 Windows 44 GUI / 资源 + 35 core + 4 platform + 6 updater = 89，macOS 44 + 35 + 1 + 5 = 85，均 0 失败，3 项 native 桌面测试仍 ignored。实际下载 Windows ZIP、macOS ZIP / DMG 和 SHA256SUMS，尺寸、清单哈希与 GitHub digest 全部一致，ZIP CRC、Windows AMD64 / GUI / 8MB 栈和 macOS ARM64 / 双版本 0.0.12 验证通过；下载程序未执行。


## 0.0.13 拖尾动画、文档配图与安静的快捷键重试（2026-11-01）

拖尾新增四种动画与三种配色组合。兼容旧 TOML 配置缺省值，RGBA 起止色线性插值并保留透明度；临时文件往返测试确认动画和配色持久化。四种动画 × 三种配色使用桌面同一绘制器执行 GPUI 渲染测试；高速指针路径采样总量有固定上限，光点最多 64 个、涟漪最多 8 个，两个模式跳过未使用的丝带几何。设置预览不启动额外循环计时器。

快捷键注册失败 / 恢复不再通过 Notification 推送，打开设置也不补发历史警告；设置「快捷键」页直接读取当前注册结果，后台每 5 秒仅重试缺失绑定，状态变化刷新界面。主动保存设置仍显示一次保存成功通知，输入格式错误和更新等其他通知保留。系统无法可靠报告占用应用名称，不推断前台程序为占用者。

README 仅保留核心优势和六项功能，配图通过电脑操作技能在实际原生窗口中截取。示例内容在本机生成；截图 / 标注使用真实遮罩和画布，贴图展示真实右键菜单，长截图通过实际 Stitcher 拼接后在原生贴图中显示，GIF 控制栏使用隔离的示例采集源。调试演示入口不进入 Release；它不加载用户配置、注册全局快捷键或采集私人桌面。长截图配图证明示例拼接结果，不等于所有第三方应用的滚动验收。


本机最终检查：fmt / Clippy（-D warnings）通过，45 GUI / 资源测试 + 37 core + 4 platform + 6 updater = 92 项通过；额外显式运行 3 项默认 ignored 的原生截图 / OCR 测试，全部通过。独立 Release 构建的最终 smoke 输出 SMOKE PASS，三轮截图 / 编辑 / 取消总耗时 327 / 383 / 338ms，包含主动展示等待，不是 FPS 或纯输入延迟。实际桌面完成截图框选、矩形 / 箭头绘制、贴图右键菜单、长截图结果和 GIF 1 开始 / 2 暂停 / 3 停止（临时文件就绪并出现预览 / 保存）操作。六张 README 配图已逐张查看，不含私人桌面。拖尾桌面逐种效果、中文 IME、多屏和 macOS 原生交互仍不视作完整实机验收。


0.0.13 发布确认：[GitHub Actions 41315799385](https://github.com/junyi-deep/simple-snip/actions/runs/41315799385) 的 Windows、macOS 与 Release 任务全部成功，标签对应 `d12b3dc`。实际日志确认 Windows 45 GUI / 资源 + 37 core + 4 platform + 6 updater = 92；macOS 45 + 37 + 1 + 5 = 88，均 0 失败，CI 中 3 项默认原生桌面测试仍 ignored，本机已经显式执行通过。实际下载公开 Windows ZIP、macOS ZIP / DMG 与 SHA256SUMS，所有尺寸、清单 SHA256 和 GitHub digest 一致；ZIP CRC、Windows AMD64 / PE32+ / GUI / 8MB 栈保留及 macOS ARM64 / Info.plist 双版本 0.0.13 通过，下载程序未执行。

## 2026-11-01：v0.0.14 自动保存与公证流程

本机实际执行 `cargo check --workspace`、`cargo fmt --all -- --check`、`cargo clippy --locked --workspace --all-targets -- -D warnings`、`cargo test --locked --workspace`：通过。共 93 项测试通过，3 项需要原生桌面 / 权限的测试仍为 ignored，未计通过。新增 5 项设置回归，验证连续 Change 防抖后写入临时配置、重新加载、无效输入不覆盖磁盘、写入失败不应用、关闭窗口立即提交，以及保留其他入口更新的设置（合计 5 项，部分场景合并在同一测试）。更新包选择新增正式命名优先测试。

`python3 scripts/test-macos-distribution.py` 的 6 项隔离命令流程测试通过，覆盖 Accepted 后先 staple app 再重建 ZIP、两次公证顺序、拒绝任一提交时不发布、Gatekeeper 失败时不发布、开发证书不能冒充 Developer ID，以及缺失凭据提前失败。`bash -n` 对三个 macOS 脚本通过；在本机 `notarytool --help` 核实 profile、keychain、JSON 和 timeout 选项。流程测试使用命令替身，**没有执行 Apple 签名或公证**。

独立 `dist/autosave-preview` Debug 应用包真实启动，签名校验通过；通过桌面工具检查设置页面已无保存按钮，底部状态清晰且错误文案可见。真实输入拖尾生命周期 450 后读取用户 TOML 确认为 450，输入 abc 后仍为 450；随后恢复原来的 300，关闭窗口，读取 TOML 确认为 300。测试实例已停止；未覆盖此前获录屏权限的 `dist/Simple Snip.app`。

可复现：打开偏好设置 → 修改任意输入，停顿约半秒 → 重开确认；删除数值或输入无效字符确认错误与原配置保持；修正后确认保存成功；输入后立即关闭设置确认内容保留。快捷键冲突查看「快捷键」注册状态，默认绑定仍仅 F1 / F3。

当前 Windows 本机交互未执行。维护者选择无证书先发未公证测试包；本机有效签名身份为 0，无法执行正式公证包验收。标签 CI / Release / 下载包核验结果见下节。

## 2026-11-02：v0.0.14 发布核验

已推送 main 与注释标签 `v0.0.14`，标签源码为 `1990f926a4a606222b4e36c6f7c316d8c7a7e5e1`。[标签流水线](https://github.com/junyi-deep/simple-snip/actions/runs/41320304485) 的 Windows AMD64、macOS ARM64 和 Release job 全部成功；实际日志为 Windows 97 项、macOS 93 项 Rust 测试通过，各有 3 项系统测试 ignored，未计通过。macOS 原生 ARM64 runner 的断言通过；额外 6 项公证流程命令替身测试通过。两平台 fmt / check / Clippy / Release / 打包均通过。

[v0.0.14 Release](https://github.com/junyi-deep/simple-snip/releases/tag/v0.0.14) 已公开，非草稿、非预发布。实际下载 Windows ZIP、macOS ZIP / DMG 与 SHA256SUMS：所有下载文件匹配 GitHub 资产 digest，三个包同时匹配 SHA256SUMS；两个 ZIP 完整性检查、DMG CRC32 校验通过。Windows PE 为 AMD64 / PE32+ / GUI subsystem；macOS Mach-O 为 ARM64，下载应用的两个版本号均为 0.0.14、最低系统为 15.0，ad-hoc 签名完整性校验通过。

未执行下载的 Windows 程序，不代表 Windows 桌面验收。所有 macOS 发行资产本轮仍为 `_unsigned`，没有 Developer ID / Apple 公证；不得把签名完整性或命令替身测试称作 Gatekeeper / 公证通过。独立本地 Release 打包也已通过，Mach-O minos 为 15.0；原授权包保持未覆盖。

## 0.0.15 复制完成与多格式剪贴板贴图（2026-11-02）

[issue #2](https://github.com/junyi-deep/simple-snip/issues/2) 要求截图复制成功后退出，以及 F3 直接贴出文本 / 带样式表格。复制完成回调仅在剪贴板写入成功且宿主为截图时结束会话；失败保留选区，已有贴图与 OCR 文字复制维持原有行为。F3 保留当前截图 / 当前贴图编辑的路由，普通粘贴读取图片、RTF、HTML，再回退纯文本。转换在后台执行，重用现有图片贴图；不将富文本作为可执行页面打开。

HTML 使用已有版本的 html5ever / RcDom，按 CF_HTML 的 UTF-8 字节偏移选取片段，同时读取外围继承样式和本地样式表。支持常见文字格式、表格底色 / 边框 / 对齐、col 列宽及 colspan / rowspan；RTF 交给系统原生文字引擎，过滤嵌入图片、OLE 对象和字段指令。纯文本保留换行，TSV 转表格。限制输入字节、文字数量、DOM 深度 / 节点、表格行列及输出像素，不承诺任意网页 CSS、外部图片或复杂嵌入对象的还原。

Windows 使用隐藏 RichEdit 和 EM_FORMATRANGE，macOS 使用私有 NSAttributedString / 位图绘制上下文；不依赖桌面采集。Windows 先测量所需高度，避免短文字也分配并扫描 10000px 高画布。回归中曾发现表格字符长度含段落标记、测量后换入位图仍复用旧排版缓存的问题，改为原生字符计数并在目标改变时释放缓存；RichEdit 系统 DLL 按进程保留一次，绘制串行化。每次绘制的窗口 / DC / 位图和末次排版缓存由 RAII 清理。

新增原生夹具绘制包含中文的两行文本、红色加粗文字 / 绿色底色表格，逐张查看本地 PNG，确认字体、文字、颜色与边框可见；夹具测试不读取或覆写用户剪贴板。短文本 / 表格三次原生绘制在本机 Debug 测试中由约 10 秒降到约 0.5 秒，包含缓存冷暖差异，不作为 Release F3 延迟基准。重复绘制检查 GDI 对象数保持有界。图片源像素与现有贴图生命周期测试继续保留。


合并远程 v0.0.14 后，本机 fmt / Clippy（-D warnings）通过，50 GUI / 资源 + 41 core + 6 platform + 7 updater = 104 项测试通过；额外显式执行默认 ignored 的 3 项原生截图 / OCR 测试全部通过。macOS ARM64 平台库及其测试目标在 Windows 上完成交叉 check / Clippy，随后由 macOS runner 实际执行；交叉编译本身不计作 macOS 实机验收。


macOS 原生预检曾揭示两个实际差异：自动背景色索引被解释为黑色，表格没有首选宽度时被扩展到整个容器。已对生成的 RTF 明确文字 / 单元格纸张底色、表格及列的首选宽度，并移除行间多余段落；Mac 位图按 96 DPI 绘制，与 RTF 的点 / twip 单位对应。最终用例还检查默认文字白底、表格宽度范围及整片底色面积，没有通过放宽为少量着色像素来规避失败。CI 仅保留由固定示例生成的三张原生绘制夹具图 7 天，不读取或上传用户剪贴板内容。

最终本机 Release 原生 smoke 输出 SMOKE PASS，三轮真实截图 / 箭头编辑 / 取消 / 拖尾恢复耗时 368 / 326 / 306ms（包含主动展示等待），贴图和设置窗口生命周期通过。日志位于本地忽略目录 verification/v0015-final-smoke.log；该检查不等同于真实办公软件的全部剪贴板格式、多屏或 IME 的完整验收。


发布前预检：[41466502744](https://github.com/junyi-deep/simple-snip/actions/runs/41466502744) 在源码 `24115cb` 上完成，Windows 104 项、macOS 99 项 Rust 测试全部通过，两端各有 3 项默认原生权限测试 ignored，未计通过；macOS 额外 6 项签名 / 公证流程命令替身测试通过。新原生富文本绘制像素测试在两平台都实际运行，覆盖白底、单元格背景面积、表格宽度及红色文字。两平台 Release / 打包均成功。后续标签提交仅增加夹具保留配置及验证文档，Rust 源码与本次预检一致。

最终发布确认：[v0.0.15 标签流水线 41469830475](https://github.com/junyi-deep/simple-snip/actions/runs/41469830475) 的 Windows、macOS 和 Release 任务全部成功，标签源码为 `8bfc1fd05ddab0fb500fe57a2fad64d1b3e20830`。实际日志确认 Windows 104 项、macOS 99 项 Rust 测试通过，macOS 另有 6 项公证流程命令替身测试通过；默认原生权限测试仍各有 3 项 ignored，不计通过。下载并逐张查看两平台成功测试生成的文本、表格及 RTF 合成夹具 PNG，确认中文可读、白底、红字、绿色单元格背景和紧凑表格宽度。

[v0.0.15 Release](https://github.com/junyi-deep/simple-snip/releases/tag/v0.0.15) 已公开。实际下载 Windows ZIP、macOS ZIP / DMG 及 SHA256SUMS，文件尺寸、清单 SHA256 与 GitHub asset digest 一致；ZIP CRC、Windows AMD64 / PE32+ / GUI / 8MB 栈保留、macOS ARM64 / Info.plist 双版本 0.0.15 检查通过。下载程序未执行；Windows 本机 Release 原生 smoke 已另行通过。发行包仍为 `_unsigned`，本轮没有执行 Apple 正式签名或公证，不把命令替身测试称为公证验收。


## 2026-11-06：Windows 拖尾录屏与共享

拖尾配置增加 show_in_capture，默认 true，旧配置缺失该字段时同样启用。设置「鼠标拖尾」提供「在录屏和屏幕共享中显示」，自动保存并应用；关闭时使用原来的全局捕获排除。Windows 在本工具截图采样、长截图及 GIF 采集期间临时设置排除，截图采样完成即恢复用户策略，不等选区或标注结束。原生排除成功时本地拖尾保持可见；失败时保留绘制暂停回退。复用窗口时显式恢复 WDA_NONE，避免沿用上一次排除状态。macOS 原有采集行为保持。

本机 fmt / Clippy（-D warnings）通过，workspace 共 108 项测试通过（52 应用 + 42 core + 7 platform + 7 updater）。新增测试覆盖旧配置默认、关闭选项的磁盘往返、设置防抖保存和运行状态更新，以及真实隐藏 Win32 窗口重复设置 / 读取捕获亲和性。3 项默认原生权限测试本轮仍 ignored，不计通过。Release 构建与原生 --smoke-test 通过，三轮真实截图 / 编辑 / 取消 / 拖尾恢复和窗口生命周期无失败；日志保留本地忽略目录 verification/trail-sharing-smoke.log。

会议软件的真实远端画面未实测；独立拖尾窗口需要整屏捕获，单应用共享、游戏捕获等模式仍可能不包含它。建议复查设置开关两种状态，在会议软件整屏共享预览中移动鼠标；连续截图、取消和复制后确认共享拖尾恢复；长截图或 GIF 结束后确认恢复。macOS 本轮未执行原生回归。


## 2026-11-07：F3 标注优先与重复贴图定位

F3 / 托盘贴图操作在标注工具栏打开时导出当前文档（包括未提交文本、线条）；截图导出为独立贴图，已有贴图则提交修改、关闭工具栏并定位当前窗口。无标注工具栏时读取系统剪贴板，支持图片、纯文本、RTF / HTML 及表格。剪贴板任务在结果入队前释放占用标记，Windows 对临时占用最多等待 5 次 20ms；富文本读取或转换失败继续回退纯文本，处理仍在后台。

创建静态贴图前按原始分辨率 RGBA 像素判重，不受显示缩放、透明度、边框和阴影影响。相同内容恢复已有窗口、解除鼠标穿透、激活焦点并显示 1 秒蓝色边框；高亮不依赖用户开启常规边框，重复触发会重置计时。判重与创建在同一个 UI 事件内完成，快速连续触发也不重复插入。已编辑贴图使用当前合成图比较，正在播放的 GIF 不与静态图片首帧混为同一内容。

本机 workspace 111 项通过（53 应用 + 42 core + 9 platform + 7 updater），3 项默认桌面权限测试仍 ignored，未计通过。fmt / Clippy（-D warnings）通过。回归包含标注窗口优先于剪贴板、当前线条实际进入导出像素、已有贴图提交后再读取剪贴板、相同像素不同 Arc 去重、鼠标穿透解除、无常规边框的高亮、重复高亮计时重置、仅末端像素不同仍新建。富文本失败回退和图片快速路径继续通过，测试不覆写用户剪贴板。macOS 本轮未执行原生回归。

最终 Release 构建与原生 --smoke-test 通过，三轮真实截图 / 编辑 / 取消 / 拖尾恢复及贴图和设置窗口生命周期正常。日志保留本地忽略目录 verification/f3-context-dedup-smoke.log。该 smoke 不模拟物理 F3；F3 路由、实际文档导出事件和重复贴图高亮由 GPUI 回归测试覆盖。


## 2026-11-07：v0.0.18 发布核验

标签源码为 f8773ff3434a4c10ee0a4bebbbf0142aeade5232。[双平台构建](https://github.com/junyi-deep/simple-snip/actions/runs/42250055507) 的 Windows 和 macOS 桌面任务均成功，实际日志确认 Windows 111 项、macOS 105 项 Rust 测试通过，包括当前文档导出、工具栏关闭后的剪贴板回退与重复贴图定位 / 高亮。各有 3 项默认原生权限测试 ignored，未计通过；macOS 另有 6 项签名 / 公证流程命令替身测试通过，不代表实际 Apple 公证。

原上传任务因 macOS ARM64 运行器容量不足未能开始执行；重试仍排队后取消该上传运行，桌面构建结果保持成功。新增 [Linux 资产发布任务](https://github.com/junyi-deep/simple-snip/actions/runs/42253934983)，核对标签对应提交和两端成功构建，复用同一批安装包，生成校验清单并成功发布。后续常规发布的上传阶段也改用 Linux，桌面原生构建平台不变。

[v0.0.18 Release](https://github.com/junyi-deep/simple-snip/releases/tag/v0.0.18) 已公开，非草稿、非预发布。实际下载 Windows ZIP、macOS ZIP / DMG 和 SHA256SUMS，文件尺寸、清单 SHA256 与 GitHub asset digest 一致；ZIP CRC、Windows AMD64 / PE32+ / GUI / 8MB 栈保留及 macOS ARM64 / Info.plist 双版本 0.0.18 均通过。下载程序未执行。发行包仍为 unsigned / ad-hoc 测试包，没有执行 Developer ID 签名或 Apple 公证。

## 2026-11-10：issue #4 单一截图与初始窗口吸附

本机 macOS ARM64 执行 cargo fmt --all -- --check、cargo check --locked --workspace、cargo clippy --locked --workspace --all-targets -- -D warnings、cargo test --locked --workspace：通过。112 项测试通过，3 项原生权限测试保持 ignored，不计通过。新增 7 项测试覆盖指针所在屏幕选择（负坐标、1x / 2x 和边缘点）、重复采集结果不增加窗口、取消后重开、鼠标未移动时按原图坐标命中窗口、空白处点击 / 回车 / 方向键不框选、A 全选后编辑、手动拖动后编辑及跨显示器窗口裁剪。原有选区八向缩放和标注导出回归继续通过。

人工验收：连接两个显示器（包含不同缩放），将鼠标停在第二块屏幕的普通窗口内按 F1，不移动鼠标，确认只有该显示器出现截图窗口，初始边框贴合鼠标下窗口。Esc 后在第一块屏幕重复。鼠标停在没有窗口的桌面背景按 F1，确认无候选边框，单击 / 回车不生成整屏选区；拖动框选或按 A 再回车应可继续编辑。重复取消 / 复制，确认无残留独立窗口。窗口部分超出屏幕时只高亮该屏内的可见矩形。

测试使用 GPUI 真实事件调度与合成双屏图像，不能替代真实双屏的桌面目视验收。本机未执行 Windows 原生交互，本轮未将这两项标记通过。

本机 ARM64 Release 构建通过；实际执行 --smoke-test，显式启用 simple_snip / snip_platform 的 info 日志后获得 SMOKE PASS，覆盖托盘、透明置顶、穿透恢复、截图窗口三轮复用、文档释放和采集控制栏生命周期。macOS smoke 使用合成截图图像，不代表真实桌面采集或多屏手工验收。首轮默认日志级别下同时观察到 RefCell already borrowed（13 条）；不得据后一次按模块过滤的日志宣称无 GPUI 重入错误，需继续专项排查。

## 2026-11-10：v0.0.19 / issue #4 发布核验

注释标签 v0.0.19 指向 a22083813a556e39c56931539b5c526bf41f4cb7。[双平台流水线](https://github.com/junyi-deep/simple-snip/actions/runs/42833821368) 的 Windows AMD64、macOS ARM64 和 Release job 全部成功；原生 runner 断言、fmt / check / Clippy / tests / Release / 打包通过。实际日志为 Windows 118 项（58 app + 44 core + 9 platform + 7 updater）、macOS 112 项（58 + 44 + 4 + 6）通过，各跳过 3 项默认原生权限测试；macOS 另有 6 项公证流程命令替身测试，不代表真实 Apple 公证。

原生 Debug 测试应用使用 --docs-demo capture 的本地合成画面；桌面工具目视确认初始全遮罩且无候选边框，回车后仍无选区，按 A 才出现取消 / 全屏 / 编辑工具栏，点击编辑后标注工具正常出现，取消返回偏好设置且截图窗口已清理。该用例不读取真实桌面内容，测试实例已停止。初始真实窗口命中与两显示器选择由 GPUI / 数据回归覆盖；未模拟物理 F1，也未声称真实双屏手工验收通过。

[v0.0.19 Release](https://github.com/junyi-deep/simple-snip/releases/tag/v0.0.19) 已公开，非草稿、非预发布。实际下载 Windows ZIP、macOS ZIP / DMG 和 SHA256SUMS：大小与 GitHub 资产 digest 一致，三个包均匹配 SHA256 清单；两个 ZIP CRC 和 DMG CRC32 校验通过。Windows PE 为 AMD64 / PE32+ / GUI subsystem / 8 MiB 栈；macOS Mach-O 为 ARM64，下载包两个版本号均为 0.0.19、最低系统为 15.0，ad-hoc 签名完整性检查通过。未执行下载的 Windows 程序；发行资产仍未公证。issue #4 已标记完成。

## 2026-11-17：issue #5 标注与 Windows OCR

GPUI 回归先在旧代码复现 `2 → 3 → 2` 最后仍为椭圆、新图形未选中，再验证修复后的工具切换。鼠标事件测试覆盖绘制矩形、松手后滚轮直接改变该对象线宽、绘制完成及选择模式下两次拖动控制点、撤销两次尺寸调整。macOS ARM64 本机常规测试 114 项通过，另外 3 项原生权限测试保持 ignored。

Windows OCR 的应用测试检查独立进程异常退出能返回普通错误，集成测试通过真实应用二进制验证无效输入的回传格式。本机无 Windows 桌面，原报告没有崩溃调用栈，尚未复现原始偶发崩溃。Windows 原生 CI 测试结果和下载核验见发布记录。

人工复现标注：进入截图或贴图的标注模式，按 2、3、2 后绘制矩形。松手时出现控制点。在图像内滚动应改变同一个矩形的线宽，拖动右边中点应只改变宽度，拖动角点应同时改变宽高。按 1 重新选择图形，再拖动控制点并撤销。Windows OCR 真机检查应使用已安装 OCR 语言包的系统，重复识别不同尺寸图片，并在识别前后切换工具和关闭选区。

[v0.0.20 标签流水线](https://github.com/junyi-deep/simple-snip/actions/runs/44017583223) 的 Windows AMD64、macOS ARM64 构建和发布任务全部通过。原生 CI 通过 Windows 122 项、macOS 114 项 Rust 测试，各跳过 3 项默认原生权限测试；Windows 两项 OCR 子进程测试均通过。本机 macOS ARM64 Release 构建和原生窗口生命周期 smoke 通过。

[v0.0.20 Release](https://github.com/junyi-deep/simple-snip/releases/tag/v0.0.20) 的 Windows ZIP、macOS ZIP / DMG 和 SHA256SUMS 已下载核验。三个包的尺寸与 SHA256 与 GitHub 下载资产匹配，ZIP CRC、DMG 校验、Windows AMD64 / PE32+ / GUI 和 macOS ARM64 / Info.plist 双版本 0.0.20 均正确。Windows OCR 原报告的偶发崩溃仍缺真机复现，异常退出及无效请求由自动测试覆盖。

## 2026-11-17：issue #6 截图焦点、跨屏与文字对齐

macOS ARM64 本机通过格式、编译、Clippy 和 117 项常规测试，另有 3 项原生权限测试保持 ignored。截图测试从打开窗口开始执行真实 GPUI 键盘事件，验证无需点击即可 Esc 取消，跨屏后也能取消。合成双屏覆盖负坐标、不同 DPI、显示器间隙、单一活动窗口、旧窗口内容释放，以及拖拽期间保持当前屏。文字回归先复现光标中心比点击点低 16 个逻辑像素，再通过实际 GPUI 画布点击检查输入框左边及光标垂直中心落在点击坐标，并保留已有文本重编辑和提交回归。

本机仅一块在线显示器，桌面自动化检查因系统锁屏未能执行。真机复测时，在另一应用前台按 F1 后直接按 Esc；再次按 F1，将指针移到另一个显示器，确认只有目标屏出现截图界面，再拖选或按 Esc。进入标注后用文本工具点击画布，检查空输入的光标中心是否与点击点同高。

## 2026-11-26：macOS 设置窗口阴影与录屏授权

原生 `--smoke-test` 在旧样式下复现设置窗口首次打开时 `NSWindow.hasShadow` 为假。修复后测试通过，覆盖首次打开、存在贴图时重新打开和贴图自身无额外原生阴影。本机 ARM64 Release 构建、格式检查、Clippy 和 130 项工作区测试通过，另有 3 项原生权限测试保持 ignored。

本机 TCC 日志确认 `kTCCServiceScreenCapture` 的旧 ad-hoc 代码要求与 `/Applications/Simple Snip.app` 当时的签名不匹配。修复版权限提示显示当前 `.app` 路径，移除「关于」页面基于 CoreGraphics 预检的静态状态。授权需从系统设置添加当前构建后再验证，见[本地打包与授权](BUILD.md)。

后续从 tty7 执行定向重置时，系统日志确认 `tccd` 在解析发起方进程时失败，权限记录仍在。改用系统自带「终端」后，`tccutil` 返回成功，系统日志出现针对 `dev.simplesnip.desktop` 的 ScreenCapture 删除事件。随后安装并启动加入托盘单击的 ARM64 Release 构建，菜单栏图标创建及热键注册成功。格式、Clippy 和 130 项工作区测试通过。Windows 托盘交叉检查因本机缺少 `llvm-rc`，在 GPUI 资源编译阶段停止。实际鼠标点击和重新授权后的真实截图待桌面复测。

## OCR 代码截图、工具栏水印与拖尾配色

本机用 1440×970 的 32 行合成代码图复现 Vision 精确模式 30 秒未返回。独立调用 `VNImageRequestHandler.perform` 同样超时，快速模式能读出 32 行。应用现在在子进程中优先尝试精确模式，6 秒超时或无文字时转为快速模式并提示。最终集成测试走实际应用可执行文件及子进程，在本机回退后约 6.18 秒识别 32 行。该时长是这张测试图的结果。

GPUI 回归覆盖贴图切换工具后的取消与立即重试、忽略旧任务返回、水印使用工具栏文案放置以及回车修改后的撤销。语言测试覆盖 Go、Java、JSON、JavaScript、TypeScript、Python、Rust、YAML 的格式化，并检查格式化后语法树及代码内容保持一致。macOS 本机通过工作区 137 项测试、格式检查、Clippy 和原生窗口 smoke，3 项需桌面权限的测试保持忽略。

# DeskFacet 屏间官网

[项目官网](https://junyi-deep.github.io/simple-snip/)

官网保留现有 GitHub Pages 地址和下载入口。新首页使用系统字体、浅色背景、大标题和真实应用截图。桌面宽屏随正常滚动切换截图标注、贴图、OCR、长截图与 GIF 录制五个场景。窄屏和开启「减少动态效果」时，配图随对应说明展开。功能截图可点击放大，支持 Esc 关闭并将焦点返回原链接。

## 本地预览

```sh
python3 scripts/build-site.py
python3 -m http.server 4173 --bind 127.0.0.1 --directory dist/site
```

源码位于 `site/`，无前端框架、外部字体或统计追踪。静态成品位于 `dist/site/`。README 与官网共用 `assets/screenshots/`。重新采集时使用本地合成内容的原生调试模式。桌面多个窗口的展示可以使用同一场景实际窗口的截图合成，保留各窗口原有的位置关系。

```sh
cargo build --locked
target/debug/deskfacet --docs-demo annotation
target/debug/deskfacet --docs-demo ocr-code
```

其他文档模式为 `capture`、`pin`、`long`、`gif`、`trail`、`ime` 和 `settings-light`。OCR 图片展示的是带示例识别结果的真实编辑器。需要验证识别引擎时使用独立的原生 OCR 测试。

## 部署

GitHub Pages 工作流在 main 分支的站点源码、共享素材、构建脚本或 Pages 工作流发生变更时部署。可单独触发官网部署，原生应用仍由版本标签工作流发布。

项目地址继续使用 `/simple-snip/`，避免旧入口和更新链接失效。站内资源使用相对路径。修改正式网址时，同步更新 canonical、Open Graph、robots 和 sitemap。

下载链接默认前往 GitHub 最新发行页。Releases API 可用时，自动解析 Windows AMD64 ZIP 和 macOS ARM64 DMG，优先选用具备正式签名命名的制品。离线、请求超时或链接未通过来源检查时，保留发行页链接。

## 2026-12-08 本地验收

在 Chrome 检查了 320、390、600、820、1024 和 1440 像素宽度。五个滚动场景、截图解码、键盘关图和焦点恢复、减少动态效果、下载优先级以及离线回退均通过。桌面首屏、OCR 滚动场景和移动首屏已截图复查。

新版官网由 `5c04d32` 部署。线上首页、样式、脚本、站点索引、图标和九张截图共 15 个文件与本地构建逐字节一致。官网指向的 GitHub 最新发行版已更新为 v0.1.0，三个安装包均可访问。 [Pages 部署记录](https://github.com/junyi-deep/simple-snip/actions/runs/47872556498)

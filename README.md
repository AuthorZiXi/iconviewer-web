# IconViewer Web

<p align="center"><img src="docs/screenshots/main.png" alt="IconViewer Web" width="860"></p>

**IconViewer Rebuild 的网页版**：用 Rust 编写、编译为 WebAssembly，在任意平台的浏览器里查看
Windows 程序、DLL 和 `.ico` / `.cur` 文件中的图标。不需要安装、不需要 Windows、不联网解析，
文件始终留在本地。

这是对 [IconViewer Rebuild](https://github.com/AuthorZiXi/iconviewer-rebuild)（MIT 许可的 Win32 独立复刻版）的 WebAssembly 重实现。
本项目作为独立项目维护于 [AuthorZiXi/iconviewer-web](https://github.com/AuthorZiXi/iconviewer-web)，
提供同样的资源解析、设备图像、预览和导出能力，界面为浏览器重新设计。

---

## 功能

- **查看任何带图标的 PE 文件**：`.exe`、`.dll`、`.ocx`、`.cpl`、`.scr`、`.mui`，读取
  `RT_GROUP_ICON` / `RT_ICON` 资源，也会把没有被任何图标组引用的独立 `RT_ICON` 列出来。
- **直接打开 `.ico` / `.cur`**：按文件签名识别，不依赖扩展名；一个文件里的全部尺寸作为同一图标的设备图像。
- **所有设备图像**：每个尺寸与色深单独列出（`256×256 · 32 位 · PNG`、`48×48 · 16 色`……），
  可切换存储顺序、尺寸/颜色排序。
- **预览**：棋盘格透明背景，1:1 原尺寸查看任意帧。
- **导出**：工具栏一个 split「导出」按钮（默认导出所选，箭头展开范围菜单）：
  - 所选图标 → `.ico`（包含全部帧，可被 Windows / 图片工具识别）
  - 当前文件 / 全部文件 → 一个 ZIP（store 模式，无依赖）
- **保存**：设备面板一个 split「保存」按钮（默认 PNG，箭头展开 PNG / BMP / ICO）。
- **可调布局**：拖动设备图像与预览之间的竖向分隔条调整宽度，拖动设备区上边缘调整高度。
- **高清缩略图**：列表使用不小于 128px 的源帧（PNG 优先）再缩放，256px 图标不再由 32px 放大而来。
- **多文件**：一次拖入多个文件，侧栏切换、全部文件视图、单个移除或清空。
- **中英文界面**，默认跟随浏览器语言，可随时切换；文件格式列表放在「打开文件」的 tooltip 里，不常驻。
- **MUI 提醒**：打开 Windows 11 的 MUI 存根 DLL（如 `shell32.dll`）时，会识别并提示图标在 `shell32.dll.mui` 中。
- **完全本地**：解析、解码、编码都在 WebAssembly 里完成，没有任何网络请求。

### 界面

| 多文件（高清缩略图） | 移动端 |
| --- | --- |
| ![多文件](docs/screenshots/multi-files.png) | ![移动端](docs/screenshots/mobile.png) |

设备图像与预览之间的分隔条可以拖动，调整两边的大小：

![可调布局](docs/screenshots/splitters.png)

---

## 快速开始

发布包里已经带了构建好的 `web/iconviewer.wasm`，只需要一个静态文件服务器：

```bash
./serve.sh            # 或者：python3 -m http.server 8080 --directory web
```

然后打开 <http://127.0.0.1:8080/>，把文件拖进页面（或点「打开文件」）。

> 不能直接双击 `index.html`：浏览器对 `file://` 下的 `fetch()` 有限制，WASM 无法加载。
> 任意静态服务器都可以（Python、Node、nginx……），不需要后端。

**GitHub Pages**：把 `web/` 目录的全部内容（含 `iconviewer.wasm` 和 `.nojekyll`）复制到
Pages 仓库根目录即可，无需构建步骤。

### 操作

| 操作 | 方式 |
| --- | --- |
| 打开文件 | 拖放到窗口 / 点「打开文件」/ `Ctrl+O` |
| 选择图标 | 单击；`Ctrl/⌘` 多选；`Shift` 连续选择；`Ctrl+A` 全选 |
| 查看设备图像 | 选中图标后，在左下角列表选择尺寸 |
| 预览 | 右下角；`1:1` 可查看原始像素 |
| 导出图标 | 工具栏「导出」（默认所选；箭头选择当前文件/全部 ZIP） |
| 保存图像 | 设备面板「保存」（默认 PNG；箭头选择 BMP/ICO） |
| 调整布局 | 拖动设备图像/预览的分隔条，或设备区上边缘 |
| 切换语言 | 右上角「中文 / English」 |

---

## 构建

需要 Rust（1.80+）和 wasm32 目标：

```bash
rustup target add wasm32-unknown-unknown
./build.sh
# -> web/iconviewer.wasm
```

`build.sh` 只做一件事：`cargo build --release --target wasm32-unknown-unknown`，
然后把产物复制到 `web/iconviewer.wasm`。没有 npm、wasm-pack 或 wasm-bindgen 依赖。

### 测试

样本文件（`explorer.exe`、`regedit.exe` 等）不在仓库中。需要跑真实文件测试时，用
`ICONVIEWER_SAMPLES` 指向存放它们的目录；未设置且目录不存在时，相关测试会自动跳过：

```bash
export ICONVIEWER_SAMPLES=/path/to/samples
cargo test                       # 解析 / 解码 / 导出单元与集成测试
node tests/node_smoke.mjs        # 直接加载 wasm，验证 ABI 与导出产物
python3 tests/pe_probe.py "$ICONVIEWER_SAMPLES"/*   # 独立的 PE 资源交叉对照
```

浏览器端到端测试（需要 Playwright，首次会下载 Chromium）：

```bash
npm install
npx playwright install chromium
./serve.sh 8080 &
npm run test:ui                  # 默认 http://127.0.0.1:8080/
```

`tests/out/` 会生成截图和导出产物。

---

## 工作原理

```
┌──────────────────────────────┐        ┌──────────────────────────────┐
│ 浏览器 UI（原生 JS）          │        │ Rust → wasm32-unknown-unknown│
│ app.js / style.css           │        │                              │
│  · 拖放、列表、预览、导出     │  ABI   │  pe.rs    PE 资源目录         │
│  · canvas 绘制 RGBA / 缩略图  │◀──────▶│  ico.rs   .ico / .cur         │
│  · 中英文、排序、多选         │        │  imageops.rs DIB / PNG / 编码 │
└──────────────────────────────┘        │  export.rs   ICO / ZIP        │
                                        │  lib.rs  状态、JSON、导出 ABI  │
                                        └──────────────────────────────┘
```

- **ABI 是普通 C 函数**（`iv_add_file`、`iv_files_json`、`iv_thumbnails`、`iv_preview`、
  `iv_export_*`……）。元数据用一段手写 JSON 传回，像素用共享内存里的 RGBA 传回，前端直接
  `putImageData` 到 canvas。
- **DIB 解码**移植自 Win32 版：支持 1/4/8/16/24/32bpp、`BI_BITFIELDS`/`BI_ALPHABITFIELDS`、
  图标 DIB 的双倍高度、AND 透明掩码，以及「32bpp alpha 全 0 时回退到 AND mask」的兼容规则。
- **PNG 帧**（Vista 之后的 256×256 图标）由 `png` crate 解码；导出 PNG 也由它编码。
- **缩略图**优先选择不小于目标尺寸的帧（同尺寸优先 PNG），再按预乘 alpha 缩放；
  这样 256px 图标会用 256px 源缩小到 128px，而不是把 32px 帧放大。
- **MUI 存根**在资源根目录里检测命名资源类型 `MUI`；没有图标时返回专用错误，
  前端提示对应的 `.mui` 文件名。
- **ZIP** 是手写的 store-only 实现（本地头 + 中央目录 + CRC32），避免引入压缩库。
- `.wasm` 约 235 KB（`opt-level="s"` + LTO + `panic=abort`），没有任何 JS 胶水。

### 目录

```
src/
  lib.rs        加载入口、Viewer 状态、JSON 输出、wasm ABI
  pe.rs         PE 头 / 节表 / 资源目录（支持命名资源与多语言）
  ico.rs        独立 .ico / .cur 解析
  imageops.rs   DIB / PNG 解码、缩放、PNG/BMP 编码
  export.rs     ICO 组装、ZIP 写入
  json.rs       元数据序列化
  model.rs      文件 / 图标 / 设备图像模型
web/
  index.html    单页界面
  style.css     响应式浅色主题
  app.js        UI 逻辑与 wasm 绑定
  iconviewer.wasm  预构建产物
tests/
  samples.rs    Rust 集成测试
  node_smoke.mjs  wasm ABI 冒烟测试
  ui_test.mjs   Playwright 端到端测试
  pe_probe.py   独立的 PE 资源解析对照脚本
docs/screenshots/
```

---

## 与原版 / Win32 复刻版的关系

本项目不是原版 IconViewer 的移植，也不包含其任何二进制或资源。它参考了同目录下
[MIT 许可的 IconViewer Rebuild](https://github.com/AuthorZiXi/iconviewer-rebuild) 的资源解析行为与界面结构，
用 Rust 重写了核心，并用 Web 技术重做了界面。

按网页场景做了主动取舍：

- 不实现剪贴板、拖出到资源管理器、设置持久化（用户明确不需要）。
- 保留原版的核心语义：设备图像标签、缩略图选帧、排序、背景色（用于 BMP 导出）、多文件。
- 增加：多选/全选、搜索、ZIP 批量导出、响应式布局、中英文即时切换。

### 已知限制

- **MUI 存根**：Windows 11 的 `shell32.dll`、`imageres.dll` 等把图标放在同名的 `.mui`
  语言资源中，主文件本身可能没有任何图标资源。网页版会识别这种结构，提示图标可能在
  `shell32.dll.mui` 中；可以单独打开对应的 `.mui` 文件（它也是 PE 文件，可直接解析）。
- 不支持 `.ani`、`.icns`、SVG。
- 单边图像尺寸上限 8192，像素总数上限 4096×4096（约 1670 万像素），超出会拒绝。
- 浏览器需要支持 WebAssembly；未在旧版 Safari 上实测。

## 许可证

MIT，见 [LICENSE](LICENSE)。「IconViewer」是 Bot Productions 原产品的名称，仅作描述性使用；
本项目与其无隶属关系。

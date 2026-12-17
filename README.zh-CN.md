<p align="center">
  <img src="assets/icon-1024.png" width="128" height="128" alt="Wisp Logo" />
</p>

<h1 align="center">Wisp</h1>

<p align="center">
  <strong>轻若浮烟，呼之即来 —— 纯 Rust 原生开发者浮窗速记本与实用工具台</strong>
</p>

<p align="center">
  <a href="README.md">English</a> | <strong>简体中文</strong> · <a href="CHANGELOG.zh-CN.md">更新日志</a>
</p>

<p align="center">
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Rust-1.92%2B-orange?style=flat-square&logo=rust" alt="Rust 1.92+" /></a>
  <img src="https://img.shields.io/badge/Platform-macOS%20%7C%20Windows%20%7C%20Linux-blue?style=flat-square" alt="Cross Platform" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0--or--later-green?style=flat-square" alt="License: GPL-3.0-or-later" /></a>
  <a href="https://github.com/smileslove"><img src="https://img.shields.io/badge/Crafted%20by-smileslove-f472b6?style=flat-square&logo=github" alt="Author smileslove" /></a>
</p>

---

**Wisp** 是一款本地优先、键盘优先的原生桌面开发者工作台。它常驻系统菜单栏 / 托盘，按下全局快捷键即可在任意桌面或全屏应用上方瞬间呼出；默认按普通窗口层级自然协作（双屏切到另一块屏幕不会突然消失），也可通过右上角图钉一键固定置顶。

与传统笔记软件不同，Wisp 专为开发者的碎片化工作流打造：**同一份笔记内自由混排多语言代码块、统一行高 Markdown 实时预览与纯 Rust Mermaid 图表渲染、按时间分组的结构化待办块、实时 Math 计算块、覆盖 15 种语言的零依赖离线代码格式化、6 套专属主题与 6 款原创可切换应用图标，以及内置 8 大实用工具的开发者工具箱（Pro 级文本对比、JSON 工具箱、文本处理、编解码与哈希、时间/Cron、JWT、URL、支持环视/反向引用的正则测试）**——全部基于纯 Rust 原生渲染，零 Electron、启动迅速、内存克制。

---

## 界面预览

### 夜间主题 · 多块混合语言笔记 & Math 实时计算

<p align="center">
  <img src="assets/screenshots/workspace-dark.png" alt="Wisp Dark Workspace" width="100%" />
</p>

### 结构化待办块 · 按今天 / 昨天 / 更早自动分组

<p align="center">
  <img src="assets/screenshots/todo-block-dark.png" alt="Wisp Structured Todo Block" width="100%" />
</p>

### 开发者工具箱 · Pro 级实时文本对比与 8 大内置工具

<p align="center">
  <img src="assets/screenshots/tools-diff-light.png" alt="Wisp Developer Toolbox" width="100%" />
</p>

### 外观设置与日间主题

<table>
  <tr>
    <td width="50%">
      <img src="assets/screenshots/settings-appearance-dark.png" alt="Wisp Appearance Settings" width="100%" />
      <p align="center"><sub>外观设置：跟随系统 / 浅色 / 深色三态模式与 6 套迷你窗口主题预览卡片</sub></p>
    </td>
    <td width="50%">
      <img src="assets/screenshots/workspace-light.png" alt="Wisp Light Workspace" width="100%" />
      <p align="center"><sub>日间主题：清爽原生双岛布局与多块高亮</sub></p>
    </td>
  </tr>
</table>

---

## 核心特性

* **瞬时浮窗 & 托盘常驻**
  * 全局快捷键一键呼出 / 隐藏，支持在 macOS 全屏 Space 上方无切换浮现。
  * 自然的多屏窗口层级：未置顶时按普通窗口层级显示，点击另一块屏幕的应用不会导致 Wisp 消失，点击同屏应用则自然覆盖；右上角图钉按钮可随时切换「始终置顶」。
  * 同步原生窗口系统外观主题、支持双击标题栏空白处最大化/还原、单实例文件锁与 IPC 唤醒，以及开机自动启动与会话恢复。

* **多块混合语言笔记**
  * 一篇笔记由多个独立「块（Block）」无缝纵向拼接，每块可独立指定语言或交给 `Auto` 自动检测（内置三层漏斗识别引擎支持 **31 种语言**自动检测，并支持 **83+ 种编程语言与配置格式**语法高亮，基于 `limn-hl` / `winc-syntax` 全块级高亮缓存）。
  * 紧凑无多余留白的块排版，支持点击色块弹出**悬浮 HSVA 取色器**（`#hex` / `rgb()` / `rgba()`）、词法级**彩虹括号**（设置可开关）、不可见控制字符徽章（`ZWSP` / `BOM` / `NBSP` / `BIDI`）、可选首尾空白字符标记、行首智能 `Tab` 对齐、连续删除合并撤销、固定标签页、`↑`/`↓` 搜索历史回溯、光标闪烁开关、括号匹配与选中同词高亮、中英文分词边界、行注释与块注释（`⌘/` / `⇧⌥A`）、按段跳转扩选（`⌥[` / `⌥]`）、多行查找替换、顶栏与侧栏拖拽排序（含顶栏滚轮切页与双击改名）、字号缩放、块折叠、一键复制与两段式全选。

* **统一行高 Markdown 实时预览 & 纯 Rust Mermaid 图表**
  * 等高行号网格对齐的 Markdown 实时预览编辑：清晰 `H1`–`H6` 圆角徽章、可点击任务复选框、表格单元格直编与列排序（`↑`/`↓`）及快捷增删行列、围栏代码块一键复制（原地 `✓` 反馈）、只读锁定开关、预览态 `⌘F` 查找高亮、GFM `:emoji:` 短码渲染，以及跨文档与预览/源码滚动位置记忆。
  * **纯 Rust 原生 Mermaid 图表渲染**：零 WebView 纯 CPU 矢量绘制 `flowchart`、`stateDiagram`、`sequenceDiagram`、`pie`、`classDiagram`、`erDiagram`、`mindmap`、`gitGraph` 与 `gantt`；点击图表展开源码编辑，移出光标自动恢复预览。
  * **Markdown 剪贴板与智能写作**：`⌘V` 粘贴网页富文本自动转为干净 Markdown（`⌘⇧V` / `Ctrl+Shift+V` 纯文本粘贴）；直接粘贴截图自动编码为内联 Base64 PNG 图片并实时预览；源码与预览模式统一支持列表/任务/引用智能回车续写与空项退出。

* **结构化时间分组待办块（`Todo`）**
  * 通过 `+ 待办块` 或切换块语言为 `Todo` 创建，条目按创建时间自动归类为 **今天 / 昨天 / 更早**，已完成项自动沉底。
  * 顶部常驻输入框支持完整 IME 输入法，内置条目内联编辑、分组筛选、对昨天/更早未完成项一键 **「移到今天」**、单条删除与清理已完成二次确认，以及与 Markdown 的双向无损迁移。

* **纯 Rust 零依赖离线代码格式化（`⇧⌥F` / `Shift+Alt+F`）**
  * 支持整块与**选区级**格式化，无需外部 CLI、无需网络、零重型依赖，内置 5 大格式化引擎覆盖 **15 种语言**：
    * **数据格式**：JSON、JSONC（支持注释与尾逗号）
    * **查询语言**：SQL
    * **大括号系**：Java、C、C++、Go、Rust、JavaScript、TypeScript
    * **标记语言**：XML、HTML、SVG
    * **样式表**：CSS、SCSS、Less

* **6 套专属内置主题、跟随系统外观 & 6 款原创应用图标**
  * 基于令牌派生主题架构，提供 **3 套浅色主题**（`浅色 Light`、`暖纸 Paper`、`薄雾 Mist`）与 **3 套深色主题**（`深色 Dark`、`暖炭 Charcoal`、`深蓝 Slate`），支持 **跟随系统 / 浅色 / 深色** 模式、可视化迷你窗口预览卡片，以及在「设置 → 外观」实时切换 6 款 Wisp 原创应用图标。

* **纯 Rust 实时 Math 计算块**
  * 切换块语言为 `Math`，即可逐行编写变量赋值、单位换算（字节 / 时间）、进制字面量与常用函数，右侧实时显示内联计算结果。

* **开发者工具箱（8 大纯 Rust 离线实用工具）**
  * **Pro 级多模态对比**：内置 **Myers 行级 + 相似度智能配对词级** 对比引擎，支持双栏 / 统一视图、自动换行与横向滚动、差异块 `[←][→]` 双向采纳合并、一键格式化与 JSON 键排序、跨行语法高亮与语言切换、`⌘F` 查找、局部折叠展开、可拖拽分割线、Git Patch 复制，以及直接拖入 **代码文件、图片（并排 / 卷帘滑块 / 像素差异图）、文件夹（含单文件下钻）与二进制 Hex** 进行对比。
  * **JSON 工具箱**：实时校验、宽容修复、格式化排序、深度展开嵌套 JSON、JSONPath 查询与多语言类型代码生成（TypeScript / Rust / Go / Java / Python）。
  * **文本处理**：清洗整理（去空白/ANSI/公共缩进/加行号）、行去重与自然排序、行过滤、字面量查找替换、命名风格转换与实时统计。
  * **编解码 & 哈希**：Base64、URL、Unicode、Hex 编解码与常用哈希计算。
  * **时间 & Cron**：时间戳 ↔ 本地日期互转与 Cron 触发时间预览。
  * **JWT 解析**：离线拆解 Header / Payload 与过期时间状态。
  * **URL 解析**：拆解路径与 Query 参数（支持 JSON 预览）。
  * **正则测试**：实时匹配高亮、捕获组拆解、替换预览，并自动回退 `fancy-regex` 支持环视（`(?=...)` / `(?<=...)`）与反向引用（`\1`）。

* **本地优先 & 原子持久化**
  * 所有笔记与配置保存在本地应用数据目录，后台线程按块增量原子写入，并支持异常崩溃自动落盘 `crash.log`，无需登录账号、无需云端依赖。

---

## 快速开始

### 环境要求

* Rust 工具链 **1.92+**（推荐通过 [rustup](https://rustup.rs/) 安装）
* **macOS** 打包脚本需要 Python 3.11+ 以及系统自带的 `sips`、`iconutil`、`codesign`、`hdiutil`
* **Linux (Ubuntu / Debian)** 从源码构建系统托盘与全局热键需要开发库：
  ```sh
  sudo apt-get install -y pkg-config libgtk-3-dev libayatana-appindicator3-dev libxdo-dev libx11-dev libxkbcommon-dev
  ```

### 预编译发包与自动化发布

推送符合 `Cargo.toml` 版本号的语义化标签（如 `git tag v0.3.1 && git push origin v0.3.1`）会自动触发 GitHub Actions [release.yml](.github/workflows/release.yml)，构建并发布以下三端产物、`SHA256SUMS.txt` 与 `latest.json`：

* **macOS (Apple Silicon / Intel)**：`Wisp-v<ver>-macos-arm64.dmg` / `.zip`、`Wisp-v<ver>-macos-x86_64.dmg` / `.zip`
* **Windows (x64)**：`Wisp-v<ver>-windows-x86_64.zip`（含 `Wisp.exe`）
* **Linux (x64)**：`Wisp-v<ver>-linux-x86_64.tar.gz`（含 `wisp`、`wisp.desktop`、`wisp-icon.svg`）

### 源码运行

```sh
git clone https://github.com/smileslove/wisp.git
cd wisp
cargo run -p wisp
```

开发调试时可指定隔离数据目录（不影响日常笔记）：

```sh
cargo run -p wisp -- --data-dir /tmp/wisp-demo
```

### macOS 一键打包并安装 `Wisp.app`

```sh
python3 scripts/package_macos.py --install
```

脚本会自动编译 `release` 二进制、按需从矢量源文件 [assets/wisp-icon.svg](assets/wisp-icon.svg) 生成 `AppIcon.icns`、组装 `Wisp.app`（`LSUIElement = true` 菜单栏常驻）、执行 ad-hoc 代码签名并安装至 `/Applications/Wisp.app`。

### 离屏视觉预览（开发与 QA）

内置基于真实原生渲染器的 2× Retina 离屏截图模式，不读写本地笔记：

```sh
cargo run -p wisp -- --preview target/preview-dark.png
cargo run -p wisp -- --preview target/preview-light.png --light
cargo run -p wisp -- --preview target/preview-todo.png --scene todo
cargo run -p wisp -- --preview target/preview-diff.png --scene tools-diff --light
cargo run -p wisp -- --preview target/preview-appearance.png --scene settings-appearance
```

---

## 常用快捷键

| 功能 | macOS | Windows / Linux |
| :--- | :--- | :--- |
| 呼出 / 隐藏浮窗 | 可在设置中自定义（如 `⌥Space`） | 可在设置中自定义 |
| 新建笔记 | `⌘N` | `Ctrl+N` |
| 新建块 | `⌘↵` / `⌘⇧N` | `Ctrl+Enter` / `Ctrl+Shift+N` |
| 切换行注释 | `⌘/` | `Ctrl+/` |
| 切换块注释 | `⇧⌥A` | `Shift+Alt+A` |
| 纯文本粘贴 | `⌘⇧V` | `Ctrl+Shift+V` |
| 按段跳转 / 扩选 | `⌥[` / `⌥]`（`⇧⌥[` / `⇧⌥]`） | `Alt+[` / `Alt+]`（`Shift+Alt+[` / `]`） |
| 格式化当前块 / 选区 | `⇧⌥F` | `Shift+Alt+F` |
| 放大 / 缩小 / 重置字号 | `⌘=` / `⌘-` / `⌘0` | `Ctrl+=` / `Ctrl+-` / `Ctrl+0` |
| 全部笔记搜索 | `⌘F` | `Ctrl+F` |
| 收起 / 展开侧栏 | `⌘B` | `Ctrl+B` |
| 撤销 / 重做 | `⌘Z` / `⌘⇧Z` | `Ctrl+Z` / `Ctrl+Shift+Z` |
| 关闭当前标签 / 重开标签 | `⌘W` / `⌘⇧T` | `Ctrl+W` / `Ctrl+Shift+T` |
| Diff 上 / 下一处差异 | `⇧F7` / `F7` 或 `⌥↑` / `⌥↓` | `Shift+F7` / `F7` 或 `Alt+↑` / `Alt+↓` |
| 打开设置 | `⌘,` | `Ctrl+,` |

---

## 数据存储

笔记与配置默认由应用自动管理，无需手动选择文件夹：

| 平台 | 默认目录 |
| :--- | :--- |
| macOS | `~/Library/Application Support/Wisp/` |
| Windows | `%LOCALAPPDATA%\Wisp\` |
| Linux | `$XDG_DATA_HOME/wisp/`（未设置时为 `~/.local/share/wisp/`） |

---

## 项目架构

项目采用模块化 Cargo Workspace，并通过静态脚本强制约束上游与 UI 边界：

```text
crates/
├── wisp/           桌面主入口、事件循环、托盘常驻、全局快捷键、Diff/Math/Todo/工具箱集成
├── wisp-core/      Block / Document / Todo / Workspace 数据模型、原子持久化与配置管理
├── wisp-editor/    基于 Ropey 的编辑引擎、选区、撤销栈与窄 Diff 适配层
├── wisp-syntax/    83 种语言定义、limn-hl 块级高亮与懒加载回退、31 语言三层漏斗 Auto 自动检测
├── wisp-format/    纯 Rust 离线格式化引擎注册表（JSON/JSONC、SQL、大括号系、标记语言、CSS 共 15 语言）
├── wisp-tools/     纯领域开发者工具算法（Diff、Math、文本处理、编解码/哈希、时间/Cron、JWT、URL、正则）
└── wisp-ui/        原生 CPU 渲染外壳、双岛布局、6 套令牌主题系统、控件与工具箱视图
assets/             纯 SVG 1.1 品牌矢量源文件、1024px PNG、macOS .icns 与预览截图
scripts/            SVG 图标生成、macOS/发包脚本、上游校验与架构边界检查脚本
vendor/winc/        按快照校验引入的 WinC 上游核心 crate（保留原始 LICENSE 与 NOTICE）
```

### 本地开发与验证门禁

```sh
python3 scripts/winc_vendor.py verify
python3 scripts/check_ui_boundaries.py
python3 -m unittest discover -s scripts/tests -v
cargo fmt --all --check
cargo test --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
```

---

## 致谢与引用（Acknowledgements）

Wisp 的诞生深度受益于以下优秀的开源项目，特此诚挚致谢并说明代码与设计思想来源：

* **[WinC](https://github.com/DEEIX-AI/Winc)**（Copyright 2026 Chenyme and DEEIX AI，[Apache-2.0](vendor/winc/LICENSE)）& **[cpui-render](https://crates.io/crates/cpui-render)**（Apache-2.0）
  * Wisp 采用 `cpui-render` 进行纯 Rust 原生 CPU 渲染，并复用 WinC 的 Apache-2.0 核心组件（`winc-core`、`winc-syntax`、`winc-emoji`），涵盖文本排版、特色语法规则、Myers 文本差异与严格 JSON 格式化内核，以及克制高效的双岛桌面布局与设置面板交互设计。
  * 上游源码快照与修改说明均按规范记录于 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)、[vendor/winc/UPSTREAM.json](vendor/winc/UPSTREAM.json)，并完整保留了上游 [LICENSE](vendor/winc/LICENSE) 与 [NOTICE](vendor/winc/NOTICE)。

* **[limn-hl](https://crates.io/crates/limn-hl)**（MIT）
  * 零依赖纯 Rust 语法高亮引擎，驱动 Wisp 的通用编程与配置语言块级高亮。

* **[Heynote](https://github.com/heyman/heynote)**（by Jonatan Heyman，[MIT](https://github.com/heyman/heynote/blob/main/LICENSE)）
  * Wisp 的核心产品理念——**「为开发者打造的专属随手速记本」**——深受 Heynote 启发，包括单文档内多语言连续代码块（Block-based notes）、内置实时 Math 计算块以及面向开发者的快捷文本变换工作流。

---

## 许可证

本项目采用 **[GNU General Public License v3.0 or later（GPL-3.0-or-later）](LICENSE)** 开源许可协议。所包含的第三方开源代码与依赖分别遵循其各自原始许可协议，详见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。

<p align="center">
  <sub>Crafted with ♥ by <a href="https://github.com/smileslove">smileslove</a></sub>
</p>

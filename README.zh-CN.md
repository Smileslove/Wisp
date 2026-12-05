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
  <a href="THIRD_PARTY_NOTICES.md"><img src="https://img.shields.io/badge/License-MIT%20OR%20Apache--2.0-green?style=flat-square" alt="License" /></a>
  <a href="https://github.com/smileslove"><img src="https://img.shields.io/badge/Crafted%20by-smileslove-f472b6?style=flat-square&logo=github" alt="Author smileslove" /></a>
</p>

---

**Wisp** 是一款本地优先、键盘优先的原生桌面开发者工作台。它常驻系统菜单栏 / 托盘，按下全局快捷键即可在任意桌面或全屏应用上方瞬间呼出；查看或记完笔记后点击其他软件自动隐去，也可通过右上角图钉一键固定置顶。

与传统笔记软件不同，Wisp 专为开发者的碎片化工作流打造：**同一份笔记内自由混排多语言代码块、实时 Math 计算块、覆盖 15 种语言的零依赖离线代码格式化、6 套专属主题、命令面板快捷变换，以及内置 Pro 级双栏 / 统一文本对比工具箱**——全部基于纯 Rust 原生渲染，零 Electron、启动迅速、内存克制。

---

## 界面预览

### 夜间主题 · 多块混合语言笔记 & Math 实时计算

<p align="center">
  <img src="assets/screenshots/workspace-dark.png" alt="Wisp Dark Workspace" width="100%" />
</p>

### 开发者工具箱 · Pro 级实时文本对比（Split / Unified）

<p align="center">
  <img src="assets/screenshots/tools-diff-light.png" alt="Wisp Text Diff Tool" width="100%" />
</p>

### 命令面板（`⌘K`）& 日间主题

<table>
  <tr>
    <td width="50%">
      <img src="assets/screenshots/command-palette-dark.png" alt="Wisp Command Palette" width="100%" />
      <p align="center"><sub>命令面板：模糊搜索、时间戳实时预览与文本变换</sub></p>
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
  * 默认「失焦自动隐藏」——切出来看一眼、复制或速记，点击其他窗口即悄然退场；右上角图钉按钮可随时切换「始终置顶」。
  * 单实例文件锁与 IPC 唤醒，支持开机自动启动与会话恢复。

* **多块混合语言笔记**
  * 一篇笔记由多个独立「块（Block）」无缝纵向拼接，每块可独立指定语言或交给 `Auto` 自动检测（内置三层漏斗识别引擎支持 **31 种语言**自动检测，并支持 **70+ 编程语言**语法高亮）。
  * 紧凑无多余留白的块排版，支持自定义编辑器行高、块折叠、上下排序、一键复制、快捷删除、跨块导航、两段式全选（先选当前块，再选全部），以及行号自适应与自动换行。

* **纯 Rust 零依赖离线代码格式化（`⇧⌥F` / `Shift+Alt+F`）**
  * 支持整块与**选区级**格式化，无需外部 CLI、无需网络、零重型依赖，内置 5 大格式化引擎覆盖 **15 种语言**：
    * **数据格式**：JSON、JSONC（支持注释与尾逗号）
    * **查询语言**：SQL
    * **大括号系**：Java、C、C++、Go、Rust、JavaScript、TypeScript
    * **标记语言**：XML、HTML、SVG
    * **样式表**：CSS、SCSS、Less

* **6 套专属内置主题**
  * 基于令牌派生主题架构，提供 **3 套浅色主题**（`浅色 Light`、`暖纸 Paper`、`薄雾 Mist`）与 **3 套深色主题**（`深色 Dark`、`暖炭 Charcoal`、`深蓝 Slate`），可在设置中实时切换。

* **纯 Rust 实时 Math 计算块**
  * 切换块语言为 `Math`，即可逐行编写变量赋值、单位换算（字节 / 时间）、进制字面量与常用函数，右侧实时显示内联计算结果。

* **开发者工具箱 · Pro 级文本对比**
  * 独立于笔记的统一工具箱视图，内置 **Myers 行级 + 词级** 文本对比引擎，并直接支持左右双栏实时编辑、光标定位、选区、IME 输入法与撤销 / 重做。
  * 提供 **双栏（Split） / 统一（Unified）** 视图切换、3px 状态色条、着色行号槽、`+/-` 符号列、45° 填充斜线、相同上下文折叠、差异项跳转（`F7` / `⌥↓`）、语法高亮以及可点击的 12px 差异概览条。

* **命令面板与快捷变换（`⌘K` / `Ctrl+K`）**
  * 对当前选区或块一键执行 JSON 美化 / 压缩 / 转义、Base64 / URL 编解码、时间戳 ↔ 本地日期实时预览、行排序 / 去重 / 反转、UUID 生成等高频开发操作，全部支持单步撤销。

* **本地优先 & 原子持久化**
  * 所有笔记与配置保存在本地应用数据目录，后台线程按块增量原子写入，无需登录账号、无需云端依赖。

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

推送符合 `Cargo.toml` 版本号的语义化标签（如 `git tag v0.1.0 && git push origin v0.1.0`）会自动触发 GitHub Actions [release.yml](.github/workflows/release.yml)，构建并发布以下三端产物与 `SHA256SUMS.txt`：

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
cargo run -p wisp -- --preview target/preview-diff.png --scene tools-diff --light
cargo run -p wisp -- --preview target/preview-palette.png --scene palette
```

---

## 常用快捷键

| 功能 | macOS | Windows / Linux |
| :--- | :--- | :--- |
| 呼出 / 隐藏浮窗 | 可在设置中自定义（如 `⌥Space`） | 可在设置中自定义 |
| 打开命令面板 | `⌘K` | `Ctrl+K` |
| 新建笔记 | `⌘N` | `Ctrl+N` |
| 新建块 | `⌘⇧N` | `Ctrl+Shift+N` |
| 格式化当前块 / 选区 | `⇧⌥F` | `Shift+Alt+F` |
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
├── wisp/           桌面主入口、事件循环、托盘常驻、全局快捷键、Diff/Math/命令面板集成
├── wisp-core/      Block / Document / Workspace 数据模型、原子持久化与配置管理
├── wisp-editor/    基于 Ropey 的编辑引擎、选区、撤销栈与窄 Diff 适配层
├── wisp-syntax/    70+ 语言定义、31 语言三层漏斗 Auto 自动检测与语义 Token 适配层
├── wisp-format/    纯 Rust 离线格式化引擎注册表（JSON/JSONC、SQL、大括号系、标记语言、CSS 共 15 语言）
├── wisp-tools/     纯领域开发者工具算法（Myers Diff、Math Block、命令面板文本转换）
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

* **[WinC](https://github.com/DEEIX-AI/Winc)**（Copyright 2026 Chenyme and DEEIX AI，[Apache-2.0](vendor/winc/LICENSE)）
  * Wisp 直接复用并基于 WinC 的纯 Rust 原生渲染与编辑基础组件（`winc-render`、`winc-syntax`、`winc-core`、`winc-emoji`），包括 Swash 文本渲染管线、70+ 语言语法高亮规则、Myers 文本差异与严格 JSON 格式化内核，以及克制高效的双岛桌面布局与设置面板交互设计。
  * 上游源码快照与修改说明均按规范记录于 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)、[vendor/winc/UPSTREAM.json](vendor/winc/UPSTREAM.json)，并完整保留了上游 [LICENSE](vendor/winc/LICENSE) 与 [NOTICE](vendor/winc/NOTICE)。

* **[Heynote](https://github.com/heyman/heynote)**（by Jonatan Heyman，[MIT](https://github.com/heyman/heynote/blob/main/LICENSE)）
  * Wisp 的核心产品理念——**「为开发者打造的专属随手速记本」**——深受 Heynote 启发，包括单文档内多语言连续代码块（Block-based notes）、内置实时 Math 计算块以及面向开发者的快捷文本变换工作流。

---

## 许可证

本项目自有代码采用 **[MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE)** 双许可协议（其中 `wisp-ui` 采用 `Apache-2.0`）。所包含的第三方开源代码与依赖分别遵循其各自原始许可协议，详见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。

<p align="center">
  <sub>Crafted with ♥ by <a href="https://github.com/smileslove">smileslove</a></sub>
</p>

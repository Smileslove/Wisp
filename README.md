<p align="center">
  <img src="assets/icon-1024.png" width="128" height="128" alt="Wisp Logo" />
</p>

<h1 align="center">Wisp</h1>

<p align="center">
  <strong>Weightless, instant-summon pure-Rust native developer scratchpad &amp; workbench</strong>
</p>

<p align="center">
  <strong>English</strong> | <a href="README.zh-CN.md">简体中文</a> · <a href="CHANGELOG.md">Changelog</a>
</p>

<p align="center">
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Rust-1.92%2B-orange?style=flat-square&logo=rust" alt="Rust 1.92+" /></a>
  <img src="https://img.shields.io/badge/Platform-macOS%20%7C%20Windows%20%7C%20Linux-blue?style=flat-square" alt="Cross Platform" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0--or--later-green?style=flat-square" alt="License: GPL-3.0-or-later" /></a>
  <a href="https://github.com/smileslove"><img src="https://img.shields.io/badge/Crafted%20by-smileslove-f472b6?style=flat-square&logo=github" alt="Author smileslove" /></a>
</p>

---

**Wisp** is a local-first, keyboard-first native desktop workbench built for developers. It lives quietly in your menu bar / system tray and appears instantly over any desktop or fullscreen Space with a global shortcut; unpinned windows behave naturally across multi-monitor setups without vanishing when you click another screen, and the top-right pin keeps Wisp floating always on top.

Unlike traditional note-taking apps, Wisp is designed around fragmented developer workflows: **multi-language code blocks inside a single note, uniform-height Markdown live preview with pure-Rust Mermaid diagrams, structured time-grouped Todo blocks, live inline Math blocks, built-in zero-dependency offline code formatting across 15 languages, 6 curated themes & 6 original switchable app icons, and an 8-utility Developer Toolbox (Pro Text Diff, JSON Workbench, Text Processing, Codec & Hash, Time & Cron, JWT, URL, Regex with lookaround/backreference support)** — all rendered natively in pure Rust with zero Electron, fast startup, and minimal memory footprint.

---

## Preview

### Dark Theme · Multi-Block Mixed-Language Notes & Live Math

<p align="center">
  <img src="assets/screenshots/workspace-dark.png" alt="Wisp Dark Workspace" width="100%" />
</p>

### Structured Todo Block · Automatic Today / Yesterday / Earlier Grouping

<p align="center">
  <img src="assets/screenshots/todo-block-dark.png" alt="Wisp Structured Todo Block" width="100%" />
</p>

### Developer Toolbox · Pro-Grade Live Text Diff & 8 Built-In Utilities

<p align="center">
  <img src="assets/screenshots/tools-diff-light.png" alt="Wisp Developer Toolbox" width="100%" />
</p>

### Appearance Settings & Light Theme

<table>
  <tr>
    <td width="50%">
      <img src="assets/screenshots/settings-appearance-dark.png" alt="Wisp Appearance Settings" width="100%" />
      <p align="center"><sub>Appearance Settings: Follow System / Light / Dark mode with 6 live theme preview cards</sub></p>
    </td>
    <td width="50%">
      <img src="assets/screenshots/workspace-light.png" alt="Wisp Light Workspace" width="100%" />
      <p align="center"><sub>Light Theme: crisp dual-island native layout with multi-block highlighting</sub></p>
    </td>
  </tr>
</table>

---

## Key Features

* **Instant Floating Window & Tray Resident**
  * Summon or dismiss from anywhere via a configurable global hotkey, including directly over macOS fullscreen Spaces without switching desktops.
  * Natural multi-monitor window layering: unpinned windows stay visible at normal z-order when you click apps on another display (and yield naturally when covered on the same screen); toggle "Always on Top" anytime with the top-right pin button.
  * Native OS window theme synchronization, double-click empty titlebar to maximize/restore, single-instance file lock with IPC wake-up, launch-at-login support, and automatic session restore.

* **Multi-Block Mixed-Language Notes**
  * Each note is composed of seamless vertical blocks — assign a language per block or leave it on `Auto` for automatic detection (**31 languages** detected via a three-stage funnel engine, plus **83+ languages** for syntax highlighting powered by whole-block `limn-hl` / `winc-syntax` caching).
  * Compact zero-gap block layout with clickable inline color swatches & floating **HSVA Color Picker** (`#hex` / `rgb()` / `rgba()`), lexical **rainbow brackets** (toggleable in Settings), invisible control character badges (`ZWSP` / `BOM` / `NBSP` / `BIDI`), optional boundary whitespace markers, contextual `Tab` alignment, consecutive delete undo coalescing, pinned tabs, `↑`/`↓` search history, caret blink toggle, matching bracket & same-word highlight, CJK/Latin word boundaries, line & block commenting (`⌘/` / `⇧⌥A`), paragraph jump/select (`⌥[` / `⌥]`), multiline Find/Replace, top-bar & sidebar drag-to-reorder (with wheel tab switching & double-click inline rename), font zoom, folding, one-click copy, and two-stage Select All.

* **Uniform-Height Markdown Live Preview & Pure-Rust Mermaid Diagrams**
  * Real-time Markdown rich preview aligned to the editor's uniform line-height grid: `H1`–`H6` rounded badges, clickable task checkboxes, direct table cell editing with column sorting (`↑`/`↓`) and row/column mutations, fenced code block copy button with `✓` feedback, read-only preview lock, `⌘F` find highlighting, GFM `:emoji:` shortcodes, and scroll position memory.
  * **Pure-Rust Native Mermaid Rendering**: Renders `flowchart`, `stateDiagram`, `sequenceDiagram`, `pie`, `classDiagram`, `erDiagram`, `mindmap`, `gitGraph`, and `gantt` directly on CPU with zero WebView — click any diagram to edit source and move away to preview.
  * **Smart Markdown Clipboard & Editing**: Pasting rich HTML automatically converts to clean Markdown (`⌘⇧V` / `Ctrl+Shift+V` for plain text); pasting screenshots embeds inline Base64 PNG images with live preview; smart Enter continues and exits lists, tasks, and blockquotes cleanly.

* **Structured Time-Grouped Todo Blocks (`Todo`)**
  * Create a dedicated todo block via `+ 待办块` or switch any block to `Todo` — tasks are automatically grouped by creation date into **Today / Yesterday / Earlier** with completed items sinking to the bottom.
  * Features a pinned top add bar with full IME support, inline editing, bucket filtering, **"Move to Today"** for earlier open tasks, two-step confirmation for deleting items or clearing completed tasks, and seamless Markdown bidirectional migration.

* **Built-In Pure-Rust Offline Code Formatting (`⇧⌥F` / `Shift+Alt+F`)**
  * Supports full-block and **selection-scoped** formatting with zero external CLIs, no network calls, and no heavy runtime dependencies across **15 languages**:
    * **Data**: JSON, JSONC (comments & trailing commas)
    * **Query**: SQL
    * **Brace-Family**: Java, C, C++, Go, Rust, JavaScript, TypeScript
    * **Markup**: XML, HTML, SVG
    * **Stylesheets**: CSS, SCSS, Less

* **6 Curated Themes, Follow System Appearance & 6 Original App Icons**
  * Token-derived theme architecture shipping **3 Light themes** (`Light`, `Paper`, `Mist`) and **3 Dark themes** (`Dark`, `Charcoal`, `Slate`), with **Follow System / Light / Dark** appearance modes, live mini window preview cards, and 6 original Wisp app icon styles switchable live in **Settings → Appearance**.

* **Pure-Rust Live Math Blocks**
  * Switch any block to `Math` to evaluate line-by-line expressions with variable bindings, unit conversions (bytes / time), radix literals, and common math functions — with live inline results on the right.

* **Developer Toolbox (8 Built-In Pure-Rust Utilities)**
  * **Pro Multimodal Diff**: Myers line-level + similarity-paired word-level diff with Split / Unified views, soft word wrap & horizontal scrolling, bidirectional hunk merge (`←` / `→`), format-both & semantic JSON key sort, stateful cross-line syntax highlighting with language picker, in-Diff `⌘F` find, local fold expansion, draggable splitter, Git patch export, and drag-and-drop comparison for **files, images (Side-by-Side / Curtain Slider / Pixel Diff), folders (with file drill-down), and binary Hex dumps**.
  * **JSON Workbench**: Live validation, relaxed repair, pretty/compact formatting with key sorting, deep nested JSON expansion, JSONPath queries, and typed codegen (TypeScript, Rust, Go, Java, Python).
  * **Text Processing**: Clean (trim, collapse spaces, strip ANSI, dedent, line numbers), dedupe & natural sort, line filter, literal find/replace, identifier case conversion, and live statistics.
  * **Codec & Hash**: Base64, URL, Unicode, Hex encoding/decoding and cryptographic hashes.
  * **Time & Cron**: Unix timestamp ↔ local date conversion and Cron schedule trigger preview.
  * **JWT Inspector**: Offline Header / Payload decoding and expiration inspection.
  * **URL Parser**: Interactive path and query parameter breakdown (with JSON view).
  * **Regex Tester**: Live match highlighting, capture group inspection, replacement preview, and automatic `fancy-regex` fallback for lookarounds (`(?=...)`, `(?<=...)`) and backreferences (`\1`).

* **Local-First & Atomic Persistence**
  * All notes and settings live in your local application data directory, written atomically per block on a background thread, with bounded automatic panic logging (`crash.log`). No accounts, no cloud lock-in.

---

## Quick Start

### Prerequisites

* Rust toolchain **1.92+** (recommended via [rustup](https://rustup.rs/))
* **macOS** packaging script requires Python 3.11+ and system tools (`sips`, `iconutil`, `codesign`, `hdiutil`)
* **Linux (Ubuntu / Debian)** requires system tray and global hotkey development headers:
  ```sh
  sudo apt-get install -y pkg-config libgtk-3-dev libayatana-appindicator3-dev libxdo-dev libx11-dev libxkbcommon-dev
  ```

### Prebuilt Releases & Automated Packaging

Pushing a semantic version tag matching `Cargo.toml` (e.g. `git tag v0.3.2 && git push origin v0.3.2`) triggers GitHub Actions [release.yml](.github/workflows/release.yml) to build and publish three-platform archives with `SHA256SUMS.txt` and `latest.json`:

* **macOS (Apple Silicon / Intel)**: `Wisp-v<ver>-macos-arm64.dmg` / `.zip`, `Wisp-v<ver>-macos-x86_64.dmg` / `.zip`
* **Windows (x64)**: `Wisp-v<ver>-windows-x86_64.zip` (includes `Wisp.exe`)
* **Linux (x64)**: `Wisp-v<ver>-linux-x86_64.tar.gz` (includes `wisp`, `wisp.desktop`, `wisp-icon.svg`)

### Run from Source

```sh
git clone https://github.com/smileslove/wisp.git
cd wisp
cargo run -p wisp
```

Use an isolated data directory during development so your daily notes stay untouched:

```sh
cargo run -p wisp -- --data-dir /tmp/wisp-demo
```

### One-Command macOS Bundle & Install (`Wisp.app`)

```sh
python3 scripts/package_macos.py --install
```

This builds the `release` binary, generates `AppIcon.icns` from [assets/wisp-icon.svg](assets/wisp-icon.svg) if needed, assembles `Wisp.app` (`LSUIElement = true` for menu-bar residency), applies ad-hoc code signing, and installs it to `/Applications/Wisp.app`.

### Offscreen Visual Previews (Dev & QA)

Built-in 2× Retina offscreen screenshot mode using the real native renderer without touching local notes:

```sh
cargo run -p wisp -- --preview target/preview-dark.png
cargo run -p wisp -- --preview target/preview-light.png --light
cargo run -p wisp -- --preview target/preview-todo.png --scene todo
cargo run -p wisp -- --preview target/preview-diff.png --scene tools-diff --light
cargo run -p wisp -- --preview target/preview-appearance.png --scene settings-appearance
```

---

## Keyboard Shortcuts

| Action | macOS | Windows / Linux |
| :--- | :--- | :--- |
| Toggle floating window | Configurable in Settings (e.g. `⌥Space`) | Configurable in Settings |
| New note | `⌘N` | `Ctrl+N` |
| New block | `⌘↵` / `⌘⇧N` | `Ctrl+Enter` / `Ctrl+Shift+N` |
| Toggle line comment | `⌘/` | `Ctrl+/` |
| Toggle block comment | `⇧⌥A` | `Shift+Alt+A` |
| Paste as plain text | `⌘⇧V` | `Ctrl+Shift+V` |
| Jump / select by paragraph | `⌥[` / `⌥]` (`⇧⌥[` / `⇧⌥]`) | `Alt+[` / `Alt+]` (`Shift+Alt+[` / `]`) |
| Format current block / selection | `⇧⌥F` | `Shift+Alt+F` |
| Zoom editor font in / out / reset | `⌘=` / `⌘-` / `⌘0` | `Ctrl+=` / `Ctrl+-` / `Ctrl+0` |
| Search all notes | `⌘F` | `Ctrl+F` |
| Toggle sidebar | `⌘B` | `Ctrl+B` |
| Undo / Redo | `⌘Z` / `⌘⇧Z` | `Ctrl+Z` / `Ctrl+Shift+Z` |
| Close / Reopen tab | `⌘W` / `⌘⇧T` | `Ctrl+W` / `Ctrl+Shift+T` |
| Previous / Next diff hunk | `⇧F7` / `F7` or `⌥↑` / `⌥↓` | `Shift+F7` / `F7` or `Alt+↑` / `Alt+↓` |
| Open Settings | `⌘,` | `Ctrl+,` |

---

## Data Storage

Notes and configuration are managed automatically in the standard OS data directory:

| Platform | Default Directory |
| :--- | :--- |
| macOS | `~/Library/Application Support/Wisp/` |
| Windows | `%LOCALAPPDATA%\Wisp\` |
| Linux | `$XDG_DATA_HOME/wisp/` (defaults to `~/.local/share/wisp/`) |

---

## Architecture

Wisp is organized as a modular Cargo workspace with static verification scripts enforcing upstream and UI boundaries:

```text
crates/
├── wisp/           Desktop entry point, event loop, tray, global hotkeys, Diff/Math/Todo/Toolbox integration
├── wisp-core/      Block / Document / Todo / Workspace models, atomic persistence, and configuration
├── wisp-editor/    Ropey-based editing engine, selection, undo stack, and narrow diff adapter
├── wisp-syntax/    83 language definitions, whole-block `limn-hl` + lazy fallback, 31-language Auto detection
├── wisp-format/    Pure-Rust offline formatter registry (JSON/JSONC, SQL, Brace, Markup, CSS — 15 languages)
├── wisp-tools/     Pure domain developer tools (Diff, Math, Text, Codec/Hash, Time/Cron, JWT, URL, Regex)
└── wisp-ui/        Native CPU renderer shell, dual-island layout, 6-theme token system, widgets & toolbox
assets/             Pure SVG 1.1 vector icon sources, 1024px PNG, macOS .icns, and preview screenshots
scripts/            Icon generation, macOS/release packaging, upstream verification & UI boundary checks
vendor/winc/        Hash-verified WinC upstream core crates (preserving original LICENSE & NOTICE)
```

### Local Verification Gates

```sh
python3 scripts/winc_vendor.py verify
python3 scripts/check_ui_boundaries.py
python3 -m unittest discover -s scripts/tests -v
cargo fmt --all --check
cargo test --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
```

---

## Acknowledgements

Wisp stands on the shoulders of the following open-source projects:

* **[WinC](https://github.com/DEEIX-AI/Winc)** (Copyright 2026 Chenyme and DEEIX AI, [Apache-2.0](vendor/winc/LICENSE)) & **[cpui-render](https://crates.io/crates/cpui-render)** (Apache-2.0)
  * Wisp uses `cpui-render` for pure-Rust native CPU rendering and reuses WinC's Apache-2.0 core crates (`winc-core`, `winc-syntax`, `winc-emoji`) for text layout, specialized syntax rules, Myers diff, strict JSON formatting, and the clean dual-island desktop shell design.
  * Upstream snapshots and modifications are documented in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) and [vendor/winc/UPSTREAM.json](vendor/winc/UPSTREAM.json), with original [LICENSE](vendor/winc/LICENSE) and [NOTICE](vendor/winc/NOTICE) preserved intact.

* **[limn-hl](https://crates.io/crates/limn-hl)** (MIT)
  * Zero-dependency pure-Rust syntax highlighting engine powering Wisp's bounded whole-block highlighter across general-purpose programming and configuration languages.

* **[Heynote](https://github.com/heyman/heynote)** (by Jonatan Heyman, [MIT](https://github.com/heyman/heynote/blob/main/LICENSE))
  * Wisp's core product philosophy — a dedicated scratchpad built specifically for developers — is deeply inspired by Heynote, including multi-language block-based notes, inline live Math blocks, and developer-oriented quick text transforms.

---

## License

This project is licensed under the **[GNU General Public License v3.0 or later (GPL-3.0-or-later)](LICENSE)**. Third-party components retain their respective original licenses; see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

<p align="center">
  <sub>Crafted with ♥ by <a href="https://github.com/smileslove">smileslove</a></sub>
</p>

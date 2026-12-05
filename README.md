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
  <a href="THIRD_PARTY_NOTICES.md"><img src="https://img.shields.io/badge/License-MIT%20OR%20Apache--2.0-green?style=flat-square" alt="License" /></a>
  <a href="https://github.com/smileslove"><img src="https://img.shields.io/badge/Crafted%20by-smileslove-f472b6?style=flat-square&logo=github" alt="Author smileslove" /></a>
</p>

---

**Wisp** is a local-first, keyboard-first native desktop workbench built for developers. It lives quietly in your menu bar / system tray and appears instantly over any desktop or fullscreen Space with a global shortcut; once you're done jotting or copying, clicking away dismisses it automatically — or click the top-right pin to keep it always on top.

Unlike traditional note-taking apps, Wisp is designed around fragmented developer workflows: **multi-language code blocks inside a single note, live inline Math blocks, built-in zero-dependency offline code formatting across 15 languages, command-palette text transforms, 6 curated themes, and a Pro-grade Split / Unified text diff workbench** — all rendered natively in pure Rust with zero Electron, fast startup, and minimal memory footprint.

---

## Preview

### Dark Theme · Multi-Block Mixed-Language Notes & Live Math

<p align="center">
  <img src="assets/screenshots/workspace-dark.png" alt="Wisp Dark Workspace" width="100%" />
</p>

### Developer Toolbox · Pro-Grade Live Text Diff (Split / Unified)

<p align="center">
  <img src="assets/screenshots/tools-diff-light.png" alt="Wisp Text Diff Tool" width="100%" />
</p>

### Command Palette (`⌘K`) & Light Theme

<table>
  <tr>
    <td width="50%">
      <img src="assets/screenshots/command-palette-dark.png" alt="Wisp Command Palette" width="100%" />
      <p align="center"><sub>Command Palette: fuzzy search, live timestamp preview, and text transforms</sub></p>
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
  * Auto-hides on focus loss by default; toggle "Always on Top" anytime with the top-right pin button.
  * Single-instance file lock with IPC wake-up, launch-at-login support, and automatic session restore.

* **Multi-Block Mixed-Language Notes**
  * Each note is composed of seamless vertical blocks — assign a language per block or leave it on `Auto` for automatic detection (**31 languages** detected via a three-stage funnel engine, plus **70+ languages** for syntax highlighting).
  * Compact zero-gap block layout with customizable editor line height, block folding, reordering, one-click copy, quick delete, cross-block navigation, two-stage Select All (current block first, then all blocks), adaptive line numbers, and word wrap.

* **Built-In Pure-Rust Offline Code Formatting (`⇧⌥F` / `Shift+Alt+F`)**
  * Supports full-block and **selection-scoped** formatting with zero external CLIs, no network calls, and no heavy runtime dependencies across **15 languages**:
    * **Data**: JSON, JSONC (comments & trailing commas)
    * **Query**: SQL
    * **Brace-Family**: Java, C, C++, Go, Rust, JavaScript, TypeScript
    * **Markup**: XML, HTML, SVG
    * **Stylesheets**: CSS, SCSS, Less

* **6 Curated Built-In Themes**
  * Token-derived theme architecture shipping **3 Light themes** (`Light`, `Paper`, `Mist`) and **3 Dark themes** (`Dark`, `Charcoal`, `Slate`), switchable live from Settings.

* **Pure-Rust Live Math Blocks**
  * Switch any block to `Math` to evaluate line-by-line expressions with variable bindings, unit conversions (bytes / time), radix literals, and common math functions — with live inline results on the right.

* **Developer Toolbox · Pro-Grade Text Diff**
  * Dedicated toolbox view powered by a **Myers line-level + word-level** diff engine with live dual-pane editing, caret navigation, selections, IME input, and undo / redo.
  * Supports **Split / Unified** view switching, 3px status gutters, tinted line-number columns, `+/-` indicators, 45° diagonal filler stripes, collapsible unchanged context, diff hunk jumping (`F7` / `⌥↓`), syntax highlighting, and a clickable 12px overview minimap.

* **Command Palette & Quick Transforms (`⌘K` / `Ctrl+K`)**
  * Run frequent developer transforms on the active selection or block: JSON pretty / minify / escape, Base64 / URL encode & decode, live Unix timestamp ↔ local date preview, sort / dedupe / reverse lines, UUID generation, and more — all single-step undoable.

* **Local-First & Atomic Persistence**
  * All notes and settings live in your local application data directory, written atomically per block on a background thread. No accounts, no cloud lock-in.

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

Pushing a semantic version tag matching `Cargo.toml` (e.g. `git tag v0.1.0 && git push origin v0.1.0`) triggers GitHub Actions [release.yml](.github/workflows/release.yml) to build and publish three-platform archives with `SHA256SUMS.txt`:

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
cargo run -p wisp -- --preview target/preview-diff.png --scene tools-diff --light
cargo run -p wisp -- --preview target/preview-palette.png --scene palette
```

---

## Keyboard Shortcuts

| Action | macOS | Windows / Linux |
| :--- | :--- | :--- |
| Toggle floating window | Configurable in Settings (e.g. `⌥Space`) | Configurable in Settings |
| Open Command Palette | `⌘K` | `Ctrl+K` |
| New note | `⌘N` | `Ctrl+N` |
| New block | `⌘⇧N` | `Ctrl+Shift+N` |
| Format current block / selection | `⇧⌥F` | `Shift+Alt+F` |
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
├── wisp/           Desktop entry point, event loop, tray, global hotkeys, Diff/Math/Palette integration
├── wisp-core/      Block / Document / Workspace models, atomic persistence, and configuration
├── wisp-editor/    Ropey-based editing engine, selection, undo stack, and narrow diff adapter
├── wisp-syntax/    70+ language definitions, 31-language three-stage Auto detection, semantic tokens
├── wisp-format/    Pure-Rust offline formatter registry (JSON/JSONC, SQL, Brace, Markup, CSS — 15 languages)
├── wisp-tools/     Pure domain developer tools (Myers Diff, Math Block, Command Palette transforms)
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

* **[WinC](https://github.com/DEEIX-AI/Winc)** (Copyright 2026 Chenyme and DEEIX AI, [Apache-2.0](vendor/winc/LICENSE))
  * Wisp reuses and builds upon WinC's pure-Rust native rendering and editing primitives (`winc-render`, `winc-syntax`, `winc-core`, `winc-emoji`), including the Swash text pipeline, 70+ language syntax rules, Myers diff and strict JSON formatter kernels, and clean dual-island desktop shell design.
  * Upstream snapshots and modifications are documented in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) and [vendor/winc/UPSTREAM.json](vendor/winc/UPSTREAM.json), with original [LICENSE](vendor/winc/LICENSE) and [NOTICE](vendor/winc/NOTICE) preserved intact.

* **[Heynote](https://github.com/heyman/heynote)** (by Jonatan Heyman, [MIT](https://github.com/heyman/heynote/blob/main/LICENSE))
  * Wisp's core product philosophy — a dedicated scratchpad built specifically for developers — is deeply inspired by Heynote, including multi-language block-based notes, inline live Math blocks, and developer-oriented quick text transforms.

---

## License

First-party code in this repository is dual-licensed under **[MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE)** (`wisp-ui` is licensed under `Apache-2.0`). Third-party components retain their respective original licenses; see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

<p align="center">
  <sub>Crafted with ♥ by <a href="https://github.com/smileslove">smileslove</a></sub>
</p>

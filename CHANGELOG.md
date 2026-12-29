# Changelog

**English** | [简体中文](CHANGELOG.zh-CN.md)

All notable changes to **Wisp** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.3.4] - 2026-12-29

### Added
- **Layered Find Highlights & Smart Seed**: Added layered amber find-match highlights with a high-contrast outline on the active match across the main editor, Markdown live preview, and Content Comparison (`内容对比`); opening Find now automatically seeds from the active selection (up to 5,000 chars) or the word under the caret.
- **Status Bar Word Count**: Added CJK-aware word counting for plain text and Markdown blocks in the status bar with bounded scanning to preserve large-file performance.
- **Office-Compatible Markdown Table HTML Copy**: Added a one-click `Copy` (`复制`) button on the Markdown table toolbar that exports inline-styled HTML (preserving borders, header styling, alignment, and inline formatting for Word/Excel/Feishu/Notion) with a TSV plain-text fallback.
- **Markdown Intraword Subscripts & Superscripts**: Added intraword `~sub~` and `^sup^` rendering (e.g. `H~2~O`, `x^2^`) in Markdown live preview and table HTML export without interfering with `~~strikethrough~~`.
- **Chinese Font Aliases in Settings**: Displayed localized Chinese font aliases alongside system family names (e.g. `苹方-简 (PingFang SC)`, `微软雅黑 (Microsoft YaHei)`) and enabled Chinese keyword search in the font picker.
- **JSONC & AutoHotkey Syntax Highlighting**: Expanded highlighted language coverage from 83 to 85 languages via upstream WinC sync.

### Changed
- **WinC & Syntax Engine Sync**: Synchronized vendored WinC crates (`winc-core`, `winc-syntax`, `winc-emoji`) to upstream `aed4f076`, upgraded `limn-hl` to `0.10.2` (with doc-comment tag highlighting), mapped `TokenKind::Variant`, and adopted improved word-aligned inline diff, bracket matching/comment alignment, and large-file scanning.
- **Language-Aware Quote & Backtick Auto-Pairing**: Respected per-language single-quote and backtick pairing rules (avoiding unwanted pairing for Rust lifetimes, Markdown/plain-text apostrophes, and consecutive quotes/backticks).
- **Mermaid Flowchart Edge Label Avoidance**: Rendered flowchart edge labels in a second pass with collision avoidance against node boxes and neighboring edge labels.

### Fixed
- **Diff Cut Clipboard Guard**: Ensured Content Comparison (`内容对比`) writes cut text to the clipboard successfully before deleting text from the pane.
- **Regex Replace Capture Boundary**: Normalized numbered capture references followed by letters or underscores (such as `$1px` / `$1_ok`) into braced form (`${1}px`) across both `regex` and `fancy-regex` engines.
- **Cross-Platform CI**: Guarded `should_capture_direct_ime_insert` with `#[cfg(any(target_os = "macos", test))]` to resolve Windows `clippy` dead-code warnings.

## [0.3.3] - 2026-12-24

### Changed
- **WinC & Syntax Engine Sync**: Synchronized vendored WinC crates (`winc-core`, `winc-syntax`, `winc-emoji`) to upstream `f0e1e855` and upgraded `limn-hl` to `0.10.1` (mapping `Macro` tokens to `Function`).

### Fixed
- **macOS Chinese Punctuation & Direct IME Commits**: Hooked macOS `WinitView::insertText:replacementRange:` so non-ASCII direct commits without marked preedit text (such as Chinese `。`, `，`, `、`, `……`, `——`, `《》`, and the macOS Emoji picker) are no longer dropped by `winit 0.30`.
- **IME Preedit Overlap**: Shifted trailing characters, syntax runs, bracket highlights, whitespace/control markers, color swatches, and line annotations to the right during active IME composition in both the main editor and Content Comparison (`内容对比`) instead of overprinting behind a cover rectangle.
- **Language-Aware Auto-Indent**: Scoped smart Enter / Tab indentation rules to each block's effective language so plain text, Markdown, and math blocks no longer auto-indent after colons or code punctuation.
- **Inline TODO Editing**: Enabled direct click-to-position cursor editing inside active structured TODO items without exiting edit mode, plus full `ArrowLeft`/`ArrowRight`/`Home`/`End`/`Delete`/`Backspace` and `⌘` navigation/deletion support.
- **Content Comparison & Tools Font Zoom**: Allowed `⌘/Ctrl + Mouse Wheel` and trackpad pinch gestures to zoom editor font size across Content Comparison (`内容对比`) and all developer tools, aligned the font size ceiling with the main editor (`10..=32`), and scaled line-number gutters proportionally.
- **Mermaid & Cross-Platform Hardening**: Clamped Mermaid flowchart arrow spans (`1..=16`), fell back to source when a flowchart edge targets a subgraph id, and fixed a Windows-only `clippy` warning in the updater.

## [0.3.2] - 2026-12-19

### Added
- **VS Code / GitHub Style Content Comparison (`内容对比`)**: Renamed the Diff tool to **Content Comparison (`内容对比`)**, redesigned the palette with calm row tints + crisp high-contrast rounded word-diff pills (removing bottom underlines that clashed with `_`), zero-width insertion/deletion markers, split two-column overview ruler marks (old/removed red on the left, new/added green on the right), and pill-styled pane action buttons.
- **Full Mouse Selection & Context Menu in Diff**: Added click-and-drag character selection with edge auto-scroll, double-click word select, triple-click line select, line-gutter selection, a dedicated selection-aware Diff right-click menu (`Copy Selection`/`Copy All`, `Cut`, `Paste`, `Delete`, `Select All`, `Clear`, `Undo`/`Redo`), and safe single-line cut when no selection exists.
- **Toggle Case Shortcut (`⌘⇧U` / `Ctrl+Shift+U`)**: Synchronized `vendor/winc` to upstream `7c660e16` (zero new dependencies) and wired `winc-core::Case::Toggle` for one-keystroke uppercase/lowercase toggling on the selection or word at caret.
- **KaTeX / MathML / MathJax HTML Paste**: Pasting rich HTML containing math formulas from web pages or AI chats into Markdown blocks now converts `<annotation encoding="application/x-tex">` and `<script type="math/tex">` into clean `$...$` / `$$...$$` while skipping duplicate `.katex-html` spans.
- **Background Folder Diff & Large-File Guard**: Recursive folder comparison now runs asynchronously on a background thread with generation-based stale-result cancellation, and files larger than 32 MiB use head+tail sampling to prevent blocking on huge archives/media.

### Changed
- **Markdown Editing & Preview Polish**: Drawn selection highlights underneath `⌘F` find matches so search hits stay legible inside selections, added `Tab` indentation for Markdown list items, and automatically padded short Markdown table rows on `Tab` navigation.
- **Frame-Level Rendering & Memory Optimizations**: Added bounded FIFO cross-frame caches for prepared Markdown preview layouts and word-wrap layouts, eliminated unnecessary offscreen syntax highlighting in Diff, switched `ShellState::pointer_moved` to hover-change redraw filtering, capped Markdown image cache memory at 64 MiB with FIFO eviction, and upgraded workbench column hit-testing to O(log L) binary search.
- **Codebase Modularization**: Split monolithic UI/model files (`diff.rs`, `settings.rs`, `state.rs`, `model/mod.rs`) into cohesive submodules for long-term maintainability.

### Fixed
- **Crash, Panic & Security Hardening**: Fixed UTF-8 char-boundary panics in Markdown preview hit regions, HTML table paste, and `strip_ansi_codes`; bounded JS/TS nested template literal lexing depth, SQL formatter output size/indent depth, `brace`/`css` lookahead scans, JSONPath node expansion, regex long-line O(N²) highlighting, and `ImageReader` decompression limits.
- **Updater Deadlock, Restart Race & Windows Hardening**: Released the single-instance file lock before relaunching the updated binary, prevented `curl` stderr pipe deadlocks and 40s shutdown hangs, enforced HTTPS and safe single-component paths, required SHA-256 for automatic in-place installs, avoided `cmd /C start` shell injection on Windows, and added high-contrast Windows/Linux tray icon rendering.
- **Persistence, Focus & IME Fixes**: Persisted pinned tab state (`Document.pinned`) and workspace/block timestamps, validated `workspace_id` single-component paths, preserved active indices on earlier item removal, fixed Find/Replace IME preedit argument order and double caret, routed IME preedit for Rename/Find/Todo inputs, enforced Markdown read-only lock across context menus and block actions, and synced tab/collapse session state during autosave.

## [0.3.1] - 2026-12-18

### Added
- **Multimodal Diff — Files, Images, Folders & Binary Hex**: Drag and drop any file or folder into Wisp to compare automatically (dropping two items pairs left & right automatically):
  - **Text & Code Files**: Infers syntax highlighting from file extension and displays filenames in pane headers, plus one-click **JSON Key Sort** for semantic JSON/JSONC comparison.
  - **Image Comparison (`PNG / JPEG / WebP / GIF / BMP`)**: Automatically switches to a dedicated image diff view with **Side-by-Side**, interactive **Curtain Slider**, and **Pixel Diff Heatmap** modes (showing changed pixel count, percentage, and checkerboard transparency).
  - **Folder Comparison**: Recursively scans two directories (skipping `.git`, `target`, `node_modules`, `.DS_Store`, `__pycache__`) with streaming 64 KiB byte comparison, filterable change list, one-click drill-down into any file diff, and a **`← 返回目录`** return button.
  - **Binary Fallback**: Arbitrary binary files display file size, magic-byte type detection, SHA-256 checksum, and a 16-byte-per-row Hex + ASCII dump.
- **Pro Diff Editing & Navigation Upgrade**: Added similarity-based line pairing inside hunks (preventing comment insertions from misaligning modified lines), one-click bidirectional hunk merge (`←` / `→`, undoable), one-click **Format Both** sides, **Copy Pane** & **Copy Git Unified Patch**, stateful cross-line syntax highlighting with a clickable language picker, in-Diff `⌘F` find highlighting, per-segment collapsed context expansion, draggable center splitter (double-click to reset), and soft word wrap with horizontal scrolling + scrollbar when unwrapped.
- **Silent Launch at Login (`--hidden`)**: Added `--hidden` background startup flag; Launch at Login on macOS, Linux, and Windows now starts Wisp silently in the background without popping up the window until summoned via hotkey or tray/Dock.
- **Math Block Trailing `=` Evaluation & `Tab` Completion**: Expressions ending with `=` (e.g. `1 + 1 =`, `2.5 GB in MB =`, `sum =`) now evaluate live without duplicating `= `, and pressing `Tab` inserts the result directly into the note as an undoable edit.

### Changed
- **6 Original Wisp Aurora App Icons**: Redesigned all 6 selectable app icons around Wisp's signature sweeping satin-ribbon gradient `W` (`极光夜`, `液态玻璃`, `落日熔金`, `晨雾白`, `星云紫`, `北境极光`).
- **Enhanced Auto Language Detection**: Improved automatic detection for relaxed/truncated JSON/JSONC, CLI/shell commands (`curl`, `git`, `docker`, `kubectl`, etc.), AI-style Markdown lists with inline formatting, and short/CJK-commented SQL with zero prose false positives.

### Fixed
- **Markdown Live-Preview Line Wrapping**: Fixed premature CJK + ASCII mixed-text wrapping that left excessive trailing whitespace on the right.
- **Notes ↔ Tools Scroll Position Memory**: Switching to the Developer Toolbox (such as Diff) and back to Notes now preserves both Notes and Tools scroll positions instead of resetting them to the top.
- **Cross-Platform CI & Windows Hardening**: Fixed Linux/Windows `-D dead_code` clippy failures on macOS-only icon PNG helpers and Windows `autostart.rs`, suppressed console window flashes (`CREATE_NO_WINDOW`) for Windows autostart `reg` calls, and cleared Diff drag states when the pointer leaves the window.

## [0.3.0] - 2026-12-16

### Added
- **Uniform-Height Markdown Live Preview & In-Place Editing**: Added real-time Markdown rich preview with uniform line-height grid alignment, crisp `H1`–`H6` heading badges, clickable task checkboxes, direct table cell editing with column sorting (`↑`/`↓`) and quick row/column insertion & deletion, fenced code block copy button with in-place `✓` feedback, read-only preview lock toggle, two-stage `⌘A` selection (code block body → full block → whole note), `⌘F` find highlighting in preview, and cross-document / preview-source scroll position memory.
- **Pure-Rust Native Mermaid Diagrams**: Added zero-WebView CPU vector rendering for ```` ```mermaid ```` code blocks inside Markdown live preview — supporting `flowchart`, `stateDiagram`, `sequenceDiagram`, `pie`, `classDiagram`, `erDiagram`, `mindmap`, `gitGraph`, and `gantt`. Click any diagram to reveal editable source; move the caret away to restore the rendered graphic.
- **Markdown Clipboard & Authoring Boost**: Pasting rich HTML from browsers or docs into a Markdown block automatically converts it to clean Markdown (`⌘⇧V` / `Ctrl+Shift+V` pastes plain text); pasting screenshots encodes them as bounded inline PNG Base64 Data URIs with live Base64 image preview; added smart Enter continuation for lists, tasks, and quotes in both preview and source modes, plus GFM `:emoji:` shortcode rendering.
- **Interactive Inline Color Picker**: Clicking any inline `#hex`, `rgb()`, or `rgba()` swatch opens a floating HSVA color picker popover (SV gradient pad, Hue rainbow slider, Alpha checkerboard slider, presets, and HEX/RGB/RGBA format switch) that writes back to source as a single undoable edit.
- **Pinned Tabs, Shared Search History & 6 Original App Icons**: Added pinned document tabs (grouped left, protected from Close Others / Close to Right), `↑`/`↓` search & find history with draft preservation, and 6 original Wisp app icon palettes (folded note page + 4-point spark) switchable live in **Settings → Appearance** (macOS Dock & Cmd+Tab updated immediately).
- **Editor & Tooling Refinements**: Added contextual `Tab` alignment at line start, consecutive `Backspace`/`Delete` undo coalescing, an invisible control character badge toggle (`ZWSP`, `BOM`, `NBSP`, `BIDI`, etc.), block-wide lexical rainbow brackets with a Settings toggle, `fancy-regex` fallback in the Regex Tester for lookarounds (`(?=...)`, `(?<=...)`) and backreferences (`\1`), and bounded automatic panic logging to `crash.log`.

### Changed
- **License Switched to `GPL-3.0-or-later`**: Re-licensed Wisp to `GPL-3.0-or-later`, synchronized vendored WinC crates (`winc-core`, `winc-syntax`, `winc-emoji`) to upstream `9d838c06` (adding 50+ `limn-hl` grammars, incremental cache fixes, and wide-char advance layout fixes), and upgraded `cpui-render` to `0.3.0`.

### Fixed
- **macOS Space Switching**: Replaced `CanJoinAllSpaces` with `MoveToActiveSpace` so switching macOS Spaces or displays never unexpectedly pulls Wisp along, while the global hotkey still summons Wisp cleanly to the active Space.
- **Multi-Byte UTF-8 Slicing Hardening**: Fixed a multi-byte UTF-8 boundary panic in inline color swatch scanning (`color_swatch.rs`) and `unicode_unescape` (`wisp-tools/src/codec.rs`), and added boundary guards across syntax highlighting and JSONC formatting.

## [0.2.2] - 2026-12-12

### Added
- **Built-In Update Checker, In-App Installer & What's New Modal**: Added a lightweight background update checker (24h throttled auto-check + manual trigger from Settings and system tray), real-time download progress with SHA-256 verification, cross-platform safe in-place installation & restart (macOS `.app` atomic swap, Windows rename-and-swap, Linux writable atomic swap with browser fallback), subtle status-bar update badges, and an automatic post-upgrade **"What's New"** release-notes modal powered by bundled changelogs and CI-generated `latest.json`.
- **Standalone JSON Workbench (`Tools → JSON 工具箱`)**: Added a dedicated dual-pane JSON utility featuring live validation with line/column diagnostics, relaxed JSON repair (comments, single quotes, unquoted keys, trailing commas, Python literals), 2-space/4-space/Tab/compact formatting with recursive key sorting, Escape/Unescape/Deep nested JSON expansion, pure-Rust JSONPath live querying, local typed model codegen (**TypeScript**, **Rust `serde`**, **Go**, **Java**, **Python `@dataclass`**), and one-click save-as-note.
- **Double-Click Top-Bar Tab Inline Rename & Tab Context Menu**: Double-click any open tab in the top bar to rename notes inline with full IME support; right-click any tab for `重命名`, `复制笔记`, `关闭标签`, `关闭其他标签`, `关闭右侧标签`, and `删除笔记`.
- **Lightweight Note Delete Undo Banner**: Deleting a note keeps an in-memory snapshot (up to 20) and shows an 8-second floating bottom undo banner (`撤销` or `⌘Z` / `Ctrl+Z`) that cleanly restores the note and its blocks.
- **Smooth Drag-Reorder Animations & macOS Dock Icon Toggle**: Added spring-like neighbor slide and drop-settle animations when dragging top-bar tabs or sidebar notes, plus an instant **Show Dock Icon** toggle in **Settings → General** on macOS.

### Changed
- **Redesigned Text Processing Workbench**: Replaced ad-hoc SQL/JSON join presets with a structured 4-row pure-text pipeline: **Cleaning & Formatting** (trim, remove empty, collapse spaces, strip ANSI codes, dedent common indentation, aligned line numbers), **Line Dedupe & Sorting** (unique, duplicates-only, A→Z, Z→A, natural numeric order, reverse), **Case & Identifier Styles** (`UPPER`, `lower`, `camelCase`, `snake_case`, `PascalCase`, `kebab-case`, `CONSTANT`), **Literal Line Filter & Find/Replace** (`Aa` case sensitivity), and live line/word/char/byte statistics.

### Fixed
- **macOS Window Traffic Lights Alignment**: Attached a native Unified `NSToolbar` (with no baseline separator) so macOS traffic lights align cleanly with the 40pt top-bar center and window corner inset.
- **SQL `CREATE TABLE` `COMMENT` Alignment**: Improved column comment alignment and common SQL clause formatting in the bundled offline SQL formatter.

## [0.2.1] - 2026-12-11

### Added
- **Whole-Block Syntax Highlighting & 12 New Languages (`limn-hl 0.9.0`, MIT)**: Upgraded general-language highlighting to a bounded whole-block engine with automatic lazy line-by-line fallback for oversized blocks and specialized formats, expanding total supported languages to **83** (adding Nginx, Caddyfile, Prisma, Justfile, CUE, jq, KDL, Solidity, Git Attributes, CODEOWNERS, Cangjie, and GLSL).
- **Color Swatches, Boundary Whitespace & Caret Blink Controls**: Added inline color swatch previews under `#hex` / `rgb()` / `rgba()` literals, optional leading/trailing whitespace markers, and a caret blink toggle in **Settings → Editor** (static caret also stops periodic wakeups).
- **Tab & Sidebar Drag-to-Reorder + Top-Bar Wheel Switching**: Fixed top-bar tab drag reordering, added independent drag-to-reorder for notes in the sidebar, and enabled mouse-wheel / trackpad tab switching over the top bar.
- **Editor & Search Ergonomics**: Added CJK/Latin word boundary navigation, single-punctuation word crossing, paragraph jump/select (`⌥[` / `⌥]` and `⇧⌥[` / `⇧⌥]`), block comment toggling (`⇧⌥A` / `Shift+Alt+A`), empty-line commenting, string-prefix quote auto-pairing (`f""`, `r""`, `rb""`), multiline & tab-preserving Find/Replace (`⌥↵` for newline), and $O(1)$ status-bar selection character/line counts.
- **Native Window Polish**: Synchronized native OS window theme appearance with the active Wisp theme and added empty titlebar double-click to maximize/restore.

### Changed
- **Rendering Backend Migrated to `cpui-render 0.2.1` (`Apache-2.0`)**: Replaced vendored `winc-render` with `cpui-render 0.2.1` and upgraded the `vendor/winc` core snapshot to `d970d730` (keeping Wisp strictly `MIT OR Apache-2.0`).
- **Natural Multi-Monitor Window Layering**: Removed unconditional auto-hide on focus loss when unpinned — unpinned windows now use normal OS window z-order so clicking an app on another monitor keeps Wisp visible, while clicking an app on the same screen covers it naturally; pressing the global hotkey refocuses or hides Wisp cleanly.

### Fixed
- **Adjacent Block Contrast & Active Indicator**: Enhanced alternating block contrast, subtle hairline separators, and the active-block accent bar across all 6 light and dark themes.
- **External & Network Volume Save Resilience**: Added tolerant `fsync` fallback for `ENOTSUP` / `EINVAL` errors on external drives, FUSE mounts, and network shares without masking real disk errors.

## [0.2.0] - 2026-12-06

### Added
- **Structured Time-Grouped Todo Blocks (`Todo`)**: New block mode (`+ 待办块` or language `Todo`) that automatically groups items by creation date into **Today / Yesterday / Earlier**, sinks completed items to the bottom of each bucket, pins a top add bar with full IME support, supports inline editing, bucket filtering, **"Move to Today"** for earlier open items, two-step confirmation for item deletion and clearing completed items, clean Markdown bidirectional migration, and search indexing limited to task text.
- **Expanded Developer Toolbox (7 Built-In Utilities)**: Added **Text Processing** (dedupe, sort, clean, SQL/JSON join), **Codec & Hash** (Base64, URL, Unicode, Hex, hashes), **Time & Cron** (timestamp conversion & Cron trigger preview), **JWT Inspector**, **URL Parser**, and **Regex Tester** alongside Pro Text Diff.
- **Editor Highlighting & Coding Ergonomics**: Added rainbow brackets, matching bracket highlighting, same-word selection highlighting, language-aware line comment toggling (`⌘/` / `Ctrl+/`), unified indentation & selection auto-wrapping, and keyboard / wheel / pinch editor font zoom.
- **Appearance Mode & Theme Preview Cards**: Added **Follow System / Light / Dark** appearance mode with live mini window preview cards for all 6 themes, plus a new **General** settings category organizing window and startup controls.

### Changed
- **Streamlined Block & Shell Interactions**: Replaced the Command Palette modal with a focused per-block context menu, removed floating up/down block reorder buttons and persistent bottom-left status notices, and enabled Backspace to remove empty blocks.
- **Toolbox Sidebar Cleanup**: Removed the outdated upcoming-tools footnote now that Regex, JWT, and Cron are built in.

### Fixed
- **Selection, Alignment & Formatting Polish**: Eliminated the left selection gap between text and the line-number gutter, rendered multi-line and Select All highlights as seamless full-width bands, unified line-number and editor baseline alignment, aligned `+ New block` geometry with single-line blocks, preserved the active appearance mode when picking a theme card, and improved SQL comment detection and `CREATE TABLE` multi-column formatting.

## [0.1.0] - 2026-12-05

Initial public release of **Wisp** — a local-first, keyboard-first pure-Rust native developer scratchpad & workbench for macOS, Windows, and Linux.

### Added
- **Floating Scratchpad & System Tray**: Instant global hotkey summon/dismiss (including over macOS fullscreen Spaces), auto-hide on focus loss, "Always on Top" pin toggle, single-instance IPC wake-up, launch-at-login, and session restore.
- **Multi-Block Mixed-Language Notes**: Seamless zero-gap vertical blocks inside a single note with folding, reordering, one-click copy, quick delete, cross-block navigation, two-stage Select All, adaptive line numbers, word wrap, and customizable editor line height.
- **Syntax Highlighting & Auto Language Detection**: 70+ language syntax highlighting powered by a three-stage funnel auto-detection engine supporting 31 languages.
- **Built-In Pure-Rust Offline Code Formatting (`⇧⌥F` / `Shift+Alt+F`)**: Zero external CLI dependencies across **15 languages** (full-block & selection-scoped):
  - Data: JSON, JSONC (comments & trailing commas)
  - Query: SQL
  - Brace-Family: Java, C, C++, Go, Rust, JavaScript, TypeScript
  - Markup: XML, HTML, SVG
  - Stylesheets: CSS, SCSS, Less
- **6 Curated Themes**: Token-derived theme architecture with 3 Light themes (`Light`, `Paper`, `Mist`) and 3 Dark themes (`Dark`, `Charcoal`, `Slate`).
- **Live Math Blocks**: Pure-Rust line-by-line evaluator supporting variable bindings, byte/time unit conversions, radix literals, and common math functions with inline results.
- **Developer Toolbox — Pro Text Diff**: Myers line-level + word-level diff engine with Split / Unified views, live dual-pane editing, IME support, undo/redo, collapsible context, hunk navigation (`F7` / `⌥↓`), syntax highlighting, and clickable overview minimap.
- **Command Palette (`⌘K` / `Ctrl+K`)**: Fuzzy search with single-step undoable transforms (JSON pretty/minify/escape, Base64/URL encode & decode, live timestamp ↔ local date preview, line sort/dedupe/reverse, UUID generation).
- **Local-First Atomic Persistence & Cross-Platform Releases**: Background per-block atomic writes plus automated GitHub Actions packaging for macOS (Apple Silicon & Intel), Windows (x64), and Linux (x64).

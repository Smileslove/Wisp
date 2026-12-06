# Changelog

**English** | [简体中文](CHANGELOG.zh-CN.md)

All notable changes to **Wisp** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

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

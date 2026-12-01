# Third-party source notices

## Winc

Jotray includes code from [Winc](https://github.com/DEEIX-AI/Winc),
revision `d92e169e1ad59ee0512ce444d9adfd29a1ac541d`.

Copyright 2026 Chenyme and DEEIX AI.
Licensed under the Apache License, Version 2.0.

- `vendor/winc/crates/winc-core/`, `vendor/winc/crates/winc-syntax/`,
  `vendor/winc/crates/winc-render/`, and `vendor/winc/crates/winc-emoji/`
  retain the original source files and crate manifests without modification.
- `vendor/winc/Cargo.toml` is a reduced workspace manifest written for Jotray.
- `crates/jotray-syntax/` is Jotray's host adapter around the unmodified
  `winc-syntax` API. It supplies stable language identities, bounded Auto
  detection, and theme-independent semantic tokens; it is not a copied fork of
  the upstream lexer.
- `crates/jotray-format/` contains Jotray's dual-licensed provider boundary and
  a thin adapter that calls the unmodified Apache-2.0 `winc-core` strict JSON
  formatter. WinC transaction types remain private to that adapter.
- The themes, dimensions, icon drawing functions, shell layout, and settings panel in
  `crates/jotray-ui/` adapt the corresponding Winc application code for a
  block-based notepad. Source and modification notices appear in those files.

The original [LICENSE](vendor/winc/LICENSE) and [NOTICE](vendor/winc/NOTICE)
are included. Preserve both when distributing the included Winc code.
The upstream NOTICE describes Windows terminal components that this reduced
source import does not include.

Winc's product logo, terminal, Git client, remote editing backend, updater,
and release infrastructure are not included in this import.

## dprint formatter libraries

Jotray links the following unmodified dprint Rust crates as Cargo dependencies:

- `dprint-core` 0.67.4
- `dprint-plugin-typescript` 0.95.15
- `dprint-plugin-markdown` 0.19.0
- `dprint-plugin-toml` 0.7.0

Copyright the dprint contributors. Licensed under the MIT License.

Only the native formatting APIs are used. Jotray does not bundle the dprint CLI,
Wasm plugins, network installer, project configuration loader, or dprint branding.
These dependencies provide offline formatting for JavaScript/TypeScript, Markdown,
and TOML blocks behind Jotray's own provider and transaction boundaries.
Their transitive Cargo dependency graph contains additional permissively licensed
libraries (including Apache-2.0 components in the SWC parser stack). Release
packaging must generate and include a complete dependency license inventory;
the short source notice above is not a substitute for that distributable report.

The source snapshot is identified in
[UPSTREAM.json](vendor/winc/UPSTREAM.json). The integration layout and development
commands are described in [README.md](README.md).

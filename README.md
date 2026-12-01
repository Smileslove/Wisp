# Jotray

一个本地优先的速记桌面应用。功能方向参考 Heynote，当前阶段复用
WinC 的原生 Rust 渲染框架、页面结构与语法规则，优先稳定 UI 接口、组件边界和上游升级路径。

## 运行

需要 Rust 工具链。工作区声明最低 Rust 1.89，CI 与本次本机验证都包含 Rust 1.89。

```sh
cargo run -p jotray
```

笔记和配置由应用自动保存在系统的应用数据目录，用户无需选择文件夹：

| 系统 | 默认目录 |
|---|---|
| macOS | `~/Library/Application Support/Jotray/` |
| Windows | `%LOCALAPPDATA%\Jotray\` |
| Linux | `$XDG_DATA_HOME/jotray/`，未设置时为 `~/.local/share/jotray/` |

首次使用 Jotray 目录时，如果目录不存在或完全为空，会依次检查旧的系统应用数据
目录 `Fleek`（Linux 为 `fleek`）和 `~/.fleek/`，复制第一个非空目录中的笔记和配置。
原目录和文件格式保持不变。Jotray 目录已有内容时优先使用，不合并或覆盖旧库；
找到旧库后若迁移或加载失败，会报错并允许重试，不会跳过错误启动空笔记库。

开发时可指定独立目录；指定后不触发默认目录迁移：

```sh
cargo run -p jotray -- --data-dir /tmp/jotray-demo
```

生成使用实际渲染器绘制的示例页面，不读取或写入个人笔记：

```sh
cargo run -p jotray -- --preview target/jotray-dark.png
cargo run -p jotray -- --preview target/jotray-light.png --light
```

预览默认使用 2× 像素密度；可用 `--scale 1`、`--width 640 --height 420` 检查普通和紧凑窗口。
也可加 `--scene search`、`settings-appearance`、`settings-editor`、`settings-shortcuts`、
`settings-search`、`settings-fonts`、`language-menu`、`line-ending-menu`、`indent-menu` 或 `closed-tabs`
检查展开的控件和空页面；原有 `settings-menu` 名称仍可预览设置的外观页。
预览可用 `--ui-size 18 --editor-size 16` 检查不同字号，或用 `--ui-font NAME`、
`--editor-font NAME` 指定本机字体；这些参数只作用于预览，不读写笔记配置。

## 基本操作

| 操作 | macOS | Windows / Linux |
|---|---|---|
| 新建笔记 | ⌘N | Ctrl+N |
| 新建块 | ⌘⇧N | Ctrl+Shift+N |
| 收起 / 展开侧栏 | ⌘B | Ctrl+B |
| 撤销 / 重做 | ⌘Z / ⌘⇧Z | Ctrl+Z / Ctrl+Shift+Z |
| 保存 | ⌘S | Ctrl+S |
| 全部笔记搜索 | ⌘F | Ctrl+F |
| 关闭当前标签 | ⌘W | Ctrl+W |
| 重开上一个标签 | ⌘⇧T | Ctrl+Shift+T |
| 打开设置 | ⌘, | Ctrl+, |

左上角的笔记 / 搜索图标切换平铺笔记列表与全部笔记搜索。应用自动管理一个本地笔记库，
无需选择项目或打开文件夹；新建笔记使用顶部标签栏的加号或快捷键。
标签可关闭、拖动排序；关闭只改变显示，侧栏仍保留笔记，
重新打开后保留本次运行的撤销历史。全部关闭时会显示可恢复的空页面。

笔记块以轻微交替底色和全宽细线区分，每块行号从 1 开始，行号栏按笔记中的最大行数
自适应宽度。正文和块内留白都可点击，空块保留一行编辑高度；当前块的语言显示在底部状态栏。

底部语言、LF / CRLF 和缩进都是可操作菜单；换行转换可撤销，缩进设置同时影响
Tab 插入和显示宽度。状态栏最左侧的设置按钮打开 WinC 风格的双栏设置面板，
紧邻的主题图标可直接切换深浅配色；正常保存不显示状态文字，异常时保留提示。
侧栏分隔线可拖动调宽。
搜索按原文区分大小写，每条匹配行显示一次，最多展示 100 条，点击或 Enter 跳转。

设置先提供外观、编辑器和快捷键三页。外观可设置主题、侧栏显示、界面字体和字号（10–24）；
编辑器可独立设置正文字体和字号（10–32）、行号和缩进。设置立即生效并自动保存，
界面字号同步调整标签、侧栏、状态栏及设置面板的布局。
字体选择器可搜索本机已安装字体，编辑器优先列出等宽字体；选择默认项可恢复原有样式。
字体目录在打开设置后由后台读取；配置中的字体不存在时自动回退，中文和 emoji 继续使用字体回退链。
设置搜索可跨分类查找，快捷键列表与实际按键处理共用一份定义。
面板支持 Tab / Shift+Tab 切换焦点、Enter / 空格操作控件、Esc 关闭；
面板内的 ⌘F / Ctrl+F 聚焦设置搜索。快捷键目前用于查看，尚不支持自定义或全局呼出。

编辑器使用 `Shift+Alt+F`（macOS 为 `⇧⌥F`）格式化内容：没有选区时处理当前块；
有选区时只处理格式化器明确支持的完整片段，无效选区不会退回整块格式化。当前 provider 为：

| 语言 | 实现 | 当前块 | 选区 | 说明 |
|---|---|---:|---:|---|
| JSON | WinC 严格 JSON（内置） | 是 | 是 | 遵循缩进和换行设置 |
| JavaScript / JSX | dprint TypeScript formatter（内置） | 是 | 否 | 标准 JS 解析失败时以固定 JSX 方言重试，支持 `mjs` 提示 |
| TypeScript / TSX | dprint TypeScript formatter（内置） | 是 | 否 | 标准 TS 解析失败时以固定 TSX 方言重试，不读取文件名 |
| Markdown | dprint Markdown formatter（内置） | 是 | 否 | 保留围栏代码内容，不递归改写代码块 |
| TOML | dprint TOML formatter（内置） | 是 | 否 | 使用普通 TOML 规则，不套用 Cargo.toml 约定 |
| Rust | 本机 `rustfmt` | 是 | 否 | 遵循缩进和换行设置，固定使用 Rust 2021 |
| Go | 本机 `gofmt` | 是 | 是 | 使用 gofmt 的标准 Tab 排版，保留 Jotray 换行风格 |

Auto 识别和手动选择都经过同一 provider 注册表；用户手动选择的语言始终优先。
JavaScript、TypeScript、Markdown 和 TOML 直接链接 dprint 的原生 Rust formatter，随 Jotray
离线提供，不要求用户安装 dprint，不启动 CLI/Wasm，也不读取项目配置或访问网络。
`rustfmt` / `gofmt` 仅在支持安全进程组监管的 Unix 平台注册，必须已经安装并位于绝对
`PATH` 目录中；Jotray 不下载工具、不调用 Shell。Windows 启用全部内置 provider，
但暂不注册外部 Rust / Go provider。
外部工具在隔离的临时目录和清理后的环境中运行，固定超时 3 秒，并限制输出和诊断大小。

格式化在单独线程执行并作为一次编辑事务写入，因此可一次撤销；若正文、语言或格式设置已改变，
旧结果会被丢弃，不会覆盖更新的输入。交互格式化输入限制为 4 MiB，provider 结果限制为
16 MiB，并统一校验编辑范围和原文；为约束内置解析器的交互耗时，dprint provider 的单块
输入上限进一步收紧为 1 MiB。新增的内置 provider 第一版只处理完整块，避免范围格式化越界
改写上下文；JSON 与 Go 继续保留经过验证的选区格式化。dprint 原生 API 为同步调用，Jotray
将其放在后台格式化线程，并在调用前后检查取消；执行中的单次原生调用不能被强制中断。

输入后自动在单个后台线程保存，只写改动的块正文；未修改的块文件保持不变。
保存期间继续编辑不会被旧保存结果标记为已保存。退出会等待最新内容保存，
失败时保留窗口和未保存状态，便于重试或复制。每个文件采用原子替换；工作区的
多份文件并不构成一个事务。

## 结构

```text
crates/jotray/          窗口事件、应用状态、保存与启动入口
crates/jotray-ui/       WinC 风格布局、主题、控件绘制与命中
crates/jotray-core/     笔记、块、工作区和本地存储
crates/jotray-editor/   Ropey 文本编辑与撤销/重做
crates/jotray-syntax/   WinC 语法规则的宿主适配、语言身份与有界 Auto 检测
crates/jotray-format/   格式化 provider 契约、内置 dprint/WinC 适配与安全外部工具代理
vendor/winc/            原样引入的 winc-core、winc-syntax、winc-render、winc-emoji
```

界面采用 WinC 的侧栏卡片、文档胶囊标签、编辑卡片和状态栏，编辑区承载连续笔记块。
渲染使用 Swash 与 CPU 合成；macOS 使用 IOSurface，其他平台使用 softbuffer。
构建不需要 `doc/` 中的参考项目。

UI 通过 `UiModel` / `TextLines` 只读契约获取显示信息，由应用 `ui_bridge` 适配真实数据。
`jotray-ui` 不依赖笔记存储或 Editor；应用模型也不引用 UI 类型。侧栏、标签、编辑区、
状态栏和菜单各有组件，缓存集中维护。渲染调用收在 UI backend，语法调用只收在
`jotray-syntax`，格式化调用只收在 `jotray-format`；应用、编辑器和 UI 组件不直接依赖
上游 WinC 类型。

扩展显示数据和交互时，从 [只读 UI 契约](crates/jotray-ui/src/view.rs) 和
[语义动作](crates/jotray-ui/src/actions.rs) 开始，由
[应用桥接层](crates/jotray/src/ui_bridge.rs) 提供真实数据；绘制控件放在对应的
[组件模块](crates/jotray-ui/src/components/)，上游 API 差异集中在
[WinC 渲染适配层](crates/jotray-ui/src/backend/)。

`jotray-syntax` 以固定 WinC 目录中的 71 个语言规则为真源，并为缓存暴露稳定的
`Copy + Eq + Hash` 语言身份。逐行 API 使用字符下标的语义 token，显式接收并返回跨行状态；
CSV/TSV 使用引号感知的分列规则。Auto 只检查有界内容样本，手动语言选择始终由调用方优先保留。
笔记块没有文件名或路径：语言提示只解析正式语言 ID、显示名称和已发布的历史兼容别名，
笔记标题、内部存储文件名以及 `README.md`、`src/main.rs` 等文件名形式都不会参与语言推断。
WinC 的文件名识别能力保留在未修改的 vendor 源码中，但不接入 Jotray 的块模型。
主题与颜色映射由渲染层决定，不进入词法器。

WinC 的固定提交与文件校验值保存在 [来源清单](vendor/winc/UPSTREAM.json)。
四个原样 crate 使用同一固定提交和校验清单。升级工具 `scripts/winc_vendor.py` 提供
`verify`、`import`、`apply` 三个命令；
`import` 从本地上游仓库的完整提交号生成独立候选，`apply` 校验后备份并替换当前版本。
各命令的参数可通过 `--help` 查看。上游渲染优化与新增 UI 特性分别评估和接入。

本阶段已补齐常用壳层控件、基本编辑和本地保存；全局快捷键呼出、托盘常驻、
正则搜索/替换、通用与备份设置、Heynote 计算块和跨块编辑仍属于后续工作。
标签打开状态/排序、撤销历史以及空块尚未插入换行时的 LF/CRLF 偏好仅在本次运行保留；
笔记正文、语言、实际换行与全局编辑器和外观设置会保存。
当前长单行超出编辑区会被裁切，自动换行与横向滚动留待编辑功能阶段完善。

## 开发检查

开发工具需 Python 3.11+，普通应用构建仍只需要 Rust。

```sh
python3 scripts/winc_vendor.py verify
python3 scripts/check_ui_boundaries.py
python3 -m unittest discover -s scripts/tests -v
cargo fmt --all --check
cargo test --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --manifest-path vendor/winc/Cargo.toml
```

`.github/workflows/ci.yml` 配置了 macOS、Linux、Windows 检查；配置存在不代表三平台已完成实测。
第三方源码许可证见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。

`doc/`、`docs/`、`AGENTS.md`、`CLAUDE.md`、`DESIGN.md`、`.codex/` 和 `.claude/`
仅供本地参考或 Agent 工作使用，不纳入版本控制，也不是构建所需文件。
编译产物、性能采样结果和临时预览请放在 `target/` 等已忽略目录中。

性能探针使用 release 构建，所有笔记都在内存或临时目录内：

```sh
cargo run -p jotray --release --example render_bench
cargo run -p jotray --release --example save_bench
cargo build -p jotray --release
python3 scripts/native_smoke.py target/release/jotray --output target/native-smoke.json
```

`render_bench` 使用相同的离屏渲染路径，覆盖小笔记、多行、多块与长单行；
`save_bench` 对比同一原子存储引擎的全量和脏块保存。
原生启动探针检查独立目录自动保存，采样 RSS 后结束测试进程，不测试鼠标或输入法。
性能结果需结合本机硬件、字体和测试场景判断。

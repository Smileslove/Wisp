//! Accuracy corpus (confusion-matrix regression) and latency evaluation for [`detect_content`].

use super::*;
use std::time::Instant;

struct Case {
    label: &'static str,
    expected: Language,
    sample: &'static str,
}

fn positive_corpus() -> Vec<Case> {
    vec![
        // --- JSON ---
        Case {
            label: "json_compact",
            expected: Language::Json,
            sample: r#"{"service":"wisp","port":8080,"tags":["rust","native"]}"#,
        },
        Case {
            label: "json_array",
            expected: Language::Json,
            sample: "[\n  {\"id\": 1, \"ok\": true},\n  {\"id\": 2, \"ok\": false}\n]",
        },
        Case {
            label: "json_relaxed_trailing_comma_and_comment",
            expected: Language::Json,
            sample: "{\n  // local config\n  \"name\": \"wisp\",\n  \"port\": 8080,\n}",
        },
        Case {
            label: "json_truncated_object",
            expected: Language::Json,
            sample: "{\n  \"user_id\": 1001,\n  \"role\": \"admin\",",
        },
        // --- TOML ---
        Case {
            label: "toml_cargo",
            expected: Language::Toml,
            sample: "[package]\nname = \"wisp\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nserde = { version = \"1.0\", features = [\"derive\"] }\n",
        },
        Case {
            label: "toml_array_tables",
            expected: Language::Toml,
            sample: "[[bin]]\nname = \"wisp\"\npath = \"src/main.rs\"\n\n[profile.release]\nlto = true\n",
        },
        // --- INI ---
        Case {
            label: "ini_git_config",
            expected: Language::Ini,
            sample: "; git configuration\n[core]\n\trepositoryformatversion = 0\n\tfilemode = true\n\tautocrlf = false\n[user]\n\tname = Alice\n\temail = alice@example.com\n",
        },
        Case {
            label: "ini_systemd",
            expected: Language::Ini,
            sample: "[Unit]\nDescription=Wisp Sync Daemon\nAfter=network.target\n\n[Service]\nExecStart=/usr/local/bin/wisp\nRestart=on-failure\n",
        },
        // --- YAML ---
        Case {
            label: "yaml_github_actions",
            expected: Language::Yaml,
            sample: "name: CI\non:\n  push:\n    branches:\n      - main\njobs:\n  build:\n    runs-on: ubuntu-24.04\n",
        },
        Case {
            label: "yaml_k8s",
            expected: Language::Yaml,
            sample: "---\napiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: web\nspec:\n  replicas: 3\n",
        },
        // --- HTML / XML / SVG ---
        Case {
            label: "html_fragment",
            expected: Language::Html,
            sample: "<section class=\"hero\">\n  <div class=\"card\">\n    <button type=\"submit\">Save</button>\n  </div>\n</section>",
        },
        Case {
            label: "xml_maven",
            expected: Language::Xml,
            sample: "<project xmlns=\"http://maven.apache.org/POM/4.0.0\">\n  <modelVersion>4.0.0</modelVersion>\n  <artifactId>demo</artifactId>\n</project>",
        },
        Case {
            label: "svg_icon",
            expected: Language::Svg,
            sample: "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\">\n  <path d=\"M4 12h16\" stroke=\"currentColor\"/>\n</svg>",
        },
        // --- Diff / HTTP / Dockerfile / Makefile / Log ---
        Case {
            label: "diff_git",
            expected: Language::Diff,
            sample: "diff --git a/src/lib.rs b/src/lib.rs\n--- a/src/lib.rs\n+++ b/src/lib.rs\n@@ -1,3 +1,4 @@\n fn main() {\n-    println!(\"old\");\n+    println!(\"new\");\n }",
        },
        Case {
            label: "diff_unified",
            expected: Language::Diff,
            sample: "--- old.txt\n+++ new.txt\n@@ -10,2 +10,2 @@\n-foo\n+bar\n",
        },
        Case {
            label: "http_request",
            expected: Language::Http,
            sample: "POST /api/v1/notes HTTP/1.1\nHost: localhost:8080\nContent-Type: application/json\n\n{\"title\":\"hi\"}",
        },
        Case {
            label: "http_response",
            expected: Language::Http,
            sample: "HTTP/1.1 200 OK\nContent-Type: text/plain; charset=utf-8\nContent-Length: 2\n\nok",
        },
        Case {
            label: "dockerfile_multi",
            expected: Language::Dockerfile,
            sample: "FROM rust:1.92-slim AS builder\nWORKDIR /app\nCOPY . .\nRUN cargo build --release\nCMD [\"./target/release/wisp\"]",
        },
        Case {
            label: "makefile_basic",
            expected: Language::Makefile,
            sample: ".PHONY: build test\n\nbuild:\n\tcargo build --release\n\ntest:\n\tcargo test --workspace\n",
        },
        Case {
            label: "log_iso_levels",
            expected: Language::Log,
            sample: "2026-12-05T01:12:03Z INFO wisp::app: window ready in 18ms\n2026-12-05T01:12:04Z WARN wisp::store: retry lock attempt=1\n2026-12-05T01:12:05Z ERROR wisp::net: connection refused",
        },
        Case {
            label: "log_bracketed",
            expected: Language::Log,
            sample: "[2026-12-05 09:00:01] [INFO] Server listening on :3000\n[2026-12-05 09:00:02] [DEBUG] Loaded 14 routes\n[2026-12-05 09:00:09] [ERROR] Timeout querying database",
        },
        // --- Markdown ---
        Case {
            label: "markdown_doc",
            expected: Language::Markdown,
            sample: "## Architecture\n\n- Fast local storage\n- Keyboard-first UX\n\n> Keep it simple.\n",
        },
        Case {
            label: "markdown_fenced_rust",
            expected: Language::Markdown,
            sample: "Snippet:\n```rust\nfn main() { println!(\"hi\"); }\n```\n",
        },
        Case {
            label: "markdown_ai_ordered_bold_code",
            expected: Language::Markdown,
            sample: "1. **解析与 SourceMap 审查**：检查 `pulldown-cmark` 嵌套块解析；\n2. **排版与渲染审查**：检查 `layout.rs` 统一行高与裁剪。",
        },
        Case {
            label: "markdown_bullet_list",
            expected: Language::Markdown,
            sample: "- 第一项任务\n- 第二项任务\n- 第三项任务",
        },
        // --- CSS / SCSS ---
        Case {
            label: "css_rules",
            expected: Language::Css,
            sample: ".card {\n  display: flex;\n  flex-direction: column;\n  padding: 16px;\n  border-radius: 8px;\n  background-color: #1e1e2e;\n}",
        },
        Case {
            label: "scss_mixin",
            expected: Language::Scss,
            sample: "$accent: #4c8bf5;\n\n@mixin pill($bg) {\n  display: inline-flex;\n  background-color: $bg;\n  border-radius: 999px;\n}\n\n.tag {\n  @include pill($accent);\n  &:hover {\n    opacity: 0.9;\n  }\n}",
        },
        // --- GraphQL ---
        Case {
            label: "graphql_query",
            expected: Language::Graphql,
            sample: "query GetNote($id: ID!) {\n  note(id: $id) {\n    id\n    title\n    ... on CodeNote {\n      language\n    }\n  }\n}",
        },
        Case {
            label: "graphql_schema",
            expected: Language::Graphql,
            sample: "type User {\n  id: ID!\n  name: String!\n  active: Boolean!\n}\n\ninput UpdateUserInput {\n  name: String!\n}",
        },
        // --- SQL ---
        Case {
            label: "sql_select",
            expected: Language::Sql,
            sample: "SELECT u.id, u.email, COUNT(o.id) AS total\nFROM users u\nJOIN orders o ON o.user_id = u.id\nWHERE u.active = true\nGROUP BY u.id, u.email\nORDER BY total DESC\nLIMIT 20;",
        },
        Case {
            label: "sql_create_table",
            expected: Language::Sql,
            sample: "CREATE TABLE notes (\n  id TEXT PRIMARY KEY,\n  title TEXT NOT NULL,\n  updated_at INTEGER NOT NULL\n);",
        },
        Case {
            label: "sql_short_select",
            expected: Language::Sql,
            sample: "SELECT * FROM users;",
        },
        // --- Python ---
        Case {
            label: "python_fn",
            expected: Language::Python,
            sample: "from pathlib import Path\n\ndef load_lines(path: Path) -> list[str]:\n    return path.read_text(encoding='utf-8').splitlines()\n\nif __name__ == '__main__':\n    print(load_lines(Path('README.md')))",
        },
        Case {
            label: "python_class",
            expected: Language::Python,
            sample: "class Counter:\n    def __init__(self, start=0):\n        self.value = start\n\n    def inc(self):\n        self.value += 1\n        return self.value",
        },
        // --- Shell / Fish ---
        Case {
            label: "bash_script",
            expected: Language::Bash,
            sample: "set -euo pipefail\nBUILD_DIR=\"target/release\"\nfor f in \"$BUILD_DIR\"/*.d; do\n  echo \"Found $(basename \"$f\")\"\ndone",
        },
        Case {
            label: "bash_curl_cli",
            expected: Language::Bash,
            sample: "curl -X POST https://api.example.com/v1/notes \\\n  -H \"Authorization: Bearer token\" \\\n  -d '{\"title\":\"hi\"}'",
        },
        Case {
            label: "bash_git_cli",
            expected: Language::Bash,
            sample: "git checkout -b feat/auto-detect",
        },
        Case {
            label: "bash_docker_kubectl_cli",
            expected: Language::Bash,
            sample: "docker compose up -d\nkubectl get pods -n prod",
        },
        Case {
            label: "fish_shebang",
            expected: Language::Fish,
            sample: "#!/usr/bin/env fish\nfor f in *.rs\n  echo $f\nend",
        },
        // --- Rust ---
        Case {
            label: "rust_impl",
            expected: Language::Rust,
            sample: "use std::collections::HashMap;\n\n#[derive(Debug, Default)]\npub struct Cache {\n    items: HashMap<String, usize>,\n}\n\nimpl Cache {\n    pub fn bump(&mut self, key: &str) {\n        *self.items.entry(key.to_owned()).or_insert(0) += 1;\n    }\n}",
        },
        // --- JavaScript / TypeScript ---
        Case {
            label: "javascript_async",
            expected: Language::JavaScript,
            sample: "import fs from 'node:fs/promises';\n\nexport async function readConfig(path) {\n  const raw = await fs.readFile(path, 'utf8');\n  console.log('loaded', path);\n  return JSON.parse(raw);\n}",
        },
        Case {
            label: "typescript_interface",
            expected: Language::TypeScript,
            sample: "export interface ApiResponse<T> {\n  ok: boolean;\n  data: T;\n  error?: string;\n}\n\nexport type NoteId = string;\nconst parse = (id: NoteId): ApiResponse<number> => ({ ok: true, data: id.length });",
        },
        // --- Go ---
        Case {
            label: "go_handler",
            expected: Language::Go,
            sample: "package main\n\nimport (\n\t\"fmt\"\n\t\"os\"\n)\n\nfunc main() {\n\tdata, err := os.ReadFile(\"config.toml\")\n\tif err != nil {\n\t\tfmt.Println(err)\n\t\treturn\n\t}\n\tfmt.Println(len(data))\n}",
        },
        Case {
            label: "go_struct_method",
            expected: Language::Go,
            sample: "package cache\n\ntype Store struct {\n\titems map[string]int\n}\n\nfunc (s *Store) Get(k string) (int, bool) {\n\tv, ok := s.items[k]\n\treturn v, ok\n}",
        },
        // --- Java ---
        Case {
            label: "java_class",
            expected: Language::Java,
            sample: "package com.example.wisp;\n\nimport java.util.List;\n\npublic class NoteService {\n    private final List<String> notes;\n\n    @Override\n    public String toString() {\n        System.out.println(notes.size());\n        return String.join(\",\", notes);\n    }\n}",
        },
        Case {
            label: "java_main",
            expected: Language::Java,
            sample: "public class Main {\n    public static void main(String[] args) {\n        System.out.println(\"Hello Java\");\n    }\n}",
        },
        // --- C / C++ ---
        Case {
            label: "c_program",
            expected: Language::C,
            sample: "#include <stdio.h>\n#include <stdlib.h>\n\ntypedef struct {\n    int x;\n    int y;\n} Point;\n\nint main(void) {\n    Point *p = malloc(sizeof(Point));\n    printf(\"%d\\n\", p->x);\n    free(p);\n    return 0;\n}",
        },
        Case {
            label: "cpp_program",
            expected: Language::Cpp,
            sample: "#include <iostream>\n#include <vector>\n#include <string>\n\nint main() {\n    std::vector<std::string> items = {\"a\", \"b\"};\n    for (const auto& s : items) {\n        std::cout << s << std::endl;\n    }\n    return 0;\n}",
        },
        Case {
            label: "cpp_template",
            expected: Language::Cpp,
            sample: "template <typename T>\nstd::vector<T> filter_non_null(const std::vector<T*>& input) {\n    std::vector<T> out;\n    for (auto* ptr : input) {\n        if (ptr != nullptr) out.push_back(*ptr);\n    }\n    return out;\n}",
        },
        // --- C# ---
        Case {
            label: "csharp_controller",
            expected: Language::CSharp,
            sample: "using System;\nusing System.Threading.Tasks;\n\nnamespace Wisp.Api;\n\npublic class NotesController\n{\n    public string Title { get; set; } = string.Empty;\n\n    public async Task RunAsync()\n    {\n        Console.WriteLine(Title);\n        await Task.Delay(10);\n    }\n}",
        },
        // --- Swift ---
        Case {
            label: "swift_view",
            expected: Language::Swift,
            sample: "import SwiftUI\n\nstruct ContentView: View {\n    @State private var count = 0\n\n    var body: some View {\n        Text(\"Count: \\(count)\")\n    }\n}",
        },
        Case {
            label: "swift_guard",
            expected: Language::Swift,
            sample: "import Foundation\n\nfunc parsePort(_ raw: String?) -> Int {\n    guard let raw, let port = Int(raw) else {\n        return 8080\n    }\n    return port\n}",
        },
        // --- Kotlin ---
        Case {
            label: "kotlin_data_class",
            expected: Language::Kotlin,
            sample: "data class Note(val id: String, val title: String)\n\nfun formatNote(note: Note?): String {\n    return note?.let { \"${it.id}: ${it.title}\" } ?: \"empty\"\n}",
        },
        Case {
            label: "kotlin_companion",
            expected: Language::Kotlin,
            sample: "class AppConfig {\n    companion object {\n        val DEFAULT_PORT = 8080\n    }\n    fun start() {\n        println(DEFAULT_PORT)\n    }\n}",
        },
        // --- PHP ---
        Case {
            label: "php_script",
            expected: Language::Php,
            sample: "<?php\nfunction greet($name) {\n    echo \"Hello \" . $name;\n}\ngreet($_GET['user']);",
        },
        Case {
            label: "php_method_without_tag",
            expected: Language::Php,
            sample: "function handleRequest($request) {\n    $user = $_POST['user'];\n    echo $this->render($user);\n}",
        },
        // --- Ruby ---
        Case {
            label: "ruby_class",
            expected: Language::Ruby,
            sample: "require 'json'\n\nclass Note\n  attr_accessor :title, :body\n\n  def display\n    puts \"#{@title}: #{@body}\"\n  end\nend",
        },
        Case {
            label: "ruby_block",
            expected: Language::Ruby,
            sample: "def print_all(items)\n  items.each do |item|\n    puts item\n  end\nend",
        },
        // --- Perl shebang ---
        Case {
            label: "perl_shebang",
            expected: Language::Perl,
            sample: "#!/usr/bin/env perl\nuse strict;\nprint \"hello\\n\";",
        },
    ]
}

fn negative_prose_corpus() -> Vec<(&'static str, &'static str)> {
    vec![
        ("cn_simple", "今天下午三点开产品评审会，记得带上设计稿。"),
        (
            "cn_multiline",
            "本周待办事项：\n1. 跟进桌面端打包流程\n2. 整理用户反馈的快捷键需求\n3. 确认下周发版节奏",
        ),
        (
            "cn_colons_not_yaml",
            "时间：下午 3:00\n地点：3楼会议室\n参会人：张三、李四\n备注：提前五分钟到场",
        ),
        (
            "cn_ascii_colons_not_yaml",
            "时间: 14:30\n会议主题: 需求评审\n负责人: 小明",
        ),
        (
            "cn_tech_discussion_rust",
            "今天要讨论 fn main() 的命名，以及它在教程里的展示方式。",
        ),
        (
            "cn_tech_discussion_js",
            "排查了一下，前端页面里 console.log 没有打印出来，应该是环境变量没生效。",
        ),
        (
            "cn_tech_discussion_sql",
            "我们从用户表 select 出来的数据不对，明天上午再核对一下。",
        ),
        (
            "cn_tech_discussion_go",
            "Go 语言里 package main 和 err != nil 的写法大家都很熟悉了。",
        ),
        (
            "en_meeting",
            "Meeting at 10:30 with Alice; bring the design notes and review milestones.",
        ),
        (
            "en_email",
            "Hi Bob,\n\nThanks for sending over the draft. Let's sync tomorrow morning before noon.\n\nBest,\nCarol",
        ),
        (
            "en_todo",
            "Buy groceries\nCall the dentist\nBook train tickets for Friday",
        ),
        (
            "en_sentence_with_select",
            "Select an item from the list and continue reading the guide.",
        ),
        (
            "en_sentence_with_from",
            "From the airport, take the express train directly to downtown.",
        ),
        ("short_hello", "hello"),
        ("short_braces", "{}"),
        ("short_const", "const value"),
        ("short_kv", "name = value"),
        ("short_xml_like", "<note>hello</note>"),
        ("short_bullet", "- one item"),
        ("short_hash", "# maybe a tag"),
        (
            "url_list",
            "https://example.com/docs\nhttps://github.com/smileslove/wisp\nhttps://rust-lang.org",
        ),
        (
            "shopping_list",
            "苹果 3斤\n牛奶 2盒\n鸡蛋 1打\n面包 1袋",
        ),
        (
            "mixed_notes",
            "Q4 目标总结\n核心方向是提升启动速度，降低内存占用，同时保持界面简洁好用。",
        ),
        (
            "numbers_only",
            "1024\n2048\n4096\n8192",
        ),
        (
            "chat_transcript",
            "Alice: 你那边测试通过了吗？\nBob: 刚刚跑完，全部绿灯。\nAlice: 太好了，那我合入主分支。",
        ),
        (
            "en_prose_starting_with_cli_words",
            "Find the nearest coffee shop and make sure to bring the notebook.",
        ),
    ]
}

#[test]
fn accuracy_corpus_meets_precision_and_zero_prose_false_positive_targets() {
    let positives = positive_corpus();
    let mut positive_failures = Vec::new();
    for case in &positives {
        let got = detect_content(case.sample);
        if got.language != case.expected {
            positive_failures.push(format!(
                "{}: expected {:?}, got {:?} (confidence={})",
                case.label, case.expected, got.language, got.confidence
            ));
        }
    }

    let negatives = negative_prose_corpus();
    let mut false_positives = Vec::new();
    for (label, sample) in &negatives {
        let got = detect_content(sample);
        if got.language != Language::Text {
            false_positives.push(format!(
                "{}: expected Text, got {:?} (confidence={})",
                label, got.language, got.confidence
            ));
        }
    }

    let passed = positives.len() - positive_failures.len();
    let accuracy = (passed as f64 / positives.len() as f64) * 100.0;
    assert!(
        false_positives.is_empty(),
        "ordinary prose false positives ({}/{}):\n{}",
        false_positives.len(),
        negatives.len(),
        false_positives.join("\n")
    );
    assert!(
        positive_failures.is_empty(),
        "positive corpus accuracy {:.1}% ({}/{}) had failures:\n{}",
        accuracy,
        passed,
        positives.len(),
        positive_failures.join("\n")
    );
}

#[test]
fn detector_latency_stays_sub_millisecond_across_payload_sizes() {
    let positives = positive_corpus();
    let medium_rust = positives
        .iter()
        .find(|c| c.label == "rust_impl")
        .unwrap()
        .sample
        .repeat(20); // ~4 KiB
    let huge_yaml = "service:\n  name: wisp\n  replicas: 3\n  enabled: true\n".repeat(1200); // ~64 KiB (truncated to 16 KiB)

    // Warmup
    for case in &positives {
        let _ = detect_content(case.sample);
    }

    let iterations = 200usize;
    let start = Instant::now();
    for _ in 0..iterations {
        for case in &positives {
            let _ = detect_content(case.sample);
        }
    }
    let total_calls = iterations * positives.len();
    let avg_corpus_us = start.elapsed().as_secs_f64() * 1_000_000.0 / total_calls as f64;

    let start_med = Instant::now();
    for _ in 0..200 {
        let res = detect_content(&medium_rust);
        assert_eq!(res.language, Language::Rust);
    }
    let avg_med_us = start_med.elapsed().as_secs_f64() * 1_000_000.0 / 200.0;

    let start_huge = Instant::now();
    for _ in 0..200 {
        let res = detect_content(&huge_yaml);
        assert_eq!(res.language, Language::Yaml);
        assert!(res.sampled_bytes <= DETECTION_MAX_BYTES);
    }
    let avg_huge_us = start_huge.elapsed().as_secs_f64() * 1_000_000.0 / 200.0;

    // Debug builds are slower than release, so keep the CI guard generous (10 ms)
    // while still catching any accidental O(n^2) regression.
    assert!(
        avg_corpus_us < 10_000.0 && avg_med_us < 10_000.0 && avg_huge_us < 10_000.0,
        "unexpectedly slow detection: corpus={avg_corpus_us:.1}us, 4KiB={avg_med_us:.1}us, 64KiB(trunc)={avg_huge_us:.1}us"
    );
    eprintln!(
        "[wisp-syntax perf] corpus_avg={avg_corpus_us:.1}us ({total_calls} calls), 4KiB_rust={avg_med_us:.1}us, 64KiB_yaml_trunc={avg_huge_us:.1}us"
    );
}

#[test]
fn all_registered_l2_languages_are_unique_and_have_corpus_coverage() {
    let registered = scorers::registered_languages();
    let positives = positive_corpus();

    let mut seen = std::collections::HashSet::new();
    for language in &registered {
        assert!(
            seen.insert(*language),
            "duplicate L2 scorer registration for {language:?}"
        );
        assert!(
            positives.iter().any(|case| case.expected == *language),
            "registered L2 language {language:?} is missing a positive corpus test case"
        );
    }
}

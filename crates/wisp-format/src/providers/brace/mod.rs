// SPDX-License-Identifier: MIT OR Apache-2.0

//! Built-in, zero-dependency formatter for brace-delimited programming languages.
//!
//! Covers Java, C, C++, Go, Rust, JavaScript, and TypeScript via a single
//! dialect-parameterized structural engine.

mod dialect;
mod formatter;
mod lexer;

use crate::support::run_text_formatter;
use crate::{
    CancellationToken, FormatError, FormatOutcome, FormatRequest, FormatterDescriptor, FormatterId,
    FormatterProvider,
};

const ID: FormatterId = FormatterId("wisp-brace");
const DESCRIPTOR: FormatterDescriptor = FormatterDescriptor {
    id: ID,
    name: "代码结构（内置）",
    languages: dialect::SUPPORTED_LANGUAGES,
    selection: true,
    auto_safe: true,
    built_in: true,
};

pub(crate) struct BraceFormatter;

impl FormatterProvider for BraceFormatter {
    fn descriptor(&self) -> &'static FormatterDescriptor {
        &DESCRIPTOR
    }

    fn format(
        &self,
        request: &FormatRequest,
        cancel: &CancellationToken,
    ) -> Result<FormatOutcome, FormatError> {
        let Some(dialect) = dialect::dialect_for(request.language) else {
            return Err(FormatError::UnsupportedLanguage(request.language));
        };
        run_text_formatter(ID, request, cancel, true, |input, style, cancel| {
            formatter::format_brace(input, dialect, style.indent, cancel)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CharSelection, FormatScope, FormatStyle, IndentStyle, LanguageOrigin, LineEnding};
    use std::sync::Arc;
    use wisp_syntax::Language;

    fn run(language: Language, text: &str, indent: IndentStyle) -> String {
        let request = FormatRequest {
            text: Arc::from(text),
            language,
            raw_language_hint: None,
            language_origin: LanguageOrigin::Manual,
            scope: FormatScope::WholeBlock,
            selection: CharSelection::caret(0),
            style: FormatStyle {
                indent,
                line_ending: LineEnding::Lf,
            },
        };
        let outcome = BraceFormatter
            .format(&request, &CancellationToken::default())
            .expect("brace format should succeed");
        match outcome {
            FormatOutcome::Unchanged { .. } => text.to_owned(),
            FormatOutcome::Changed { edits, .. } => {
                assert_eq!(edits.len(), 1);
                edits[0].replacement.clone()
            }
        }
    }

    #[test]
    fn formats_java_class_annotations_generics_and_control_flow() {
        let src = "@Override\npublic Map<String,List<Integer>> build(int n){if(n<=0){return Map.of();}else{for(int i=0;i<n;i++){items.add(i);}return result;}}";
        let out = run(Language::Java, src, IndentStyle::Spaces(4));
        assert_eq!(
            out,
            "@Override\npublic Map<String, List<Integer>> build(int n) {\n    if (n <= 0) {\n        return Map.of();\n    } else {\n        for (int i = 0; i < n; i++) {\n            items.add(i);\n        }\n        return result;\n    }\n}"
        );
        assert_eq!(run(Language::Java, &out, IndentStyle::Spaces(4)), out);
    }

    #[test]
    fn formats_c_and_cpp_preprocessor_pointers_and_templates() {
        let src = "#include <vector>\n#define MAX_N 10\nint main(){std::vector<int> v;if(ptr->len>0){return ptr->val;}return 0;}";
        let out = run(Language::Cpp, src, IndentStyle::Spaces(2));
        assert_eq!(
            out,
            "#include <vector>\n#define MAX_N 10\nint main() {\n  std::vector<int> v;\n  if (ptr->len > 0) {\n    return ptr->val;\n  }\n  return 0;\n}"
        );
        assert_eq!(run(Language::Cpp, &out, IndentStyle::Spaces(2)), out);
    }

    #[test]
    fn formats_go_with_raw_strings_channels_and_newlines() {
        let src = "package main\n\nfunc run(ch chan int){\nv:=<-ch\nmsg:=`keep   spaces`\nif v>0{\nch<-v+1\n}\n}";
        let out = run(Language::Go, src, IndentStyle::Tabs);
        assert_eq!(
            out,
            "package main\n\nfunc run(ch chan int) {\n\tv := <-ch\n\tmsg := `keep   spaces`\n\tif v > 0 {\n\t\tch <- v + 1\n\t}\n}"
        );
        assert_eq!(run(Language::Go, &out, IndentStyle::Tabs), out);
    }

    #[test]
    fn formats_rust_lifetimes_attributes_raw_strings_and_macros() {
        let src = "#[derive(Debug)]\nfn pick<'a>(x:&'a str)->&'a str{let raw=r#\"a+b\"#;println!(\"{}\",raw);x}";
        let out = run(Language::Rust, src, IndentStyle::Spaces(4));
        assert_eq!(
            out,
            "#[derive(Debug)]\nfn pick<'a>(x: &'a str) -> &'a str {\n    let raw = r#\"a+b\"#;\n    println!(\"{}\", raw);\n    x\n}"
        );
        assert_eq!(run(Language::Rust, &out, IndentStyle::Spaces(4)), out);
    }

    #[test]
    fn formats_javascript_and_typescript_regex_and_arrows() {
        let src = "const re=/a+b/gi;\nconst fn=(x:number,y?:string):boolean=>{return x>0&&re.test(y??\"\");};";
        let out = run(Language::TypeScript, src, IndentStyle::Spaces(2));
        assert_eq!(
            out,
            "const re = /a+b/gi;\nconst fn = (x: number, y?: string): boolean => {\n  return x > 0 && re.test(y ?? \"\");\n};"
        );
        assert_eq!(run(Language::TypeScript, &out, IndentStyle::Spaces(2)), out);
    }

    #[test]
    fn preserves_prefixed_literals_udls_digit_separators_and_templates() {
        let rust = "let a=b\"hi\";let b=b'x';let c=c\"hi\";let r#type=1;if !flag{return !x;}";
        assert_eq!(
            run(Language::Rust, rust, IndentStyle::Spaces(4)),
            "let a = b\"hi\";\nlet b = b'x';\nlet c = c\"hi\";\nlet r#type = 1;\nif !flag {\n    return !x;\n}"
        );

        let cpp = "auto s=L\"w\";auto u=u8\"u\";auto r=u8R\"(raw)\";auto v=\"hi\"sv;int n=1'000'000;int h=0x1e+1;auto w=std::vector<std::vector<int>>();";
        assert_eq!(
            run(Language::Cpp, cpp, IndentStyle::Spaces(2)),
            "auto s = L\"w\";\nauto u = u8\"u\";\nauto r = u8R\"(raw)\";\nauto v = \"hi\"sv;\nint n = 1'000'000;\nint h = 0x1e + 1;\nauto w = std::vector<std::vector<int>>();"
        );

        let js = "const s=`outer ${`inner`} ${\"`\"} end`;\nfunction* g(){yield /a+b/g;}\nconst t=cond?{a:1}:{b:2};";
        assert_eq!(
            run(Language::JavaScript, js, IndentStyle::Spaces(2)),
            "const s = `outer ${`inner`} ${\"`\"} end`;\nfunction* g() {\n  yield /a+b/g;\n}\nconst t = cond ? {\n  a: 1\n} : {\n  b: 2\n};"
        );
    }

    #[test]
    fn handles_compact_generics_unary_ops_prefix_inc_and_go_channels() {
        let ts = "type Foo<T>=Bar;\ntype Baz<T=A<B>>=C;\nlet x=a<b >> 1;\nif(x>-1){++x;}";
        assert_eq!(
            run(Language::TypeScript, ts, IndentStyle::Spaces(2)),
            "type Foo<T> = Bar;\ntype Baz<T = A<B>> = C;\nlet x = a < b >> 1;\nif (x > -1) {\n  ++x;\n}"
        );

        let go = "func f(a chan<- int, b <-chan int){for i:=0;i<n;++i{}}";
        assert_eq!(
            run(Language::Go, go, IndentStyle::Tabs),
            "func f(a chan<- int, b <-chan int) {\n\tfor i := 0; i < n; ++i {}\n}"
        );

        let java = "String s = \"\"\"\nfoo\\\"\"\"\";\nint x = a + -1;";
        assert_eq!(
            run(Language::Java, java, IndentStyle::Spaces(4)),
            "String s = \"\"\"\nfoo\\\"\"\"\";\nint x = a + -1;"
        );
    }
}

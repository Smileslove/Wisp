//! L2 scorers for systems and compiled object-oriented languages.

use super::super::context::SampleContext;

pub(super) fn score_rust(ctx: &SampleContext<'_>) -> u8 {
    let lower = ctx.lower.as_str();
    if lower.lines().any(is_rust_main_line) {
        return 96;
    }

    let mut score = 0u8;
    if ctx.trimmed_lines.iter().any(|line| {
        line.starts_with("fn ") || line.starts_with("pub fn ") || line.starts_with("async fn ")
    }) {
        score = score.saturating_add(40);
    }
    if lower.contains("let mut ") {
        score = score.saturating_add(28);
    }
    if lower.contains("impl ") || lower.contains("trait ") {
        score = score.saturating_add(30);
    }
    if lower.contains("use std::") || lower.contains("use crate::") {
        score = score.saturating_add(34);
    }
    if ctx.trimmed.contains("::") {
        score = score.saturating_add(14);
    }
    if lower.contains("println!(") || lower.contains("vec![") || lower.contains("derive(") {
        score = score.saturating_add(30);
    }
    if ctx.trimmed.contains("#[") {
        score = score.saturating_add(20);
    }
    if ctx.trimmed.contains("&mut ") || ctx.trimmed.contains("->") {
        score = score.saturating_add(12);
    }
    score.min(100)
}

pub(super) fn score_go(ctx: &SampleContext<'_>) -> u8 {
    let mut score = 0u8;
    for &line in &ctx.trimmed_lines {
        if line.starts_with("package ")
            && !line.ends_with(';')
            && line.split_whitespace().count() == 2
        {
            score = score.saturating_add(48);
        }
        if line.starts_with("func ") && line.contains('(') {
            score = score.saturating_add(42);
        }
        if line.starts_with("import (") || (line.starts_with("import \"") && !line.ends_with(';')) {
            score = score.saturating_add(28);
        }
        if line.starts_with("type ")
            && (line.contains(" struct {") || line.contains(" interface {"))
        {
            score = score.saturating_add(45);
        }
    }
    if ctx.trimmed.contains(":=") {
        score = score.saturating_add(24);
    }
    if ctx.trimmed.contains("fmt.") || ctx.trimmed.contains("err != nil") {
        score = score.saturating_add(32);
    }
    if ctx.trimmed.contains("defer ")
        || ctx.trimmed.contains("chan ")
        || ctx.trimmed.contains("go func(")
    {
        score = score.saturating_add(25);
    }
    score.min(100)
}

pub(super) fn score_java(ctx: &SampleContext<'_>) -> u8 {
    if !ctx.has_braces && !ctx.has_semicolon {
        return 0;
    }
    let mut score = 0u8;
    for &line in &ctx.trimmed_lines {
        if line.starts_with("package ") && line.ends_with(';') {
            score = score.saturating_add(38);
        }
        if line.starts_with("import java.")
            || line.starts_with("import javax.")
            || line.starts_with("import org.")
        {
            score = score.saturating_add(45);
        }
        if (line.starts_with("public class ")
            || line.starts_with("public final class ")
            || line.starts_with("public interface ")
            || line.starts_with("public record "))
            && line.contains('{')
        {
            score = score.saturating_add(40);
        }
        if line == "@Override" {
            score = score.saturating_add(30);
        }
    }
    if ctx.trimmed.contains("public static void main(") {
        score = score.saturating_add(65);
    }
    if ctx.trimmed.contains("System.out.println") || ctx.trimmed.contains("System.err.") {
        score = score.saturating_add(45);
    }
    if ctx.trimmed.contains("private final ") || ctx.trimmed.contains(" throws ") {
        score = score.saturating_add(22);
    }
    if ctx.trimmed.contains(" extends ") || ctx.trimmed.contains(" implements ") {
        score = score.saturating_add(16);
    }
    score.min(100)
}

pub(super) fn score_c(ctx: &SampleContext<'_>) -> u8 {
    let mut score = 0u8;
    for &line in &ctx.trimmed_lines {
        if line.starts_with("#include <") && line.ends_with(".h>") {
            score = score.saturating_add(55);
        } else if line.starts_with("#include \"") {
            score = score.saturating_add(25);
        }
        if line.starts_with("#define ") {
            score = score.saturating_add(22);
        }
        if line.starts_with("typedef struct") {
            score = score.saturating_add(42);
        }
    }
    if ctx.trimmed.contains("int main(") {
        score = score.saturating_add(38);
    }
    if ctx.trimmed.contains("printf(")
        || ctx.trimmed.contains("fprintf(")
        || ctx.trimmed.contains("scanf(")
    {
        score = score.saturating_add(35);
    }
    if ctx.trimmed.contains("malloc(")
        || ctx.trimmed.contains("sizeof(")
        || ctx.trimmed.contains("NULL")
    {
        score = score.saturating_add(20);
    }
    // C++ markers suppress C score.
    if ctx.trimmed.contains("std::")
        || ctx.trimmed.contains("cout <<")
        || ctx.trimmed.contains("nullptr")
        || ctx.trimmed.contains("template<")
        || ctx.trimmed.contains("template <")
        || ctx.trimmed.contains("#include <iostream>")
        || ctx.trimmed.contains("#include <vector>")
        || ctx.trimmed.contains("#include <string>")
    {
        score = score.saturating_sub(45);
    }
    score.min(100)
}

pub(super) fn score_cpp(ctx: &SampleContext<'_>) -> u8 {
    let mut score = 0u8;
    for &line in &ctx.trimmed_lines {
        if [
            "#include <iostream>",
            "#include <vector>",
            "#include <string>",
            "#include <memory>",
            "#include <algorithm>",
            "#include <unordered_map>",
            "#include <map>",
            "#include <optional>",
        ]
        .iter()
        .any(|inc| line.starts_with(inc))
        {
            score = score.saturating_add(60);
        }
        if line.starts_with("using namespace ") {
            score = score.saturating_add(50);
        }
        if line.starts_with("template<") || line.starts_with("template <") {
            score = score.saturating_add(45);
        }
        if line.starts_with("namespace ") && line.contains('{') {
            score = score.saturating_add(25);
        }
    }
    if ctx.trimmed.contains("std::") {
        score = score.saturating_add(48);
    }
    if ctx.trimmed.contains("cout <<")
        || ctx.trimmed.contains("cerr <<")
        || ctx.trimmed.contains("std::endl")
    {
        score = score.saturating_add(40);
    }
    if ctx.trimmed.contains("nullptr")
        || ctx.trimmed.contains("constexpr ")
        || ctx.trimmed.contains("auto ") && ctx.trimmed.contains("::")
    {
        score = score.saturating_add(28);
    }
    if ctx.trimmed.contains("int main(") && score >= 25 {
        score = score.saturating_add(18);
    }
    score.min(100)
}

pub(super) fn score_csharp(ctx: &SampleContext<'_>) -> u8 {
    if !ctx.has_braces && !ctx.has_semicolon {
        return 0;
    }
    let mut score = 0u8;
    for &line in &ctx.trimmed_lines {
        if line.starts_with("using System") && line.ends_with(';') {
            score = score.saturating_add(55);
        }
        if line.starts_with("namespace ") && (line.ends_with(';') || line.contains('{')) {
            score = score.saturating_add(24);
        }
        if line.starts_with("[Http")
            || line.starts_with("[ApiController]")
            || line.starts_with("[Serializable]")
        {
            score = score.saturating_add(38);
        }
    }
    if ctx.trimmed.contains("Console.WriteLine") || ctx.trimmed.contains("Console.Write(") {
        score = score.saturating_add(50);
    }
    if ctx.trimmed.contains("async Task") || ctx.trimmed.contains("Task<") {
        score = score.saturating_add(42);
    }
    if ctx.trimmed.contains("{ get; set; }") || ctx.trimmed.contains("{ get; init; }") {
        score = score.saturating_add(45);
    }
    if ctx.trimmed.contains("public record ") && ctx.trimmed.contains(';') {
        score = score.saturating_add(25);
    }
    score.min(100)
}

pub(super) fn score_swift(ctx: &SampleContext<'_>) -> u8 {
    let mut score = 0u8;
    for &line in &ctx.trimmed_lines {
        if line == "import Foundation"
            || line == "import SwiftUI"
            || line == "import UIKit"
            || line == "import Combine"
        {
            score = score.saturating_add(62);
        }
        if line.starts_with("guard let ") || line.starts_with("guard ") && line.contains(" else {")
        {
            score = score.saturating_add(52);
        }
        if line.starts_with("func ") && line.contains("->") && !ctx.trimmed.contains(":=") {
            score = score.saturating_add(38);
        }
        if line.starts_with("struct ") && line.contains(": View") {
            score = score.saturating_add(55);
        }
        if line.starts_with("@State ")
            || line.starts_with("@Published ")
            || line.starts_with("@MainActor")
        {
            score = score.saturating_add(45);
        }
    }
    if ctx.trimmed.contains("var body: some View") {
        score = score.saturating_add(60);
    }
    if ctx.trimmed.contains("if let ") && ctx.has_braces && !ctx.trimmed.contains("fn ") {
        score = score.saturating_add(28);
    }
    score.min(100)
}

pub(super) fn score_kotlin(ctx: &SampleContext<'_>) -> u8 {
    let mut score = 0u8;
    for &line in &ctx.trimmed_lines {
        if line.starts_with("fun ")
            || line.starts_with("suspend fun ")
            || line.starts_with("override fun ")
        {
            score = score.saturating_add(48);
        }
        if line.starts_with("data class ")
            || line.starts_with("sealed class ")
            || line.starts_with("sealed interface ")
        {
            score = score.saturating_add(58);
        }
        if line.starts_with("val ") || line.starts_with("private val ") {
            score = score.saturating_add(22);
        }
        if line.starts_with("companion object") {
            score = score.saturating_add(48);
        }
    }
    if ctx.trimmed.contains("println(")
        && !ctx.trimmed.contains("println!(")
        && !ctx.trimmed.contains("System.out.")
    {
        score = score.saturating_add(24);
    }
    if ctx.trimmed.contains("?.let {") || ctx.trimmed.contains("when (") {
        score = score.saturating_add(28);
    }
    score.min(100)
}

fn is_rust_main_line(line: &str) -> bool {
    let mut code = line.trim_start();
    if let Some(rest) = code.strip_prefix("pub ") {
        code = rest;
    }
    if let Some(rest) = code.strip_prefix("async ") {
        code = rest;
    }
    let Some(signature) = code.strip_prefix("fn main(") else {
        return false;
    };
    signature
        .find(')')
        .is_some_and(|close| signature[close + 1..].trim_start().starts_with('{'))
}

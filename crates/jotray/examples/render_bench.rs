//! Reproducible CPU-shell benchmark; no native window or user note store is opened.
use anyhow::{ensure, Result};
use jotray::model::AppModel;
use jotray::ui_bridge::AppView;
use jotray_core::{Block, Document, Workspace};
use jotray_ui::{ShellState, ThemeMode, UiRenderer};
use std::time::Instant;

fn main() -> Result<()> {
    println!("case,bytes,blocks,first_frame_ms,warm_p50_ms,warm_p95_ms");
    for (name, blocks, lines, line_len) in [
        ("small", 3, 20, 60),
        ("many_lines", 1, 20_000, 60),
        ("many_blocks", 1_000, 20, 60),
        ("long_line", 1, 1, 20_000),
    ] {
        let mut workspace = Workspace::new("Benchmark");
        let mut document = Document::new("Notes");
        let line = format!("{}\n", "x".repeat(line_len));
        for _ in 0..blocks {
            let mut block = Block::new("text");
            block.set_content(line.repeat(lines));
            document.add_block(block);
        }
        let bytes: usize = document
            .blocks
            .iter()
            .map(|block| block.content.len())
            .sum();
        workspace.add_document(document);
        let model = AppModel::from_workspace(workspace)?;
        let view = AppView::new(&model, 4)?;
        let mut renderer = UiRenderer::offscreen(1100.0, 740.0, 1.0, ThemeMode::Dark)
            .map_err(anyhow::Error::msg)?;
        let mut shell = ShellState::new(ThemeMode::Dark);
        let first = Instant::now();
        ensure!(shell.draw(&mut renderer, &view, "Saved locally"));
        let first_ms = first.elapsed().as_secs_f64() * 1000.0;
        for _ in 0..5 {
            ensure!(shell.draw(&mut renderer, &view, "Saved locally"));
        }
        let mut timings = Vec::new();
        for iteration in 0..40 {
            shell.caret_visible = iteration % 2 == 0;
            let start = Instant::now();
            ensure!(shell.draw(&mut renderer, &view, "Saved locally"));
            std::hint::black_box(renderer.image());
            timings.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        timings.sort_by(f64::total_cmp);
        println!(
            "{name},{bytes},{blocks},{first_ms:.3},{:.3},{:.3}",
            timings[20], timings[37]
        );
    }
    Ok(())
}

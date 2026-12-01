//! Compare full and dirty-only snapshots through the same atomic storage engine.
use anyhow::Result;
use jotray_core::{Block, Document, Storage, Workspace};
use std::collections::HashSet;
use std::time::Instant;

fn main() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let storage = Storage::new(directory.path())?;
    let mut workspace = Workspace::new("Save benchmark");
    let mut document = Document::new("Notes");
    for _ in 0..100 {
        let mut block = Block::new("text");
        block.set_content("a".repeat(16_384));
        document.add_block(block);
    }
    workspace.add_document(document);
    storage.save_workspace(&workspace)?;
    println!("mode,blocks_written,bytes_written,prepare_p50_ms,write_p50_ms");
    for full in [true, false] {
        let ids: HashSet<String> = if full {
            workspace.documents[0]
                .blocks
                .iter()
                .map(|block| block.id.clone())
                .collect()
        } else {
            [workspace.documents[0].blocks[0].id.clone()]
                .into_iter()
                .collect()
        };
        let mut preparation = Vec::new();
        let mut writes = Vec::new();
        let mut stats = None;
        for iteration in 0..12 {
            let block = &mut workspace.documents[0].blocks[0];
            block.set_content(if iteration % 2 == 0 { "b" } else { "a" }.repeat(16_384));
            let start = Instant::now();
            let snapshot = storage.prepare_save(&workspace, &ids)?;
            preparation.push(start.elapsed().as_secs_f64() * 1000.0);
            let start = Instant::now();
            stats = Some(storage.write_save(&snapshot)?);
            writes.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        preparation.sort_by(f64::total_cmp);
        writes.sort_by(f64::total_cmp);
        if let Some(stats) = stats {
            println!(
                "{},{},{},{:.3},{:.3}",
                if full {
                    "all_blocks"
                } else {
                    "one_dirty_block"
                },
                stats.blocks_written,
                stats.bytes_written,
                preparation[6],
                writes[6]
            );
        }
    }
    Ok(())
}

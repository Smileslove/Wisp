//! Jotray desktop process entry point.

fn main() -> anyhow::Result<()> {
    jotray::run_from_env()
}

use anyhow::Result;
use jotray::cli::CliOptions;
use std::ffi::OsString;
use tempfile::TempDir;

#[test]
fn preview_cli_uses_actual_offscreen_path_without_touching_data_dir() -> Result<()> {
    let directory = TempDir::new()?;
    let output = directory.path().join("shell.png");
    let untouched_store = directory.path().join("notes-store");
    let arguments = vec![
        OsString::from("jotray"),
        OsString::from("--data-dir"),
        untouched_store.as_os_str().to_owned(),
        OsString::from("--preview"),
        output.as_os_str().to_owned(),
        OsString::from("--light"),
        OsString::from("--scale"),
        OsString::from("1"),
        OsString::from("--width"),
        OsString::from("640"),
        OsString::from("--height"),
        OsString::from("420"),
        OsString::from("--scene"),
        OsString::from("settings-menu"),
        OsString::from("--ui-size"),
        OsString::from("24"),
        OsString::from("--editor-font"),
        OsString::from("Jotray nonexistent font QA"),
    ];

    jotray::run_with_args(arguments)?;
    assert!(!untouched_store.exists());
    let png = std::fs::read(output)?;
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(u32::from_be_bytes(png[16..20].try_into()?), 640);
    assert_eq!(u32::from_be_bytes(png[20..24].try_into()?), 420);
    Ok(())
}

#[test]
fn parser_rejects_preview_only_flags_without_preview() {
    for flag in [
        "--scale",
        "--ui-size",
        "--editor-size",
        "--ui-font",
        "--editor-font",
    ] {
        let options = ["jotray", flag, "14"].map(OsString::from);
        assert!(CliOptions::parse_from(options).is_err());
    }
    let options = ["jotray", "--preview", "out.png", "--ui-size", "25"].map(OsString::from);
    assert!(CliOptions::parse_from(options).is_err());
}

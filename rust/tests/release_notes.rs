//! The release body is everything after the first line of `packaging/release_notes.md`, so the file
//! must hold only the version being released. Older notes live in git history.

#[test]
fn the_release_notes_hold_only_the_version_being_released() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../packaging/release_notes.md");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let headings: Vec<&str> = text.lines().filter(|l| l.starts_with("## ")).collect();
    assert_eq!(headings.len(), 1, "only the current version belongs in the file, found {headings:?}");
    assert_eq!(headings[0], format!("## {}", scm::VERSION), "the heading must match the version being built");
    assert!(text.lines().count() > 1, "the notes need a body under the heading");
}

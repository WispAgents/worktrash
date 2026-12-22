//! The system's real Trash, with a folder of our own. Not run by default:
//! `cargo test --test real_trash -- --ignored`.
#![cfg(target_os = "macos")]

use worktrash::trash;

#[test]
#[ignore = "touches the real Trash"]
fn there_and_back_and_gone() {
    let dir = worktrash::home()
        .expect("home")
        .join(format!("worktrash-real-trash-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("a")).expect("dirs");
    std::fs::write(dir.join("a/file"), "x").expect("write");
    let t = trash::put(&dir).expect("trashed");
    assert!(!dir.exists());
    let at = t.at.clone().expect("macOS says where");
    assert!(at.to_string_lossy().contains(".Trash"), "{}", at.display());
    trash::put_back(&t).expect("back");
    assert!(dir.join("a/file").exists());
    let t = trash::put(&dir).expect("trashed again");
    trash::delete(&t).expect("deleted for good");
    assert!(!dir.exists() && !t.at.expect("where").exists());
}

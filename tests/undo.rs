//! Trash, put back, delete: on folders of our own, with a Trash of our own.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use worktrash::rules::Kind;
use worktrash::sweep::{self, Can, Event, How, Options};
use worktrash::trash;

fn setup(name: &str) -> (PathBuf, Options) {
    let root = std::env::temp_dir().join(format!("worktrash-undo-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("code/shop/node_modules/a")).expect("dirs");
    std::fs::write(root.join("code/shop/package.json"), "{}").expect("write");
    std::fs::write(
        root.join("code/shop/node_modules/a/i.js"),
        vec![1u8; 2_000_000],
    )
    .expect("write");
    // SAFETY: every test in this file sets the same variable to the same folder.
    unsafe {
        std::env::set_var("WORKTRASH_TRASH_DIR", bin());
        std::env::set_var("WORKTRASH_CONFIG_DIR", bin().with_extension("config"));
    }
    let options = Options {
        roots: vec![worktrash::git::canon(&root.join("code"))],
        depth: 8,
        idle_ms: 0,
        old_ms: 0,
        kinds: Kind::USUAL.to_vec(),
        keep: Vec::new(),
    };
    (root, options)
}

fn bin() -> PathBuf {
    std::env::temp_dir().join(format!("worktrash-undo-bin-{}", std::process::id()))
}

fn size(p: &Path) -> u64 {
    worktrash::size::disk_usage(p)
}

#[test]
fn a_trashed_folder_comes_back_whole() {
    let (root, o) = setup("back");
    let told = Mutex::new(0);
    let r = sweep::sweep(&o, &|e| {
        if matches!(e, Event::Item(_)) {
            *told.lock().expect("lock") += 1;
        }
    });
    assert_eq!((r.items.len(), *told.lock().expect("lock")), (1, 1));
    let item = &r.items[0];
    assert_eq!(
        (item.kind, item.can, item.name.as_str()),
        (Kind::Deps, Can::Go, "shop")
    );
    let before = size(&item.path);
    let t = sweep::remove(item, How::Trash, 0, 1)
        .expect("goes")
        .expect("we know where");
    assert!(!item.path.exists());
    trash::put_back(&t).expect("comes back");
    assert_eq!(size(&item.path), before);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn put_back_never_writes_over_a_new_folder() {
    let (root, o) = setup("newer");
    let r = sweep::sweep(&o, &|_| {});
    let t = sweep::remove(&r.items[0], How::Trash, 0, 1)
        .expect("goes")
        .expect("where");
    std::fs::create_dir_all(&t.from).expect("installed again");
    assert!(trash::put_back(&t).is_err());
    let at = t.at.clone().expect("where");
    trash::delete(&t).expect("deleted");
    assert!(!at.exists() && t.from.exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_folder_used_since_the_scan_stays() {
    let (root, o) = setup("used");
    let r = sweep::sweep(&o, &|_| {});
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(r.items[0].path.join(".package-lock.json"), "{}").expect("an install");
    let e = sweep::remove(&r.items[0], How::Trash, 0, 1).expect_err("stays");
    assert!(e.contains("since the scan"), "{e}");
    assert!(r.items[0].path.exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn many_of_one_name_can_go_at_once() {
    let root = std::env::temp_dir().join(format!("worktrash-undo-many-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    // SAFETY: every test in this file sets the same variable to the same folder.
    unsafe {
        std::env::set_var("WORKTRASH_TRASH_DIR", bin());
        std::env::set_var("WORKTRASH_CONFIG_DIR", bin().with_extension("config"));
    }
    let all: Vec<PathBuf> = (0..200)
        .map(|n| root.join(format!("{n}/node_modules")))
        .collect();
    for (n, p) in all.iter().enumerate() {
        std::fs::create_dir_all(p).expect("dirs");
        std::fs::write(p.join("which"), n.to_string()).expect("write");
    }
    let gone = worktrash::par_map(&all, |p| trash::put(p));
    for (n, t) in gone.into_iter().enumerate() {
        let t = t.expect("goes");
        trash::put_back(&t).expect("comes back");
        assert_eq!(
            std::fs::read_to_string(t.from.join("which")).expect("whole"),
            n.to_string()
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

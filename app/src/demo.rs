//! A made-up home folder, for pictures and tests: nothing here touches the disk.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use worktrash::folders::Folder;
use worktrash::policy::DAY_MS;
use worktrash::rules::{Kind, RULES};
use worktrash::sweep::{Can, Item, Source};

use worktrash::trash::Trashed;

use crate::model::{At, Phase, Ui};

type Row = (Kind, &'static str, &'static str, u64, i64, &'static str);

const MB: u64 = 1_000_000;

const ROWS: &[Row] = &[
    (
        Kind::Build,
        "~/code/engine/target",
        "Rust",
        13_400,
        41,
        "cargo build",
    ),
    (
        Kind::Build,
        "~/code/orbit/target",
        "Rust",
        8_200,
        12,
        "cargo build",
    ),
    (
        Kind::Build,
        "~/code/shop-ios/DerivedData",
        "Xcode",
        6_100,
        95,
        "build in Xcode",
    ),
    (
        Kind::Build,
        "~/code/ledger/target",
        "Rust",
        2_400,
        36,
        "cargo build",
    ),
    (
        Kind::Build,
        "~/code/shop/web/.next",
        "Node",
        1_260,
        64,
        "npm run build",
    ),
    (
        Kind::Build,
        "~/code/courier/app/build",
        "Gradle",
        1_120,
        48,
        "gradle build",
    ),
    (
        Kind::Build,
        "~/code/atlas/.next",
        "Node",
        820,
        2,
        "npm run build",
    ),
    (
        Kind::Build,
        "~/code/tides/build",
        "CMake",
        610,
        210,
        "cmake --build",
    ),
    (
        Kind::Build,
        "~/code/notes/dist",
        "Node",
        143,
        280,
        "npm run build",
    ),
    (
        Kind::Build,
        "~/code/billing/obj",
        ".NET",
        96,
        130,
        "dotnet build",
    ),
    (
        Kind::Deps,
        "~/code/atlas/node_modules",
        "Node",
        2_300,
        2,
        "npm install",
    ),
    (
        Kind::Deps,
        "~/code/shop/node_modules",
        "Node",
        1_870,
        64,
        "npm install",
    ),
    (
        Kind::Deps,
        "~/ml/voices/.venv",
        "Python",
        5_300,
        73,
        "pip install",
    ),
    (
        Kind::Deps,
        "~/ml/ranker/venv",
        "Python",
        3_100,
        9,
        "pip install",
    ),
    (
        Kind::Deps,
        "~/code/shop-ios/Pods",
        "CocoaPods",
        940,
        95,
        "pod install",
    ),
    (
        Kind::Deps,
        "~/code/notes/node_modules",
        "Node",
        551,
        280,
        "npm install",
    ),
    (
        Kind::Deps,
        "~/code/blog/node_modules",
        "Node",
        522,
        190,
        "npm install",
    ),
    (
        Kind::Deps,
        "~/code/desk/web/node_modules",
        "Node",
        448,
        33,
        "npm install",
    ),
    (
        Kind::Deps,
        "~/code/desk/admin/node_modules",
        "Node",
        352,
        33,
        "npm install",
    ),
    (
        Kind::Deps,
        "~/code/api/vendor",
        "PHP",
        268,
        150,
        "composer install",
    ),
    (
        Kind::Deps,
        "~/code/infra/.terraform",
        "Terraform",
        690,
        47,
        "terraform init",
    ),
    (
        Kind::Deps,
        "~/code/chat/deps",
        "Elixir",
        120,
        88,
        "mix deps.get",
    ),
    (
        Kind::Worktree,
        "~/code/engine-fix-shadows",
        "Git",
        6_800,
        15,
        "git worktree add <path> fix-shadows",
    ),
    (
        Kind::Worktree,
        "~/code/engine-hot-reload",
        "Git",
        5_900,
        34,
        "git worktree add <path> hot-reload",
    ),
    (
        Kind::Worktree,
        "~/code/shop-checkout-v2",
        "Git",
        1_900,
        51,
        "git worktree add <path> checkout-v2",
    ),
    (
        Kind::Worktree,
        "~/code/shop-search",
        "Git",
        1_700,
        8,
        "git worktree add <path> search",
    ),
    (
        Kind::Worktree,
        "~/code/atlas-tiles",
        "Git",
        746,
        38,
        "git worktree add <path> tiles",
    ),
    (
        Kind::Trim,
        "~/code/harbor/target",
        "Rust",
        2_900,
        44,
        "cargo build",
    ),
    (
        Kind::Cache,
        "~/code/drift/.godot",
        "Godot",
        1_240,
        120,
        "open it in Godot",
    ),
    (
        Kind::Cache,
        "~/code/courier/.gradle",
        "Gradle",
        480,
        48,
        "fills up again by itself",
    ),
    (
        Kind::Cache,
        "~/code/atlas/.turbo",
        "Node",
        390,
        2,
        "fills up again by itself",
    ),
    (
        Kind::Cache,
        "~/ml/voices/.mypy_cache",
        "Python",
        84,
        73,
        "fills up again by itself",
    ),
];

const STAY: &[(&str, u64, i64, &str)] = &[
    ("~/code/engine-new-audio", 7_300, 1, "4 uncommitted files"),
    ("~/code/shop-returns", 1_800, 6, "PR #212 open"),
    ("~/code/atlas-offline", 760, 0, "in use"),
];

fn item(home: &str, now: i64, r: Row, can: Can, why: &str) -> Item {
    let path = PathBuf::from(r.1.replacen('~', home, 1));
    let own = |p: &std::path::Path| {
        p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let project = path.parent().unwrap_or(&path).to_path_buf();
    let used_ms = now - r.4 * DAY_MS - DAY_MS / 9;
    Item {
        kind: r.0,
        name: match project.parent().map(own) {
            _ if r.0 == Kind::Worktree => own(&path),
            Some(up) if up != "code" && up != "ml" => format!("{up}/{}", own(&project)),
            _ => own(&project),
        },
        tech: r.2,
        bytes: r.3 * MB,
        used_ms,
        can,
        why: why.into(),
        back: r.5.into(),
        source: Source::Folder(Folder {
            path: path.clone(),
            rule: &RULES[0],
            project,
            repo: None,
            bytes: r.3 * MB,
            used_ms,
            touched_ms: used_ms,
            holds: None,
        }),
        kept: false,
        path,
    }
}

pub fn items(home: &str, now: i64) -> Vec<Item> {
    let go = ROWS.iter().map(|r| {
        let why = if r.0 == Kind::Worktree { "merged" } else { "" };
        item(home, now, *r, Can::Go, why)
    });
    let busy = [
        (
            Kind::Build,
            "~/code/harbor/target",
            "Rust",
            4_300,
            0,
            "cargo build",
        ),
        (
            Kind::Deps,
            "~/code/harbor/ui/node_modules",
            "Node",
            880,
            0,
            "npm install",
        ),
    ];
    let busy = busy.map(|r| item(home, now, r, Can::InUse, "in use"));
    let stay = STAY.iter().map(|r| {
        item(
            home,
            now,
            (Kind::Worktree, r.0, "Git", r.1, r.2, ""),
            Can::Stay,
            r.3,
        )
    });
    go.chain(busy).chain(stay).collect()
}

/// The made-up folder is showing: no scan may start.
pub static ON: AtomicBool = AtomicBool::new(false);

/// Fills the window with the made-up folder.
pub fn fill(s: &mut Ui) {
    s.home = "/Users/you".into();
    s.root = PathBuf::from("/Users/you");
    ON.store(true, Ordering::Relaxed);
    s.pretend = true;
    s.disk = Some((7_700 * MB, 994_000 * MB));
    s.phase = Phase::Ready;
    s.add(items("/Users/you", s.now));
}

/// Every build was used today, so none can go.
pub fn busy(s: &mut Ui) {
    fill(s);
    for e in s.all.iter_mut().filter(|e| e.item.kind == Kind::Build) {
        e.item.can = Can::InUse;
        e.item.used_ms = s.now;
        e.picked = false;
    }
}

/// Straight after the move, with everything still able to come back.
pub fn done(s: &mut Ui) {
    fill(s);
    for e in s.all.iter_mut().filter(|e| e.picked) {
        e.picked = false;
        e.at = At::Trash;
        e.moved = Some(Trashed {
            from: e.item.path.clone(),
            at: Some(e.item.path.clone()),
            ..Trashed::default()
        });
    }
    s.arrange();
    s.phase = Phase::Done;
}

pub fn scanning(s: &mut Ui) {
    fill(s);
    let some = s
        .all
        .iter()
        .step_by(3)
        .map(|e| e.item.clone())
        .collect::<Vec<_>>();
    s.all.clear();
    s.add(some);
    s.phase = Phase::Scanning;
    s.read = 48_640;
}

/// The settings, with a schedule on.
pub fn settings(s: &mut Ui) {
    fill(s);
    s.cfg.folders = vec![
        format!("{}/code", s.home).into(),
        format!("{}/ml", s.home).into(),
    ];
    s.cfg.keep = vec![format!("{}/code/engine", s.home).into()];
    s.cfg.schedule.every = Some(worktrash::config::Every::Week);
    s.cfg.schedule.below = 10;
    s.open_settings();
}

/// What all projects share, listed too.
pub fn shared(s: &mut Ui) {
    fill(s);
    let row = |name: &str, tech, mb, days, can, why: &str| {
        let r = (
            Kind::Shared,
            "~/.shared/x",
            tech,
            mb,
            days,
            "fills up again as you install",
        );
        let mut i = item(&s.home, s.now, r, can, why);
        i.path = format!("{}/.shared/{name}", s.home).into();
        i.name = name.into();
        i
    };
    let data = "the apps and data in it go too";
    let mut items = vec![
        row("Gradle cache", "Gradle cache", 5_300, 38, Can::Go, ""),
        row("npm cache", "npm cache", 3_300, 0, Can::InUse, "in use"),
        row(
            "Playwright browsers",
            "Playwright browsers",
            1_900,
            61,
            Can::Go,
            "",
        ),
        row(
            "iPhone 17, iOS 26.1",
            "iOS simulator",
            6_200,
            33,
            Can::Ask,
            data,
        ),
    ];
    if let Some(i) = items.last_mut() {
        i.source = Source::Simulator("demo".into());
    }
    s.cfg.shared = true;
    s.add(items);
}

/// Opened again after something was moved.
pub fn last(s: &mut Ui) {
    use worktrash::history::{Batch, Moved};
    fill(s);
    let moved = |name: &str, bytes| Moved {
        later: false,
        name: name.into(),
        kind: "builds".into(),
        bytes,
        trashed: Trashed::default(),
    };
    s.last = Some(Batch {
        n: 1,
        id: s.now - 3 * DAY_MS,
        moved: vec![moved("a", 4_100 * MB), moved("b", 2_000 * MB)],
    });
}

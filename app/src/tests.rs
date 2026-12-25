//! The window driven by clicks, with no window: the made-up folder, and one real folder of our own.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rune::{Env, Runtime};
use worktrash::config::Every;
use worktrash::rules::Kind;
use worktrash::sweep::Can;

use crate::model::{At, Phase, RowRef, Ui};
use crate::{demo, views, work};

fn window(s: Ui) -> Runtime<Ui> {
    let mut rt = Runtime::new(s, views::view, (1240.0, 800.0), Env::new(false, 1.0));
    rt.frame(0.0);
    rt
}

fn demo_window() -> Runtime<Ui> {
    let mut s = Ui::new(PathBuf::from("/"));
    s.wake = Some(Arc::new(|| {}));
    demo::fill(&mut s);
    window(s)
}

#[test]
fn big_counts_read_easily() {
    use crate::views::thousands;
    assert_eq!(
        [7, 640, 48_640, 1_234_567].map(thousands),
        ["7", "640", "48,640", "1,234,567"]
    );
}

/// Draws again after a test changed the state itself.
fn redraw(rt: &mut Runtime<Ui>) {
    rt.update(|_, _| {});
    rt.frame(0.0);
}

fn click(rt: &mut Runtime<Ui>, key: &str) {
    redraw(rt);
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

/// Listens until `done`, or gives up after five seconds.
fn wait(s: &mut Ui, done: impl Fn(&Ui) -> bool) {
    let end = Instant::now() + Duration::from_secs(5);
    let mut t = 0.0;
    while !done(s) {
        assert!(Instant::now() < end, "stuck in {:?}", s.phase);
        t += 1.0;
        s.listen(t);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn it_opens_with_a_month_picked_and_the_ruler_changes_that() {
    let mut rt = demo_window();
    assert_eq!(rt.state.picked().0, 25);
    rt.state.set_stop(0);
    assert_eq!(rt.state.picked().0, 32, "all but the two in use");
    rt.state.set_stop(8);
    assert_eq!(rt.state.picked().0, 0);
}

#[test]
fn a_bar_says_what_picking_its_stop_picks() {
    let mut rt = demo_window();
    let bars = rt.state.reach();
    assert!(bars[0] > bars[8] && bars.is_sorted_by(|a, b| a >= b));
    for (stop, bytes) in bars.into_iter().enumerate() {
        rt.state.set_stop(stop);
        assert_eq!(rt.state.picked().1, bytes, "stop {stop}");
        assert_eq!(rt.state.reach(), bars, "the ruler moves, the bars don't");
    }
    rt.state.drop_all();
    assert_eq!(rt.state.reach(), bars, "nor do they follow single clicks");
}

/// A build old enough to go whole takes its old parts along: the bars count them once.
#[test]
fn a_bar_counts_old_parts_once() {
    let mut rt = demo_window();
    let now = rt.state.now;
    let of = |e: &&mut crate::model::Entry| {
        e.item.kind == Kind::Build && e.item.path.ends_with("harbor/target")
    };
    let whole = rt.state.all.iter_mut().find(of).expect("harbor");
    whole.item.can = Can::Go;
    whole.item.used_ms = now - 10 * 86_400_000;
    let bars = rt.state.reach();
    for (stop, bytes) in bars.into_iter().enumerate() {
        rt.state.set_stop(stop);
        assert_eq!(rt.state.picked().1, bytes, "stop {stop}");
    }
}

#[test]
fn select_all_leaves_what_is_in_use_and_clicks_again_to_none() {
    let mut rt = demo_window();
    click(&mut rt, "select-all");
    assert_eq!(rt.state.picked().0, 32);
    assert!(
        rt.state
            .all
            .iter()
            .filter(|e| e.picked)
            .all(|e| e.item.can == Can::Go)
    );
    click(&mut rt, "select-all");
    assert_eq!(rt.state.picked().0, 0);
}

#[test]
fn a_kind_and_a_tile_switch_only_themselves() {
    let mut rt = demo_window();
    rt.state.drop_all();
    rt.frame(0.0);
    click(&mut rt, "legend-caches");
    let kinds: Vec<Kind> = rt
        .state
        .all
        .iter()
        .filter(|e| e.picked)
        .map(|e| e.item.kind)
        .collect();
    assert_eq!(kinds, [Kind::Cache; 4]);
    click(&mut rt, "tile-/Users/you/code/engine/target");
    assert_eq!(rt.state.picked().0, 5);
}

#[test]
fn a_kind_found_last_shows_at_the_top_of_the_list() {
    let mut s = Ui::new(PathBuf::from("/"));
    demo::fill(&mut s);
    let (trees, rest): (Vec<_>, Vec<_>) = s
        .all
        .drain(..)
        .map(|e| e.item)
        .partition(|i| i.kind == Kind::Worktree);
    s.add(rest);
    let mut rt = window(s);
    let top = rt.find("deps").expect("first header").1;
    rt.update(move |s, _| s.add(trees));
    for n in 1..90 {
        rt.frame(f64::from(n) / 60.0);
    }
    let (_, y) = rt.find("worktrees").expect("the new header is in view");
    assert!((y - top).abs() < 2.0, "{y} is not where {top} was");
}

#[test]
fn finding_narrows_select_all() {
    let mut rt = demo_window();
    rt.state.drop_all();
    rt.state.find.text = "voices".into();
    rt.state.arrange();
    rt.frame(0.0);
    click(&mut rt, "select-all");
    assert_eq!(rt.state.picked().0, 2);
}

#[test]
fn what_holds_work_says_why_and_is_never_on_the_map() {
    let mut rt = demo_window();
    rt.state.show_stay = true;
    rt.state.arrange();
    let stay = rt
        .state
        .rows
        .iter()
        .filter(|r| matches!(r, RowRef::Stay(_)))
        .count();
    assert_eq!(stay, 3);
    let on_map: Vec<usize> = rt
        .state
        .tiles(800.0, 600.0)
        .into_iter()
        .flat_map(|t| t.of)
        .collect();
    assert!(
        on_map
            .iter()
            .all(|&n| rt.state.all[n].item.can != Can::Stay)
    );
    assert_eq!(on_map.len(), 25, "and everything old enough is");
}

#[test]
fn the_map_shows_what_the_ruler_picks_and_nothing_more_recent() {
    let mut rt = demo_window();
    let (orbit, engine) = (
        "tile-/Users/you/code/orbit/target",  // 12 days
        "tile-/Users/you/code/engine/target", // 41 days
    );
    let sees = |rt: &mut Runtime<Ui>, key: &str| {
        // Leaving tiles shrink away first.
        for n in 0..90 {
            redraw(rt);
            rt.frame(f64::from(n) / 60.0);
        }
        rt.find(key).is_some()
    };
    assert!(sees(&mut rt, engine) && !sees(&mut rt, orbit));
    assert_eq!(rt.state.recent().0, 9);

    // Clicked off, it stays to be clicked on again.
    click(&mut rt, engine);
    assert_eq!(rt.state.picked().0, 24);
    assert!(sees(&mut rt, engine));

    rt.state.set_stop(2);
    assert!(sees(&mut rt, orbit), "a week lets it in");
    rt.state.set_stop(5);
    assert!(!sees(&mut rt, engine) && !sees(&mut rt, orbit));

    // Picked in the list, a recent one joins the map: what will go is always in sight.
    let n = rt
        .state
        .all
        .iter()
        .position(|e| e.key.ends_with("orbit/target"));
    rt.state.toggle(n.expect("orbit"));
    assert!(sees(&mut rt, orbit));

    rt.state.set_stop(8);
    assert!(rt.state.tiles(800.0, 600.0).is_empty());
}

#[test]
fn trash_then_put_back_ends_where_it_began() {
    let mut rt = demo_window();
    let before = rt.state.picked();
    click(&mut rt, "go");
    assert_eq!(rt.state.phase, Phase::Trashing);
    wait(&mut rt.state, |s| s.phase == Phase::Done);
    assert_eq!((rt.state.picked().0, rt.state.in_trash()), (0, before));
    rt.state.settle();
    rt.frame(0.0);
    click(&mut rt, "side-Put back");
    wait(&mut rt.state, |s| s.phase == Phase::Ready);
    assert_eq!((rt.state.picked(), rt.state.in_trash().0), (before, 0));
}

#[test]
fn deleting_for_good_asks_first() {
    let mut rt = demo_window();
    click(&mut rt, "go");
    wait(&mut rt.state, |s| s.phase == Phase::Done);
    rt.frame(0.0);
    let bytes = rt.state.in_trash().1;
    click(&mut rt, "go");
    assert_eq!((rt.state.phase, rt.state.freed), (Phase::Sure, 0));
    click(&mut rt, "go");
    wait(&mut rt.state, |s| s.phase == Phase::Ready);
    assert_eq!((rt.state.freed, rt.state.in_trash().0), (bytes, 0));
}

#[cfg(unix)]
#[test]
fn a_real_folder_goes_to_the_trash_and_comes_back() {
    let root = std::env::temp_dir().join(format!("worktrash-app-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let modules = root.join("code/shop/node_modules");
    std::fs::create_dir_all(&modules).expect("dirs");
    std::fs::write(root.join("code/shop/package.json"), "{}").expect("write");
    std::fs::write(modules.join("a.js"), vec![1u8; 2_000_000]).expect("write");
    let old = std::time::SystemTime::now() - Duration::from_hours(24 * 60);
    for p in [
        modules.join("a.js"),
        modules.clone(),
        root.join("code/shop/package.json"),
    ] {
        std::fs::File::open(p)
            .expect("open")
            .set_modified(old)
            .expect("mtime");
    }
    // SAFETY: the only test here that reaches the disk, so nothing else reads them.
    unsafe {
        std::env::set_var("WORKTRASH_TRASH_DIR", root.join("bin"));
        std::env::set_var("WORKTRASH_CONFIG_DIR", root.join("config"));
    }
    let mut s = Ui::new(root.join("code"));
    s.wake = Some(Arc::new(|| {}));
    let line = work::Line {
        tx: s.tx.clone(),
        wake: Arc::new(|| {}),
    };
    work::scan(line, s.options());
    wait(&mut s, |s| s.phase == Phase::Ready);
    assert_eq!(s.picked().0, 1);
    s.trash();
    wait(&mut s, |s| s.phase == Phase::Done);
    assert!(!modules.exists() && root.join("bin/node_modules/a.js").exists());
    s.put_back();
    wait(&mut s, |s| s.phase == Phase::Ready);
    assert!(modules.join("a.js").exists());

    // Kept from the list, it stays for the command line too, until it's let go again.
    let n = |s: &Ui| {
        let at = s.all.iter().position(|e| e.item.kind == Kind::Deps);
        at.expect("listed")
    };
    s.keep(n(&s), true);
    assert_eq!((s.picked().0, s.stay().0), (0, 1));
    let saved = worktrash::config::load().expect("settings").keep;
    assert_eq!(saved, [s.all[n(&s)].item.path.clone()]);
    s.keep(n(&s), false);
    assert_eq!((s.picked().0, s.stay().0), (1, 0));

    // A new window still knows what the old one moved.
    s.trash();
    wait(&mut s, |s| s.phase == Phase::Done);
    let mut s = Ui::new(root.join("code"));
    s.wake = Some(Arc::new(|| {}));
    let line = work::Line {
        tx: s.tx.clone(),
        wake: Arc::new(|| {}),
    };
    work::scan(line, s.options());
    wait(&mut s, |s| s.phase == Phase::Ready);
    assert_eq!((s.all.len(), s.last.is_some()), (0, true));
    s.put_back();
    wait(&mut s, |s| s.phase == Phase::Ready && !s.all.is_empty());
    assert!(modules.join("a.js").exists() && s.last.is_none());

    // Settings nobody can read: it says so, and nothing goes.
    std::fs::write(root.join("config/config"), "keeep = /x").expect("write");
    s.configure(worktrash::config::load(), true);
    assert!(s.notice.as_ref().is_some_and(|n| n.contains("line 1")));
    s.trash();
    wait(&mut s, |s| s.phase == Phase::Ready);
    assert!(modules.exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_build_picked_whole_takes_its_old_parts_along_once() {
    let mut rt = demo_window();
    rt.state.drop_all();
    let n = |rt: &Runtime<Ui>, k: Kind| {
        let all = rt.state.all.iter();
        let mut of = all.enumerate().filter(|(_, e)| e.item.kind == k);
        of.find(|(_, e)| e.item.path.ends_with("harbor/target"))
            .expect("harbor")
            .0
    };
    let (trim, whole) = (n(&rt, Kind::Trim), n(&rt, Kind::Build));
    rt.state.toggle(trim);
    assert_eq!(rt.state.picked(), (1, 2_900_000_000));
    rt.state.toggle(whole);
    assert_eq!(rt.state.picked(), (1, 4_300_000_000));
    click(&mut rt, "go");
    wait(&mut rt.state, |s| s.phase == Phase::Done);
    assert_eq!((rt.state.in_trash().0, rt.state.picked().0), (1, 0));
    rt.state.put_back();
    wait(&mut rt.state, |s| s.phase == Phase::Ready);
    assert!(
        rt.state
            .all
            .iter()
            .any(|e| e.item.kind == Kind::Trim && e.at == At::Disk)
    );
}

#[test]
fn the_settings_open_change_and_close() {
    let mut rt = demo_window();
    click(&mut rt, "settings");
    assert!(rt.find("go").is_some() && rt.find("select-all").is_none());
    click(&mut rt, "every-Weekly");
    assert_eq!(rt.state.cfg.schedule.every, Some(Every::Week));
    click(&mut rt, "does-Move to the Trash");
    assert!(rt.state.cfg.schedule.clean);
    click(&mut rt, "shared");
    assert!(rt.state.cfg.shared);
    click(&mut rt, "go");
    assert!(rt.state.settings.is_none() && rt.find("select-all").is_some());
}

#[test]
fn what_holds_something_of_its_own_is_only_picked_by_hand() {
    let mut s = Ui::new(PathBuf::from("/"));
    s.wake = Some(Arc::new(|| {}));
    demo::shared(&mut s);
    let mut rt = window(s);
    let sim = |rt: &Runtime<Ui>| {
        let at = rt.state.all.iter().position(|e| e.item.is_final());
        at.expect("a simulator")
    };
    click(&mut rt, "select-all");
    assert!(!rt.state.all[sim(&rt)].picked);
    let n = sim(&rt);
    rt.state.toggle(n);
    redraw(&mut rt);
    assert!(rt.find("finals").is_some(), "it says it can't be put back");
}

#[test]
fn a_kind_with_nothing_to_delete_is_off_and_says_why() {
    let mut s = Ui::new(PathBuf::from("/"));
    s.wake = Some(Arc::new(|| {}));
    demo::busy(&mut s);
    let mut rt = window(s);
    let before = rt.state.picked();
    let why = "Nothing to delete: all 11 builds were used in the last 24 hours";
    assert_eq!(rt.state.nothing(Some(Kind::Build)).as_deref(), Some(why));
    for key in ["legend-builds", "builds"] {
        // The list is long: bring its heading into view.
        rt.state.find.text = if key == "builds" { "target" } else { "" }.into();
        rt.state.arrange();
        click(&mut rt, key);
        assert_eq!(rt.state.picked(), before, "{key} picks nothing");
    }
    rt.state.find.text.clear();
    rt.state.arrange();
    assert_eq!(rt.state.nothing(Some(Kind::Cache)), None);
    assert_eq!(rt.state.nothing(None), None, "the other kinds can still go");

    // One picked by hand can be dropped from the top again.
    let n = rt.state.listed(Some(Kind::Build))[0];
    rt.state.toggle(n);
    assert_eq!(rt.state.nothing(Some(Kind::Build)), None);
    click(&mut rt, "legend-builds");
    assert_eq!(rt.state.picked(), before);
}

#[test]
fn one_folder_in_use_is_not_picked_by_its_kind() {
    let mut s = Ui::new(PathBuf::from("/"));
    demo::busy(&mut s);
    let first = s.all.iter().position(|e| e.item.kind == Kind::Build);
    let keep = s.all[first.expect("a build")].key.clone();
    s.all
        .retain(|e| e.item.kind != Kind::Build || e.key == keep);
    s.arrange();
    let mut rt = window(s);
    let before = rt.state.picked();
    click(&mut rt, "legend-builds");
    assert_eq!(rt.state.picked(), before);
}

//! The budgets of proposal §4.6 for a project of 5,000 assets (S3), at the core: how long the
//! first scan and the index take, how long a refresh that finds nothing takes (what every
//! watcher batch costs), and how long the folder listing and the used-by of an asset take.
//! The numbers are printed (`cargo test -p prism_studio_core --release --test budget --
//! --nocapture`) and recorded in `docs/studio.md`; the asserts are the budgets with room for a
//! debug build.

use std::time::{Duration, Instant};

use prism_studio_core::bench::generate_project;
use prism_studio_core::kind::KindRegistry;
use prism_studio_core::session::{LibraryStatus, Session};
use prism_studio_core::{Library, Project};

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

#[test]
fn five_thousand_assets_scan_index_and_refresh_within_budget() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("big");
    let t = Instant::now();
    let made = generate_project(&root, 5000).unwrap();
    println!("BUDGET generated {made:?} in {:.0} ms", ms(t.elapsed()));
    assert_eq!(made.assets, 5000);
    assert!(made.dirs >= 200, "{made:?}");

    let project = Project::open(&root).unwrap();
    let reg = KindRegistry::builtin();

    // the first scan and the index: a cold start
    let t = Instant::now();
    let mut lib = Library::load(&project, &reg).unwrap();
    let cold = t.elapsed();
    println!(
        "BUDGET cold scan + index: {:.0} ms ({} assets, {} references)",
        ms(cold),
        lib.len(),
        lib.index().reference_count()
    );
    assert_eq!(lib.len(), 5000);
    assert!(lib.index().reference_count() >= made.references / 2);
    assert!(
        lib.index().dangling().is_empty(),
        "every generated reference resolves"
    );

    // the same again with hashes reused (size and mtime unchanged): what a restart of the scan costs
    let t = Instant::now();
    let r = lib.refresh(&project, &reg).unwrap();
    let warm = t.elapsed();
    println!("BUDGET refresh with nothing changed: {:.0} ms", ms(warm));
    assert!(r.is_empty());

    // one file changed: the refresh finds exactly it
    let one = root.join("assets/materials/g00/materials_4.mat.ron");
    let text = std::fs::read_to_string(&one).unwrap();
    std::fs::write(&one, format!("{text}// touched\n")).unwrap();
    let t = Instant::now();
    let r = lib.refresh(&project, &reg).unwrap();
    println!(
        "BUDGET refresh after one edit: {:.0} ms ({} changed)",
        ms(t.elapsed()),
        r.changed.len()
    );
    assert_eq!(r.changed, ["materials/g00/materials_4.mat.ron"]);

    // listing a folder and asking who uses an asset
    let t = Instant::now();
    for _ in 0..1000 {
        std::hint::black_box(lib.children("textures/g07"));
    }
    println!("BUDGET children(): {:.3} ms each", ms(t.elapsed()) / 1000.0);
    let t = Instant::now();
    for i in 0..1000 {
        std::hint::black_box(lib.used_by(&format!(
            "textures/g{:02}/textures_{}.png",
            (i / 10) % 50,
            i
        )));
    }
    println!("BUDGET used_by(): {:.4} ms each", ms(t.elapsed()) / 1000.0);

    // the session opens it with the scan on a background thread: the call returns at once
    let t = Instant::now();
    let mut s = Session::open(&root, None).unwrap();
    let opened = t.elapsed();
    let status = s.wait_library(Duration::from_secs(60));
    let ready = t.elapsed();
    println!(
        "BUDGET Session::open returned in {:.0} ms; library ready after {:.0} ms",
        ms(opened),
        ms(ready)
    );
    assert_eq!(status, LibraryStatus::Ready);
    assert!(
        opened < Duration::from_millis(500),
        "opening must not wait for the scan ({opened:?})"
    );
    // §4.6: open a project of 5,000 assets under 3 s to a usable browser
    assert!(ready < Duration::from_secs(3), "{ready:?}");
    assert!(cold < Duration::from_secs(3), "{cold:?}");
}

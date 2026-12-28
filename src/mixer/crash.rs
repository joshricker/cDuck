// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Test a controller exit with real journal files and simulated app sliders.
//! No Windows playback device or cDuck settings are opened.
use super::{
    Gate, Journal, Limits, Mixer, same,
    tests::{DUCK, channel, scratch},
};
use std::{collections::HashSet, env, fs, path::Path, process::Command};
use windows::core::GUID;

const RELEASE: Limits = Limits {
    reduction: 0.25,
    ..DUCK
};

fn interrupted_frame(dir: &Path) -> ! {
    let mut book = Journal::open(dir).unwrap();
    let mut first = channel();
    let mut second = channel();
    second.group = "another app".into();
    second.volume.set(0.5);
    let a = first.stage("one", &mut book, Some(DUCK), None).unwrap();
    let b = second.stage("two", &mut book, Some(DUCK), None).unwrap();
    book.commit(a.into_iter().chain(b)).unwrap();

    // The controller dies after adjusting just one of two Windows sliders.
    let a = first.stage("one", &mut book, Some(RELEASE), None).unwrap();
    let _b = second.stage("two", &mut book, Some(RELEASE), None).unwrap();
    book.flush().unwrap();
    a.unwrap().finish(&mut book, true).unwrap();
    assert!(same(first.volume.get(), 0.6));
    assert!(same(second.volume.get(), 0.2));
    // Exit without unwinding the stack or running any cDuck destructors.
    std::process::exit(37)
}

#[test]
fn exit_partway_through_a_fade_recovers_both_apps() {
    const CHILD: &str = "CDUCK_TEST_INTERRUPTED_FRAME";
    if let Some(dir) = env::var_os(CHILD) {
        interrupted_frame(Path::new(&dir));
    }
    let dir = env::temp_dir().join(format!("cduck-exit-{:?}", GUID::new().unwrap()));
    fs::create_dir(&dir).unwrap();
    let child = Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            "mixer::crash::exit_partway_through_a_fade_recovers_both_apps",
        ])
        .env(CHILD, &dir)
        .output()
        .unwrap();
    assert_eq!(child.status.code(), Some(37), "{child:?}");

    let mut book = Journal::open(&dir).unwrap();
    assert_eq!(book.saved.len(), 2);
    // Both the old instance and an unambiguous successor must recover.
    let mut first = channel();
    first.gate = Gate::Pending;
    first.volume.set(0.6);
    let mut replacement = channel();
    replacement.gate = Gate::Pending;
    replacement.group = "another app".into();
    replacement.volume.set(0.2);
    let live = HashSet::from(["one".to_owned(), "new".to_owned()]);
    first.reconnect("one", &mut book, &live, true).unwrap();
    replacement
        .reconnect("new", &mut book, &live, true)
        .unwrap();
    first.drive("one", &mut book, None, None).unwrap();
    assert_eq!(first.volume.get(), 0.8);
    // Restarting during another duck must not compound the reduction.
    replacement
        .drive("new", &mut book, Some(DUCK), None)
        .unwrap();
    assert!(same(replacement.volume.get(), 0.2));
    replacement.drive("new", &mut book, None, None).unwrap();
    assert_eq!(replacement.volume.get(), 0.5);
    assert!(!book.path.exists());
    fs::remove_dir(dir).unwrap();
}

#[test]
fn disk_errors_stop_the_whole_frame_without_losing_prior_levels() {
    let mut book = scratch();
    let mut app = channel();
    app.drive("one", &mut book, Some(DUCK), None).unwrap();
    let before = fs::read(&book.path).unwrap();
    let blocker = book.path.with_extension("tmp");
    fs::create_dir(&blocker).unwrap();
    let mut new = channel();
    let a = app.stage("one", &mut book, Some(RELEASE), None).unwrap();
    let b = new.stage("new", &mut book, Some(DUCK), None).unwrap();
    assert!(book.commit(a.into_iter().chain(b)).is_err());
    assert!(same(app.volume.get(), 0.32));
    assert_eq!(new.volume.get(), 0.8);
    assert_eq!(book.saved.len(), 1);
    assert_eq!(book.saved["one"].last, app.volume.get());
    assert_eq!(fs::read(&book.path).unwrap(), before);
    fs::remove_dir(&blocker).unwrap();
    app.drive("one", &mut book, None, None).unwrap();
    assert_eq!(app.volume.get(), 0.8);
    assert!(!book.path.exists());
}

#[test]
fn a_manual_change_during_storage_wins() {
    let mut book = scratch();
    let mut app = channel();
    let change = app
        .stage("one", &mut book, Some(DUCK), None)
        .unwrap()
        .unwrap();
    book.flush().unwrap();
    change.channel.volume.set(0.41);
    change.finish(&mut book, true).unwrap();
    app.drive("one", &mut book, Some(DUCK), None).unwrap();
    assert_eq!(app.volume.get(), 0.41);
    assert!(matches!(app.gate, Gate::Manual));
    assert!(!book.path.exists());
}

#[test]
fn restart_keeps_manual_changes_and_only_matches_unconfirmed_steps() {
    let dir = env::temp_dir().join(format!("cduck-hold-{:?}", GUID::new().unwrap()));
    for (level, settled) in [(0.47, false), (0.32, true)] {
        let mut book = Journal::open(&dir).unwrap();
        let mut app = channel();
        app.drive("one", &mut book, Some(DUCK), None).unwrap();
        app.drive("one", &mut book, Some(RELEASE), None).unwrap();
        if settled {
            // A hold confirms the last write. The earlier level can now
            // be chosen by the user without reviving an obsolete match.
            app.drive("one", &mut book, Some(RELEASE), None).unwrap();
            assert!(!book.dirty);
        }
        drop(book);
        let mut book = Journal::open(&dir).unwrap();
        assert_eq!(book.saved["one"].previous.is_none(), settled);
        app.volume.set(level);
        app.gate = Gate::Pending;
        app.reconnect("one", &mut book, &HashSet::new(), true)
            .unwrap();
        app.drive("one", &mut book, None, None).unwrap();
        assert_eq!(app.volume.get(), level);
        assert!(!book.path.exists());
    }
    fs::remove_dir(dir).unwrap();
}

#[test]
fn a_damaged_journal_disables_ducking_and_preserves_the_file() {
    let dir = env::temp_dir().join(format!("cduck-invalid-{:?}", GUID::new().unwrap()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("volumes.json");
    fs::write(&path, b"{").unwrap();
    let mixer = Mixer::new(&dir);
    assert!(mixer.journal.is_none());
    assert!(mixer.warning().unwrap().contains("volumes.json"));
    drop(mixer);
    assert_eq!(fs::read(&path).unwrap(), b"{");
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

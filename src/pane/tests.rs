use super::*;

/// ↓ / ↑ while typing a name go round the names that match.
#[test]
fn stepping_through_names_that_match() {
    let dir = std::env::temp_dir().join(format!("duopane-quickstep-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for name in ["Anna", "John 1", "Mary", "John 2", "Johnny"] {
        std::fs::create_dir_all(dir.join(name)).unwrap();
    }
    let mut p = Pane::new(&dir, false, false, SortKey::Name, true);
    while p.is_loading() {
        let _ = p.poll_loading();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let at = |p: &Pane| p.entries[p.cursor].name.clone();
    assert!(p.quick_find("john"));
    assert_eq!(at(&p), "John 1");
    p.quick_step("john", 1);
    assert_eq!(at(&p), "John 2");
    p.quick_step("john", 1);
    assert_eq!(at(&p), "Johnny");
    p.quick_step("john", 1);
    assert_eq!(at(&p), "John 1", "round to the first");
    p.quick_step("john", -1);
    assert_eq!(at(&p), "Johnny", "and back to the last");
    // Only one that matches: it stays there.
    p.quick_find("mary");
    p.quick_step("mary", 1);
    assert_eq!(at(&p), "Mary");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn natural_sorting() {
    assert_eq!(natural_cmp("file2", "file10"), Ordering::Less);
    assert_eq!(natural_cmp("B", "a"), Ordering::Greater);
    assert_eq!(natural_cmp("x", "x"), Ordering::Equal);
    // Accents and punctuation don't count; their order is still fixed.
    assert_eq!(natural_cmp("Éric Serra", "Eagles"), Ordering::Greater);
    assert_eq!(natural_cmp("Éric Serra", "ZZ Top"), Ordering::Less);
    assert_eq!(natural_cmp("“Weird Al” Yankovic", "Wolfmother"), Ordering::Less);
    assert_eq!(natural_cmp("“Weird Al” Yankovic", "Van Halen"), Ordering::Greater);
    assert_eq!(natural_cmp("...", "a"), Ordering::Less);
    assert_ne!(natural_cmp("Eric", "Éric"), Ordering::Equal);
    assert_eq!(natural_cmp("track 9", "Track 10"), Ordering::Less);
    // Nordic letters, by language.
    let order = |lang, names: &[&str]| {
        let mut v = names.to_vec();
        v.sort_by(|a, b| natural(&sort_key(a, lang), &sort_key(b, lang)));
        v.join(" ")
    };
    let names = ["Öland", "Åre", "Zorn", "Ärla", "Oslo", "Øresund", "Aalto"];
    assert_eq!(order(collation_for("sv_SE.UTF-8"), &names), "Aalto Oslo Zorn Åre Ärla Öland Øresund");
    assert_eq!(order(collation_for("da_DK"), &names), "Aalto Oslo Zorn Ärla Öland Øresund Åre");
    assert_eq!(order(collation_for("en_US.UTF-8"), &names), "Aalto Åre Ärla Öland Øresund Oslo Zorn");
}

#[test]
fn masks() {
    let m = Mask::parse("*.jpg;*.PNG");
    assert!(m.matches("Cat.JPG", false));
    assert!(m.matches("a.png", false));
    assert!(!m.matches("a.jpg", true)); // folders need a trailing "/"
    assert!(!m.matches("a.gif", false));
    let m = Mask::parse("*.txt | readme*");
    assert!(m.matches("notes.txt", false));
    assert!(!m.matches("README.txt", false));
    let m = Mask::parse("src*/");
    assert!(m.matches("src-old", true));
    assert!(!m.matches("src-old", false));
    let m = Mask::parse("*.*");
    assert!(m.matches("Makefile", false));
    let m = Mask::parse("report-??.pdf");
    assert!(m.matches("report-07.pdf", false));
    assert!(!m.matches("report-7.pdf", false));
    let m = Mask::parse("| *.tmp");
    assert!(m.matches("a.txt", false));
    assert!(!m.matches("a.tmp", false));
}

#[test]
fn changes_on_disk_are_noticed_without_waiting_on_the_disk() {
    let dir = std::env::temp_dir().join(format!("duopane-watch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("old.txt"), "x").unwrap();
    let mut p = Pane::new(&dir, false, false, SortKey::Name, true);
    assert!(p.entries.iter().any(|e| e.name == "old.txt"));
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(dir.join("new.txt"), "x").unwrap();
    let t = Instant::now();
    while !p.entries.iter().any(|e| e.name == "new.txt") {
        // Never waits for the answer itself; it comes back on a later call.
        let call = Instant::now();
        let waited = p.watch_disk();
        assert!(call.elapsed() < Duration::from_millis(50));
        assert!(waited.is_none_or(|(path, _)| path == dir), "only this folder is looked at");
        let _ = p.poll_loading();
        assert!(t.elapsed() < Duration::from_secs(5), "the new file never showed up");
        std::thread::sleep(Duration::from_millis(5));
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn within_gives_up_on_calls_that_hang() {
    assert_eq!(within(Duration::from_secs(5), || 7), Some(7));
    assert_eq!(within(Duration::from_millis(20), || std::thread::sleep(Duration::from_secs(2))), None);
    assert_eq!(crate::places::network_mount_of(&std::env::temp_dir().join("x")).map(|m| m.1), None);
}

#[test]
fn filter_same_type_and_compare() {
    let base = std::env::temp_dir().join(format!("duopane-filter-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (a, b) = (base.join("a"), base.join("b"));
    for d in [&a, &b] {
        std::fs::create_dir_all(d.join("both")).unwrap();
    }
    std::fs::create_dir_all(a.join("Photos")).unwrap();
    for (name, len) in [("a1.jpg", 1), ("a2.JPG", 2), ("notes.txt", 3), ("photo-list.md", 4), ("same.txt", 5), ("newer.txt", 6), ("bigger.txt", 7)] {
        std::fs::write(a.join(name), vec![0u8; len]).unwrap();
    }
    for (name, len) in [("same.txt", 5), ("newer.txt", 6), ("bigger.txt", 70), ("only-b.txt", 1)] {
        std::fs::write(b.join(name), vec![0u8; len]).unwrap();
    }
    // newer.txt: older on the right.
    let old = std::time::SystemTime::now() - Duration::from_secs(3600);
    std::fs::File::options().write(true).open(b.join("newer.txt")).unwrap().set_modified(old).unwrap();
    for n in ["same.txt", "bigger.txt"] {
        let t = std::fs::metadata(a.join(n)).unwrap().modified().unwrap();
        std::fs::File::options().write(true).open(b.join(n)).unwrap().set_modified(t).unwrap();
    }

    let mut p = Pane::new(&a, false, true, SortKey::Name, true);
    let names = |p: &Pane| p.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>().join(" ");
    // Filtering: contains, ignoring case, folders too; ".." stays.
    p.set_filter("photo");
    assert_eq!(names(&p), ".. Photos photo-list.md");
    p.set_filter("*.jpg");
    assert_eq!(names(&p), ".. a1.jpg a2.JPG");
    // What the filter hides isn't acted on, even if it was selected before.
    p.set_filter("");
    p.select_all();
    p.set_filter("notes");
    assert_eq!(p.targets(), vec![a.join("notes.txt")]);
    p.set_filter("");
    p.selected.clear();

    // Same type: from the cursor, case doesn't matter.
    p.set_cursor_to_name("a1.jpg");
    assert_eq!(p.select_same_type(true), 2);
    assert!(p.selected.contains("a2.JPG") && p.selected.len() == 2);
    p.select_same_type(false);
    assert!(p.selected.is_empty());

    // Going to another folder drops the filter.
    p.set_filter("zzz");
    p.filtering = true;
    p.navigate(&b).unwrap();
    assert!(p.filter.is_empty() && !p.filtering);
    assert!(p.entries.iter().any(|e| e.name == "only-b.txt"));

    let left = Pane::new(&a, false, true, SortKey::Name, true);
    let right = Pane::new(&b, false, true, SortKey::Name, true);
    let (l, r) = compare(&left, &right);
    let sorted = |s: HashSet<String>| {
        let mut v: Vec<String> = s.into_iter().collect();
        v.sort();
        v.join(" ")
    };
    assert_eq!(sorted(l), "Photos a1.jpg a2.JPG bigger.txt newer.txt notes.txt photo-list.md");
    assert_eq!(sorted(r), "bigger.txt only-b.txt");
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn second_sort() {
    let dir = std::env::temp_dir().join(format!("duopane-thensort-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (name, len) in [("b.jpg", 30), ("a.jpg", 10), ("c.jpg", 20), ("z.txt", 5), ("y.txt", 50)] {
        std::fs::write(dir.join(name), vec![0u8; len]).unwrap();
    }
    let mut p = Pane::new(&dir, false, false, SortKey::Name, true);
    let names = |p: &Pane| p.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>().join(" ");
    p.set_sort(SortKey::Extension);
    assert_eq!(names(&p), "a.jpg b.jpg c.jpg y.txt z.txt", "type, then name");
    p.set_then_sort(SortKey::Size);
    assert_eq!(names(&p), "a.jpg c.jpg b.jpg z.txt y.txt", "type, then smallest first");
    p.set_then_sort(SortKey::Size);
    assert_eq!(names(&p), "b.jpg c.jpg a.jpg y.txt z.txt", "type, then largest first");
    // Reversing the first sort leaves the second as it is.
    p.set_sort(SortKey::Extension);
    assert_eq!(names(&p), "y.txt z.txt b.jpg c.jpg a.jpg");
    // A third press turns it off; so does sorting by the same thing first.
    p.set_then_sort(SortKey::Size);
    assert_eq!(p.then, None);
    p.set_then_sort(SortKey::Size);
    p.set_sort(SortKey::Size);
    assert_eq!(p.then, None);
    p.set_then_sort(SortKey::Size);
    assert_eq!(p.then, None, "the first sort can't be the second too");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn deselecting_by_mask_takes_folders_too() {
    let dir = std::env::temp_dir().join(format!("duopane-demask-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("photos")).unwrap();
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("a.txt"), b"x").unwrap();
    let mut p = Pane::new(&dir, false, false, SortKey::Name, true);
    p.select_by_mask("*", true);
    assert_eq!(p.selected.len(), 1, "selecting * takes the files only");
    p.select_all();
    assert_eq!(p.selected.len(), 3);
    p.select_by_mask("p*", false);
    assert!(!p.selected.contains("photos"), "a folder is deselected by a plain mask");
    p.select_by_mask("* | src", false);
    assert_eq!(p.selected.iter().collect::<Vec<_>>(), ["src"], "exclusions still count");
    p.select_by_mask("*", false);
    assert!(p.selected.is_empty(), "* clears the whole selection");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dotdot_row() {
    let dir = std::env::temp_dir().join(format!("duopane-dotdot-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("a.txt"), b"x").unwrap();
    let mut p = Pane::new(&dir, false, true, SortKey::Name, true);
    assert_eq!(p.entries[0].name, "..");
    assert_eq!(p.entries[0].path, dir.parent().unwrap());
    p.set_cursor(0);
    assert!(p.targets().is_empty(), ".. must never be copied or deleted");
    p.select_all();
    assert!(!p.selected.contains(".."));
    assert_eq!(p.summary().0, 1); // one real folder
    p.sort = SortKey::Size;
    p.ascending = false;
    p.apply_view();
    assert_eq!(p.entries[0].name, "..", ".. stays on top whatever the sort");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Alt+Shift+Enter: every folder's size in the size column, folders in
/// size order once all are counted, counted again after a reload, and
/// forgotten in another folder.
#[test]
fn every_folder_counted() {
    let dir = std::env::temp_dir().join(format!("duopane-allsizes-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    for (f, n) in [("big/a", 900), ("big/deep/b", 100), ("small/c", 10), ("middle/d", 400)] {
        fs::create_dir_all(dir.join(f).parent().unwrap()).unwrap();
        fs::write(dir.join(f), vec![0u8; n]).unwrap();
    }
    fs::write(dir.join("file.txt"), [0u8; 5]).unwrap();
    let dir = dir.canonicalize().unwrap();
    let mut p = Pane::new(&dir, false, false, SortKey::Size, false);
    let names = |p: &Pane| p.entries.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
    let count = |p: &mut Pane| {
        let t = std::time::Instant::now();
        p.count_folders();
        while p.counting_folders() {
            assert!(t.elapsed() < Duration::from_secs(5), "never finished counting");
            std::thread::sleep(Duration::from_millis(2));
            p.count_folders();
        }
    };
    assert_eq!(p.folder_size(&dir.join("big")), (None, false), "nothing counted yet");
    p.count_all_folders();
    assert!(p.counting_all_left().is_some());
    count(&mut p);
    assert_eq!(p.counting_all_left(), None);
    assert_eq!(p.folder_size(&dir.join("big")), (Some(1000), false), "everything inside, however deep");
    assert_eq!(p.folder_size(&dir.join("small")), (Some(10), false));
    assert_eq!(names(&p), ["big", "middle", "small", "file.txt"], "biggest folder first, folders still before files");

    // After a reload (say a copy into it), every folder is counted again.
    fs::write(dir.join("small/e"), vec![0u8; 5000]).unwrap();
    p.reload();
    if p.is_loading() {
        let _ = settle(&mut p);
    }
    count(&mut p);
    assert_eq!(p.folder_size(&dir.join("small")), (Some(5010), false));
    assert_eq!(names(&p)[0], "small", "and sorted again");

    // Esc with nothing being counted does nothing (it's left for clearing the selection).
    assert!(!p.stop_counting());
    // Somewhere else, nothing is counted unless asked.
    p.navigate(&dir.join("big")).unwrap();
    if p.is_loading() {
        let _ = settle(&mut p);
    }
    p.count_folders();
    assert_eq!(p.folder_size(&dir.join("big/deep")), (None, false));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn stopping_the_count_keeps_what_was_found() {
    let dir = std::env::temp_dir().join(format!("duopane-stopsizes-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    for i in 0..50 {
        fs::create_dir_all(dir.join(format!("f{i}"))).unwrap();
    }
    let mut p = Pane::new(&dir, false, false, SortKey::Name, true);
    p.count_all_folders();
    assert!(p.stop_counting(), "Esc stops it");
    assert_eq!(p.counting_all_left(), None);
    assert!(!p.counting_folders());
    p.count_folders();
    assert!(!p.counting_folders(), "and it stays stopped");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn selected_folders_count_in_the_footer() {
    let dir = std::env::temp_dir().join(format!("duopane-sizes-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("music/old")).unwrap();
    fs::write(dir.join("music/a.flac"), [0u8; 300]).unwrap();
    fs::write(dir.join("music/old/b.flac"), [0u8; 200]).unwrap();
    fs::write(dir.join("notes.txt"), [0u8; 5]).unwrap();
    let mut p = Pane::new(&dir, false, true, SortKey::Name, true);
    p.select_all();
    p.count_folders();
    let t = std::time::Instant::now();
    while p.counting_folders() {
        assert!(t.elapsed() < Duration::from_secs(5), "never finished counting");
        std::thread::sleep(Duration::from_millis(2));
        p.count_folders();
    }
    assert_eq!(p.summary(), (1, 1, 2, 505, false), "the folder's 500 bytes and the file's 5");
    // Read again (as after a copy into it), it's counted afresh.
    fs::write(dir.join("music/c.flac"), [0u8; 100]).unwrap();
    p.reload();
    if p.is_loading() {
        let _ = settle(&mut p);
    }
    assert!(p.summary().4, "counting again");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn browse_into_archive() {
    use crate::fs_ops::{start, JobSpec};
    let dir = std::env::temp_dir().join(format!("duopane-inarc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("pics/2024")).unwrap();
    std::fs::write(dir.join("pics/2024/cat.jpg"), b"meow").unwrap();
    let arc = dir.join("pics.zip");
    let mut h = start(JobSpec::Pack { sources: vec![dir.join("pics")], archive: arc.clone(), format: crate::archive::Format::Zip, level: 6, delete_after: false });
    while !h.poll() {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let mut p = Pane::new(&dir, false, true, SortKey::Name, true);
    p.navigate(&arc).unwrap();
    assert!(p.archive.is_some());
    assert_eq!(p.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), vec!["..", "pics"]);
    p.navigate(&arc.join("pics/2024")).unwrap();
    assert_eq!(p.entries[1].name, "cat.jpg");
    assert_eq!(p.entries[1].size, 4);
    assert_eq!(p.real_dir(), dir.canonicalize().unwrap_or(dir.clone()));
    p.go_up().unwrap();
    p.go_up().unwrap();
    assert_eq!(p.path, arc);
    p.go_up().unwrap(); // out of the archive, cursor on it
    assert!(p.archive.is_none());
    assert_eq!(p.cursor_entry().unwrap().name, "pics.zip");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Waits for a background read, returning what `poll_loading` reported.
fn settle(p: &mut Pane) -> Result<bool, String> {
    let t = std::time::Instant::now();
    loop {
        if let Some(r) = p.poll_loading() {
            return r;
        }
        assert!(t.elapsed() < Duration::from_secs(5), "folder never finished loading");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The scroll helpers behind moving both panes together.
#[test]
fn scrolling_follows_the_cursor_and_stays_in_the_list() {
    let dir = std::env::temp_dir().join(format!("duopane-scroll-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    for i in 0..20 {
        fs::write(dir.join(format!("f{i:02}")), b"").unwrap();
    }
    let mut p = Pane::new(&dir, false, false, SortKey::Name, true);
    let row = 10.0;
    p.view_height = 50.0; // five rows show
    assert_eq!(p.max_offset(row), 150.0);
    assert_eq!(p.offset_showing_cursor(row), 0.0, "first row already shows");
    p.move_cursor(7, false);
    assert_eq!(p.offset_showing_cursor(row), 30.0, "just enough for row 7 to show whole");
    p.view_height = 45.0; // four and a half
    assert_eq!(p.offset_showing_cursor(row), 40.0, "whole rows: row 4 at the top");
    p.view_height = 50.0;
    p.scroll_by(30.0, row);
    p.scroll_by(30.0, row);
    assert_eq!(p.scroll_to, Some(60.0), "adds to where it's about to be");
    p.scroll_by(1000.0, row);
    assert_eq!(p.scroll_to, Some(150.0));
    p.scroll_by(-1000.0, row);
    assert_eq!(p.scroll_to, Some(0.0));
    p.scroll_to = Some(23.0);
    p.scroll_rows(2.0, row);
    assert_eq!(p.scroll_to, Some(40.0), "from the nearest row start");
    assert_eq!(p.cursor, 7, "still in view: stays");
    p.scroll_rows(6.0, row);
    assert_eq!((p.scroll_to, p.cursor), (Some(100.0), 10), "carried along at the top");
    p.scroll_rows(-9.0, row);
    assert_eq!((p.scroll_to, p.cursor), (Some(10.0), 5), "and at the bottom");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn slow_folders_load_in_the_background() {
    let dir = std::env::temp_dir().join(format!("duopane-bg-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("a/inner")).unwrap();
    fs::write(dir.join("a/x.txt"), b"x").unwrap();
    let dir = dir.canonicalize().unwrap();
    let mut p = Pane::new(&dir, false, false, SortKey::Name, true);
    p.load_wait = Duration::ZERO; // every read now finishes in the background

    p.navigate(&dir.join("a")).unwrap();
    assert!(p.is_loading());
    assert_eq!(p.path, dir, "keeps showing the old folder meanwhile");
    p.reload(); // ignored: mustn't cancel the navigation
    p.set_cursor_to_name("x.txt"); // remembered until the folder arrives
    assert_eq!(settle(&mut p), Ok(true));
    assert_eq!(p.path, dir.join("a"));
    assert_eq!(p.cursor_entry().unwrap().name, "x.txt");
    assert_eq!(p.back, vec![dir.clone()]);

    p.go_back().unwrap();
    assert_eq!(settle(&mut p), Ok(true));
    assert_eq!(p.path, dir);
    assert_eq!(p.cursor_entry().unwrap().name, "a", "cursor on the folder we came from");
    assert_eq!(p.forward, vec![dir.join("a")]);

    // The folder being shown disappears: the pane moves to its parent.
    p.navigate(&dir.join("a/inner")).unwrap();
    settle(&mut p).unwrap();
    fs::remove_dir_all(dir.join("a/inner")).unwrap();
    p.reload();
    assert_eq!(settle(&mut p), Ok(true));
    assert_eq!(p.path, dir.join("a"));

    assert!(p.navigate(&dir.join("missing")).is_ok());
    assert!(settle(&mut p).is_err());
    assert_eq!(p.path, dir.join("a"), "a failed read leaves the pane where it was");
    let _ = fs::remove_dir_all(&dir);
}

/// Flat view: every file below, named by its path from here; links to
/// folders aren't followed; hidden ones come with Ctrl+H; again goes back.
#[test]
fn flat_view() {
    let dir = std::env::temp_dir().join(format!("duopane-flat-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("music/old")).unwrap();
    fs::create_dir_all(dir.join(".cache")).unwrap();
    fs::create_dir_all(dir.join("empty")).unwrap();
    fs::write(dir.join("top.txt"), b"1").unwrap();
    fs::write(dir.join("music/a.flac"), b"22").unwrap();
    fs::write(dir.join("music/old/b.flac"), b"333").unwrap();
    fs::write(dir.join(".cache/junk"), b"").unwrap();
    #[cfg(unix)]
    {
        // A link back up would loop forever if it were followed.
        std::os::unix::fs::symlink(&dir, dir.join("music/loop")).unwrap();
        std::os::unix::fs::symlink(dir.join("top.txt"), dir.join("music/top-link")).unwrap();
    }
    let dir = dir.canonicalize().unwrap();
    let mut p = Pane::new(&dir, false, false, SortKey::Name, true);
    let wait = |p: &mut Pane| {
        let t = Instant::now();
        while p.is_loading() {
            p.poll_loading();
            assert!(t.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let names = |p: &Pane| p.entries.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
    p.toggle_flat().unwrap();
    wait(&mut p);
    assert!(p.results.as_ref().is_some_and(|r| r.flat && !r.cut));
    let mut want = vec!["music/a.flac", "music/old/b.flac", "top.txt"];
    if cfg!(unix) {
        want.insert(2, "music/top-link");
    }
    assert_eq!(names(&p), want, "files only, by their path from here");
    assert_eq!(p.entries.iter().find(|e| e.name == "music/old/b.flac").unwrap().size, 3);

    // Sorting works across folders, and a new file shows after a reload.
    p.set_sort(SortKey::Size);
    assert_eq!(p.entries.last().unwrap().name, "music/old/b.flac", "biggest last");
    fs::write(dir.join("music/new.flac"), b"4444").unwrap();
    p.reload();
    wait(&mut p);
    assert!(names(&p).contains(&"music/new.flac".to_string()));

    // Hidden folders are looked inside once they're shown.
    p.set_show_hidden(true);
    wait(&mut p);
    assert!(names(&p).contains(&".cache/junk".to_string()));

    // Again: back to the folder itself.
    p.toggle_flat().unwrap();
    wait(&mut p);
    assert!(p.results.is_none());
    assert_eq!(p.path, dir);
    assert!(names(&p).contains(&"music".to_string()));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_flat_walk_stops_when_asked() {
    let dir = std::env::temp_dir().join(format!("duopane-flat-stop-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("a"), b"").unwrap();
    let stop = AtomicBool::new(true);
    assert_eq!(walk_flat(&dir, true, &stop), (vec![], false));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn search_results_as_a_folder() {
    let dir = std::env::temp_dir().join(format!("duopane-results-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("a")).unwrap();
    fs::create_dir_all(dir.join("b")).unwrap();
    fs::write(dir.join("a/x.txt"), b"1").unwrap();
    fs::write(dir.join("b/x.txt"), b"22").unwrap();
    let dir = dir.canonicalize().unwrap();
    let mut p = Pane::new(&dir, false, true, SortKey::Name, true);
    let set = ResultSet { query: "x".into(), root: dir.clone(), paths: vec![dir.join("a/x.txt"), dir.join("b/x.txt"), dir.join("gone.txt")], flat: false, cut: false };
    p.show_results(set).unwrap();
    assert!(p.results.is_some());
    let names: Vec<&str> = p.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["..", "a/x.txt", "b/x.txt"], "same names kept apart; vanished files left out");
    assert_eq!(p.entries[0].path, dir, "\"..\" leads back to the searched folder");
    assert_eq!(p.entries[2].size, 2);
    p.select_all();
    assert_eq!(p.targets(), vec![dir.join("a/x.txt"), dir.join("b/x.txt")]);
    assert_eq!(p.watch_disk(), None);

    // After a file operation, results are re-checked.
    fs::remove_file(dir.join("a/x.txt")).unwrap();
    p.reload();
    assert_eq!(p.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["..", "b/x.txt"]);

    p.go_up().unwrap();
    assert!(p.results.is_none());
    assert_eq!(p.path, dir);
    assert_eq!(p.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["..", "a", "b"]);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn sizes() {
    assert_eq!(human_size(10), "10 B");
    assert_eq!(human_size(1536), "1.5 KB");
}

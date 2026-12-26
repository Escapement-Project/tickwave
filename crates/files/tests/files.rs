//! What writing a file whole promises: the destination old or new and never between, its link and
//! permissions, nothing else in the folder touched, and nothing left by a write that stops.

use std::collections::BTreeMap;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::Path;

use escapement_tickwave_files::{Original, Staged, Update, check, held, same_file, write};
use tempfile::tempdir;

/// Each file in `dir` by its name, with what it holds.
fn listed(dir: &Path) -> BTreeMap<String, String> {
    (fs::read_dir(dir).unwrap())
        .map(|e| e.unwrap())
        .map(|e| {
            let name = e.file_name().into_string().unwrap();
            (name, fs::read_to_string(e.path()).unwrap_or_default())
        })
        .collect()
}

fn files<const N: usize>(files: [(&str, &str); N]) -> BTreeMap<String, String> {
    files.map(|(n, t)| (n.to_owned(), t.to_owned())).into()
}

#[test]
fn the_destination_changes_only_once_the_file_is_placed() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("a");
    // Names a writer could take for its own.
    let others = [
        ("a.partial", "1"),
        (".a.tmp", "2"),
        ("tickwave-.partial", "3"),
    ];
    for (name, text) in others {
        fs::write(dir.path().join(name), text).unwrap();
    }
    let with = |text: &str| {
        let mut all = files(others);
        all.insert("a".to_owned(), text.to_owned());
        all
    };
    write(&path, b"old").unwrap();
    assert_eq!(listed(dir.path()), with("old"));

    let mut staged = Staged::replacing(&path).unwrap();
    staged.file().write_all(b"new").unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "old", "not placed yet");
    assert_eq!(fs::read_to_string(staged.path()).unwrap(), "new");
    staged.place().unwrap();
    assert_eq!(listed(dir.path()), with("new"));

    let mut dropped = Staged::replacing(&path).unwrap();
    dropped.file().write_all(b"half").unwrap();
    drop(dropped);
    assert_eq!(listed(dir.path()), with("new"), "dropped");
}

/// Two writers begun over one another each hold their own contents, and the last placed stays.
#[test]
fn the_last_of_two_writers_wins() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("a");
    let mut first = Staged::replacing(&path).unwrap();
    let mut second = Staged::replacing(&path).unwrap();
    first.file().write_all(b"first").unwrap();
    second.file().write_all(b"second").unwrap();
    second.place().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "second");
    first.place().unwrap();
    assert_eq!(listed(dir.path()), files([("a", "first")]));
}

/// Four writers replace one file over and over while it is read: every read finds one writer's
/// whole text.
#[cfg(unix)] // Windows may refuse to replace a file while it is read.
#[test]
fn a_reader_finds_a_whole_file_at_every_moment() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let dir = tempdir().unwrap();
    let path = dir.path().join("a");
    // Lengths of their own, so neither a cut file nor two mixed can pass for a whole one.
    let texts: Vec<String> = (1..=4u8)
        .map(|n| {
            char::from(b'a' + n)
                .to_string()
                .repeat(100_000 * usize::from(n))
        })
        .collect();
    write(&path, texts[0].as_bytes()).unwrap();
    let done = AtomicBool::new(false);
    std::thread::scope(|s| {
        let writers: Vec<_> = (texts.iter())
            .map(|text| s.spawn(|| (0..50).for_each(|_| write(&path, text.as_bytes()).unwrap())))
            .collect();
        let reader = s.spawn(|| {
            let mut read = 0;
            while !done.load(Ordering::Relaxed) || read == 0 {
                let now = fs::read_to_string(&path).unwrap();
                assert!(texts.contains(&now), "{} bytes", now.len());
                read += 1;
            }
        });
        let wrote: Vec<_> = writers.into_iter().map(|w| w.join()).collect();
        done.store(true, Ordering::Relaxed);
        reader.join().unwrap();
        assert!(wrote.iter().all(Result::is_ok));
    });
    assert_eq!(listed(dir.path()).len(), 1);
}

#[test]
fn a_new_file_never_takes_anothers_place() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("a");
    let mut staged = Staged::creating(&path).unwrap();
    staged.file().write_all(b"late").unwrap();
    fs::write(&path, "first").unwrap();
    let refused = [staged.place().err(), Staged::creating(&path).err()];
    assert_eq!(
        refused.map(|e| e.unwrap().kind()),
        [ErrorKind::AlreadyExists; 2]
    );
    assert_eq!(listed(dir.path()), files([("a", "first")]));

    let path = dir.path().join("b");
    let mut staged = Staged::creating(&path).unwrap();
    staged.file().write_all(b"new").unwrap();
    staged.place().unwrap();
    assert_eq!(listed(dir.path()), files([("a", "first"), ("b", "new")]));
}

#[test]
fn a_folder_isnt_replaced_and_a_missing_one_is_named() {
    let dir = tempdir().unwrap();
    let folder = dir.path().join("folder");
    fs::create_dir(&folder).unwrap();
    let e = write(&folder, b"new").unwrap_err();
    assert_eq!(e.to_string(), "it's a folder");
    assert!(folder.is_dir());

    let missing = dir.path().join("missing");
    let e = write(&missing.join("a"), b"new").unwrap_err();
    assert_eq!(e.kind(), ErrorKind::NotFound);
    let said = format!("the folder {} takes no new file: ", missing.display());
    assert!(e.to_string().starts_with(&said), "{e}");
    assert_eq!(listed(dir.path()).len(), 1);
}

/// `place_if` asks last, while the old file still stands, and places nothing on a no or an error.
#[test]
fn a_file_is_placed_only_where_its_last_look_says_so() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("a");
    write(&path, b"old").unwrap();
    let staged = || {
        let mut staged = Staged::replacing(&path).unwrap();
        staged.write_all(b"new").unwrap();
        staged
    };
    let old = || assert_eq!(fs::read_to_string(&path).unwrap(), "old");
    let look = |say: bool| {
        old();
        Ok(say)
    };
    assert!(!staged().place_if(|| look(false)).unwrap());
    let failed = staged().place_if(|| Err(ErrorKind::Other.into()));
    assert_eq!(failed.unwrap_err().kind(), ErrorKind::Other);
    old();
    assert_eq!(listed(dir.path()).len(), 1);
    assert!(staged().place_if(|| look(true)).unwrap());
    assert_eq!(listed(dir.path()), files([("a", "new")]));
}

/// Two that look and replace at once: the second looks once the first has placed its own.
#[test]
fn one_last_look_at_a_time_in_a_folder() {
    use std::sync::mpsc::channel;
    use std::time::Duration;
    let dir = tempdir().unwrap();
    let path = dir.path().join("a");
    write(&path, b"old").unwrap();
    let staged = |text: &[u8]| {
        let mut staged = Staged::replacing(&path).unwrap();
        staged.write_all(text).unwrap();
        staged
    };
    let (first, second) = (staged(b"first"), staged(b"second"));
    let (looks, looking) = channel();
    let (looked, look) = channel();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            let slow = || {
                looks.send(()).unwrap();
                // Until the second has had the time to look, were it not to wait.
                let early = look.recv_timeout(Duration::from_millis(300));
                assert!(early.is_err(), "it looked before the first was in place");
                Ok(true)
            };
            assert!(first.place_if(slow).unwrap());
        });
        looking.recv().unwrap();
        let there = || {
            let _ = looked.send(());
            Ok(fs::read(&path)? == b"old")
        };
        assert!(!second.place_if(there).unwrap());
    });
    assert_eq!(listed(dir.path()), files([("a", "first")]));
}

#[test]
fn an_update_of_a_file_that_was_not_there_leaves_one_that_came() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("a");
    let update = |text: &[u8]| Update::new(&path, false, text).unwrap();
    let (first, second) = (update(b"first"), update(b"second"));
    assert!(first.place_if(|| Ok(true)).unwrap());
    assert!(!second.place_if(|| Ok(true)).unwrap());
    assert!(!update(b"third").place_if(|| Ok(true)).unwrap());
    assert_eq!(held(&path).unwrap().unwrap(), b"first");
    assert_eq!(held(&dir.path().join("b")).unwrap(), None);
    assert_eq!(listed(dir.path()).len(), 1);
}

#[test]
fn an_original_is_there_until_its_replaced_written_to_or_gone() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("a");
    let open = || {
        fs::write(&path, "old").unwrap();
        Original::of(&fs::File::open(&path).unwrap()).unwrap()
    };
    let original = open();
    assert!(original.still_at(&path).unwrap());
    // The same bytes in another file.
    write(&path, b"old").unwrap();
    assert!(!original.still_at(&path).unwrap(), "replaced");
    let original = open();
    fs::write(&path, "older").unwrap();
    assert!(!original.still_at(&path).unwrap(), "written to");
    let original = open();
    fs::remove_file(&path).unwrap();
    assert!(!original.still_at(&path).unwrap(), "gone");
}

#[test]
fn a_file_is_the_same_by_any_name() {
    let dir = tempdir().unwrap();
    let at = |name: &str| dir.path().join(name);
    fs::create_dir(at("folder")).unwrap();
    fs::write(at("a"), "").unwrap();
    fs::write(at("b"), "").unwrap();
    assert!(same_file(&at("a"), &at("folder/../a")));
    assert!(!same_file(&at("a"), &at("b")));
    assert!(!same_file(&at("a"), &at("none")));
    assert!(!same_file(&at("none"), &at("none")), "nothing there");
}

#[test]
fn a_check_leaves_nothing() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("a");
    check(&path).unwrap();
    assert!(listed(dir.path()).is_empty());
    fs::write(&path, "old").unwrap();
    check(&path).unwrap();
    assert_eq!(listed(dir.path()), files([("a", "old")]));
}

#[cfg(unix)]
mod unix {
    use std::os::unix::fs::{MetadataExt, PermissionsExt, fchown, symlink};

    use super::*;

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o7777
    }

    fn set_mode(path: &Path, mode: u32) {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    #[test]
    fn a_file_keeps_its_permissions_and_a_new_one_gets_the_usual() {
        let dir = tempdir().unwrap();
        let made = dir.path().join("made");
        fs::write(&made, "").unwrap();
        let path = dir.path().join("a");
        write(&path, b"new").unwrap();
        assert_eq!(mode(&path), mode(&made), "a new file");
        let created = dir.path().join("b");
        Staged::creating(&created).unwrap().place().unwrap();
        assert_eq!(mode(&created), mode(&made), "a new file, none replaced");
        for kept in [0o600, 0o666, 0o644, 0o4750] {
            set_mode(&path, kept);
            let staged = Staged::replacing(&path).unwrap();
            assert_eq!(mode(staged.path()), 0o600, "closed until it's placed");
            staged.place().unwrap();
            assert_eq!(mode(&path), kept, "{kept:o}");
        }
    }

    /// A file of a group other than its folder's gives stays that group's.
    #[test]
    fn a_file_keeps_its_group() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("a");
        write(&path, b"old").unwrap();
        let own = fs::metadata(&path).unwrap().gid();
        let groups = std::process::Command::new("id").arg("-G").output().unwrap();
        let groups = String::from_utf8(groups.stdout).unwrap();
        let file = fs::File::open(&path).unwrap();
        let Some(other) = (groups.split_whitespace())
            .map(|g| g.parse().unwrap())
            .find(|&g| g != own && fchown(&file, None, Some(g)).is_ok())
        else {
            eprintln!("skipped: this user is in one group");
            return;
        };
        set_mode(&path, 0o640);
        write(&path, b"new").unwrap();
        let now = fs::metadata(&path).unwrap();
        assert_eq!((now.gid(), mode(&path)), (other, 0o640));
    }

    /// A link, one through another, and one to a file that isn't there yet: each stays, and the
    /// file it leads to is written.
    #[test]
    fn a_link_stays_and_the_file_it_leads_to_is_written() {
        let dir = tempdir().unwrap();
        let folder = dir.path().join("folder");
        fs::create_dir(&folder).unwrap();
        let at = |name: &str| dir.path().join(name);
        let links = [
            ("one", "folder/a"),
            ("two", "one"),
            ("dangling", "folder/b"),
        ];
        for (link, to) in links {
            symlink(to, at(link)).unwrap();
        }
        fs::write(folder.join("a"), "old").unwrap();
        for (link, _) in links {
            write(&at(link), link.as_bytes()).unwrap();
        }
        for (link, to) in links {
            assert_eq!(fs::read_link(at(link)).unwrap(), Path::new(to), "{link}");
        }
        assert_eq!(listed(&folder), files([("a", "two"), ("b", "dangling")]));
        assert_eq!(listed(dir.path()).len(), 4);

        symlink("gone", at("left")).unwrap();
        let e = Staged::creating(&at("left")).unwrap_err();
        assert_eq!(
            e.kind(),
            ErrorKind::AlreadyExists,
            "a link is something there"
        );
        symlink("round", at("round")).unwrap();
        let e = write(&at("round"), b"new").unwrap_err();
        assert_eq!(e.to_string(), "its links lead round in a circle");
    }

    /// A read-only file is refused, through a link too, though its folder would let it go.
    #[test]
    fn a_file_that_may_not_be_written_is_refused() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("a");
        fs::write(&path, "old").unwrap();
        set_mode(&path, 0o444);
        symlink("a", dir.path().join("link")).unwrap();
        // Root writes to it whatever its mode.
        if fs::File::options().write(true).open(&path).is_ok() {
            eprintln!("skipped: this user writes to a file with mode 0444");
            return;
        }
        for name in ["a", "link"] {
            let e = write(&dir.path().join(name), b"new").unwrap_err();
            assert_eq!(e.kind(), ErrorKind::PermissionDenied, "{name}");
            assert_eq!(
                e.to_string(),
                "you may not write to it. Make it writable first, or write to another file",
                "{name}"
            );
        }
        assert_eq!(listed(dir.path()), files([("a", "old"), ("link", "old")]));
    }

    /// A pipe, a device, and on Linux an open file by its number, as `/dev/stdout` leads to one:
    /// each is refused, and what is there stays.
    #[test]
    fn a_stream_is_refused_and_keeps_what_it_holds() {
        let dir = tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        let made = std::process::Command::new("mkfifo")
            .arg(at("pipe"))
            .status();
        assert!(made.unwrap().success());
        let mut streams = vec![at("pipe"), "/dev/null".into()];
        fs::write(at("log"), "day 1\n").unwrap();
        let log = fs::File::options().append(true).open(at("log")).unwrap();
        if cfg!(target_os = "linux") {
            let n = std::os::fd::AsRawFd::as_raw_fd(&log);
            symlink(format!("/proc/self/fd/{n}"), at("link")).unwrap();
            streams.extend([
                format!("/proc/self/fd/{n}").into(),
                format!("/dev/fd/{n}").into(),
                at("link"),
            ]);
        }
        for stream in streams {
            let e = write(&stream, b"new").unwrap_err();
            assert_eq!(e.kind(), ErrorKind::InvalidInput, "{stream:?}: {e}");
            assert_eq!(e.to_string(), "it's a stream or a device, not a file");
        }
        assert_eq!(fs::read_to_string(at("log")).unwrap(), "day 1\n");
        let left = fs::read_dir(dir.path()).unwrap().count();
        assert_eq!(left, if cfg!(target_os = "linux") { 3 } else { 2 });
    }

    #[test]
    fn a_link_and_a_hard_link_are_the_same_file() {
        let dir = tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        fs::write(at("a"), "").unwrap();
        symlink("a", at("link")).unwrap();
        fs::hard_link(at("a"), at("hard")).unwrap();
        assert!(same_file(&at("a"), &at("link")) && same_file(&at("hard"), &at("a")));
        // A pipe nobody writes to: asking waits on nothing.
        let made = std::process::Command::new("mkfifo")
            .arg(at("pipe"))
            .status();
        assert!(made.unwrap().success());
        assert!(!same_file(&at("a"), &at("pipe")));
    }

    /// A link moved on to another file no longer leads to the original.
    #[test]
    fn an_original_isnt_at_a_link_that_has_moved_on() {
        let dir = tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        for name in ["a", "b"] {
            fs::write(at(name), "same").unwrap();
        }
        symlink("a", at("link")).unwrap();
        let original = Original::of(&fs::File::open(at("link")).unwrap()).unwrap();
        assert!(original.still_at(&at("link")).unwrap());
        fs::remove_file(at("link")).unwrap();
        symlink("b", at("link")).unwrap();
        assert!(!original.still_at(&at("link")).unwrap());
    }

    #[cfg(target_os = "linux")]
    mod list {
        use rustix::fs::{XattrFlags, getxattr, setxattr};

        use super::*;

        const LIST: &str = "system.posix_acl_access";

        /// An access control list as Linux stores one: its owner and user 1 read and write, its
        /// group and everybody else nothing.
        fn list() -> Vec<u8> {
            let any = u32::MAX;
            let mut list = 2u32.to_le_bytes().to_vec();
            for (who, may, id) in [
                (1u16, 6u16, any),
                (2, 6, 1),
                (4, 0, any),
                (16, 6, any),
                (32, 0, any),
            ] {
                list.extend(who.to_le_bytes());
                list.extend(may.to_le_bytes());
                list.extend(id.to_le_bytes());
            }
            list
        }

        fn held(path: &Path) -> Option<Vec<u8>> {
            let mut held = [0; 1024];
            let len = getxattr(path, LIST, &mut held[..]).ok()?;
            Some(held[..len].to_vec())
        }

        /// The mode of a file with a list gives its group what the list lets anybody in it have, so
        /// without the list its group would be let in. And a folder can give its new files a list
        /// that a file there before never had.
        #[test]
        fn a_file_keeps_its_access_list_and_takes_none_from_its_folder() {
            let dir = tempdir().unwrap();
            let path = dir.path().join("a");
            fs::write(&path, "old").unwrap();
            if setxattr(&path, LIST, &list(), XattrFlags::empty()).is_err() {
                eprintln!("skipped: no access lists here");
                return;
            }
            assert_eq!(mode(&path), 0o660);
            write(&path, b"new").unwrap();
            assert_eq!((mode(&path), held(&path)), (0o660, Some(list())));

            let plain = dir.path().join("b");
            fs::write(&plain, "old").unwrap();
            set_mode(&plain, 0o640);
            setxattr(
                dir.path(),
                "system.posix_acl_default",
                &list(),
                XattrFlags::empty(),
            )
            .unwrap();
            write(&plain, b"new").unwrap();
            assert_eq!((mode(&plain), held(&plain)), (0o640, None));
        }
    }

    #[test]
    fn a_folder_that_takes_no_file_is_why_one_in_it_isnt_replaced() {
        let dir = tempdir().unwrap();
        let folder = dir.path().join("shut");
        fs::create_dir(&folder).unwrap();
        let path = folder.join("a");
        fs::write(&path, "old").unwrap();
        set_mode(&folder, 0o555);
        // Root writes there whatever its mode.
        let shut = fs::write(folder.join("probe"), "").is_err();
        let [over, new] = ["a", "b"].map(|name| write(&folder.join(name), b"new"));
        set_mode(&folder, 0o755);
        if !shut {
            eprintln!("skipped: this user writes to a folder with mode 0555");
            return;
        }
        let shown = folder.display();
        assert_eq!(
            over.unwrap_err().to_string(),
            format!(
                "it can't be replaced: its new contents go in a new file beside it first, and the \
                 folder {shown} takes none: Permission denied (os error 13)"
            )
        );
        assert_eq!(
            new.unwrap_err().to_string(),
            format!("the folder {shown} takes no new file: Permission denied (os error 13)")
        );
        assert_eq!(listed(&folder), files([("a", "old")]));
    }
}

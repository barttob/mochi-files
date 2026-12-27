//! Every operation with every name of docs/files.md, done, undone, done again and undone again.
//!
//! `MOCHI_OTHER` may be a folder on another drive, into which files are copied and moved then. Otherwise one drive does as two.

use std::ffi::OsString;
use std::fs;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use files_windows::change::exact;

use super::tests::{Folder, Other, across, never, turn};
use super::{Changer, Job, Told};

fn names() -> Vec<OsString> {
    let half = OsString::from_wide(&[0x68, 0xD83C, 0x78]);
    let names = ["zażółć 🍡.txt", "con.txt", "dot.", "space ", " before", "שלום.txt", "a.b.c", ".conf"];
    names.into_iter().map(OsString::from).chain([half, "x".repeat(255).into()]).collect()
}

/// Everything below, by its name letter for letter, and what is in it.
fn all(at: &Path) -> Files {
    let (mut out, mut waiting) = (Vec::new(), vec![PathBuf::new()]);
    while let Some(below) = waiting.pop() {
        for found in fs::read_dir(exact(&at.join(&below))).unwrap() {
            let found = found.unwrap();
            let way = below.join(found.file_name());
            if found.file_type().unwrap().is_dir() {
                waiting.push(way.clone());
                out.push((way, None));
            } else {
                out.push((way.clone(), Some(fs::read(exact(&at.join(&way))).unwrap())));
            }
        }
    }
    out.sort();
    out
}

/// What there is beside it: the one that Windows takes for `name` when nobody watches out.
fn taken_for(name: &OsString) -> Option<OsString> {
    let units: Vec<u16> = name.encode_wide().collect();
    let last = *units.last()?;
    (last == u16::from(b'.') || last == u16::from(b' ')).then(|| OsString::from_wide(&units[..units.len() - 1]))
}

/// In `at`: a file and a folder with that name, each in a folder of its own, beside the one that it could be taken for.
fn make(at: &Path, name: &OsString) {
    for (kind, what) in [("file", "this one"), ("folder", "in this one")] {
        let own = at.join(kind);
        fs::create_dir_all(exact(&own)).unwrap();
        for (name, what) in [(Some(name.clone()), what), (taken_for(name), "ANOTHER")] {
            let Some(path) = name.map(|name| own.join(name)) else { continue };
            if kind == "folder" {
                fs::create_dir(exact(&path)).unwrap();
                fs::write(exact(&path.join("in it")), what).unwrap();
            } else {
                fs::write(exact(&path), what).unwrap();
            }
        }
    }
}

type Files = Vec<(PathBuf, Option<Vec<u8>>)>;

/// Runs `job`, undoes it, does it again and undoes it, and looks each time whether everything is as it was before or after.
/// Gives what there is after it.
fn there_and_back(changer: &mut Changer, folders: &[&Path], job: Job, what: &str) -> Vec<Files> {
    let look = || folders.iter().map(|folder| all(folder)).collect::<Vec<_>>();
    // Gives what no bin takes.
    let mut run = |job: Job, how: &str| {
        let told = changer.run(job, &never);
        let problem = match &told {
            Told::Brought { problem, .. } | Told::Deleted { problem, .. } | Told::Restored { problem, .. } => {
                problem.as_ref()
            }
            Told::Refused { problem, .. } => Some(problem),
            _ => None,
        };
        assert_eq!(problem, None, "{what}, {how}");
        if let Told::Deleted { no_bin, .. } = told { no_bin } else { Vec::new() }
    };
    let before = look();
    run(job, "done");
    let after = look();
    assert_ne!(before, after, "{what}: nothing was done");
    for how in ["undone", "undone again"] {
        let asked = run(Job::Undo, how);
        if !asked.is_empty() {
            // Nothing happens before the user has said yes, and then it is over.
            assert_eq!(look(), after, "{what}, {how}, before the answer");
            run(Job::Delete { paths: asked, for_good: true }, "deleted for good");
            assert_eq!(look(), before, "{what}, {how}, after the answer");
            return after;
        }
        assert_eq!(look(), before, "{what}, {how}");
        if how == "undone" {
            run(Job::Redo, "done again");
            assert_eq!(look(), after, "{what}, done again");
        }
    }
    after
}

/// `list` with `name` in it, the file or the folder with what is in that.
fn with(list: &Files, below: &str, name: &OsString) -> bool {
    let has = |way: PathBuf, what: &str| list.contains(&(way, Some(what.as_bytes().to_vec())));
    let at = Path::new(below).join(name);
    has(at.clone(), "this one") || has(at.join("in it"), "in this one")
}

#[test]
fn every_operation_takes_every_name_there_and_back() {
    let _turn = turn();
    let folder = Folder::new("names");
    let other = Other::new("names");
    // Longer than 260 letters, in another one the same.
    let deep = PathBuf::from("d".repeat(150)).join("e".repeat(120));
    for (i, name) in names().iter().enumerate() {
        for long in [false, true] {
            let base = folder.at(&format!("{i}{long}"));
            let from = if long { base.join(&deep) } else { base.clone() };
            let into = other.at(&format!("{i}{long}")).join(if long { deep.as_path() } else { Path::new("") });
            make(&from, name);
            fs::create_dir_all(exact(&into)).unwrap();
            for kind in ["file", "folder"] {
                let path = from.join(kind).join(name);
                let what = |job: &str| format!("{job} the {kind} {name:?}{}", if long { ", deep down" } else { "" });
                let folders = [from.as_path(), into.as_path()];
                let mut all = across();
                let mut go = |job, words: &str| there_and_back(&mut all, &folders, job, &what(words));

                let after = go(Job::Copy { paths: vec![path.clone()], into: into.clone() }, "copy");
                assert!(with(&after[0], kind, name) && with(&after[1], "", name), "{}", what("copy"));
                let after = go(Job::Copy { paths: vec![path.clone()], into: from.join(kind) }, "copy beside itself");
                assert!(with(&after[0], kind, name), "{}", what("copy beside itself"));
                let after = go(Job::Move { paths: vec![path.clone()], into: into.clone(), cut: None }, "move");
                assert!(!with(&after[0], kind, name) && with(&after[1], "", name), "{}", what("move"));
                let after = go(Job::Move { paths: vec![path.clone()], into: from.clone(), cut: None }, "move nearby");
                assert!(!with(&after[0], kind, name) && with(&after[0], "", name), "{}", what("move nearby"));

                let plain = from.join(kind).join("plain");
                let after = go(Job::Rename { from: path.clone(), to: plain.clone() }, "rename");
                assert!(!with(&after[0], kind, name) && with(&after[0], kind, &"plain".into()), "{}", what("rename"));
                let upper = from.join(kind).join("PLAIN");
                fs::write(exact(&plain), "this one").unwrap();
                let after =
                    go(Job::Rename { from: plain.clone(), to: upper.clone() }, "rename in other letters, beside");
                assert!(with(&after[0], kind, &"PLAIN".into()));
                // The name goes from one to another.
                let pairs = vec![(path.clone(), upper), (plain.clone(), path.clone())];
                go(Job::RenameAll(pairs), "change names with");
                fs::remove_file(exact(&plain)).unwrap();

                let after = go(Job::Pack { paths: vec![path.clone()], into: into.clone() }, "pack");
                assert_eq!(after[1].len(), 1, "{}", what("pack"));
                all.run(Job::Pack { paths: vec![path.clone()], into: into.clone() }, &never);
                let zip = into.join(&after[1][0].0);
                let after = there_and_back(&mut all, &folders, Job::Unpack(vec![zip.clone()]), &what("unpack"));
                // An archive has its names in Unicode, which not all are.
                assert!(with(&after[1], "", name) || name.to_str().is_none(), "{}", what("unpack"));
                fs::remove_file(exact(&zip)).unwrap();

                // Without a bin it is asked about, and there is nothing to undo.
                let told = all.run(Job::Delete { paths: vec![path.clone()], for_good: false }, &never);
                let Told::Deleted { gone, no_bin, problem: None, .. } = told else {
                    panic!("{}: {told:?}", what("bin"))
                };
                let binned = gone == [path.clone()];
                assert!(binned || no_bin == [path.clone()], "{}", what("bin"));
                let fits = path.as_os_str().encode_wide().count() < 260;
                assert_eq!(binned, fits && taken_for(name).is_none(), "{}", what("bin"));
                if binned {
                    assert!(!with(&super::names::all(&from), kind, name));
                    let told = all.run(Job::Undo, &never);
                    assert!(matches!(told, Told::Restored { problem: None, .. }), "{}: {told:?}", what("bin"));
                }
                assert!(with(&super::names::all(&from), kind, name), "{}", what("bin"));
                let told = all.run(Job::Delete { paths: vec![path], for_good: true }, &never);
                assert!(matches!(told, Told::Deleted { problem: None, .. }), "{}: {told:?}", what("delete for good"));
                let left = super::names::all(&from);
                assert!(!with(&left, kind, name), "{}", what("delete for good"));
                let another = taken_for(name).map(|name| Path::new(kind).join(name));
                assert!(another.is_none_or(|way| left.iter().any(|(there, _)| *there == way)), "the wrong one is gone");
            }
        }
    }
}

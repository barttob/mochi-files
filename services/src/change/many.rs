//! Many files getting other names together. One may get the name that another one still has: then it waits until that one is
//! called otherwise. Only where they go round in a circle does one of them get a name in between; then all of the circle get
//! their names, or none.
//!
//! With a folder and files in it, those get their names first and the folder last, and the other way round when it is undone. So
//! every path, here and in the history, is as it was before any of them had another name.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use files_windows::change::{self, Id, Refused};

use super::{Brought, Changer, Done, Job, Problem, Step, Told, entry, problem, several, shown};

/// What a file is called that waits in between, after its new name.
const BETWEEN: &str = "renaming";
/// How often such a name is looked for.
const TRIES: u32 = 100;
/// From so many files on it is told how far it is.
const LONG: usize = 200;

/// A file that got another name together with others.
#[derive(Clone, Debug)]
pub(super) struct Named {
    pub from: PathBuf,
    pub to: PathBuf,
    pub id: Id,
}

/// A file that is to get another name.
struct Want {
    from: PathBuf,
    to: PathBuf,
    /// Which one it has to be.
    id: Option<Id>,
    /// What it is called by now.
    now: PathBuf,
}

/// What came of them.
#[derive(Default)]
struct Outcome {
    done: Vec<Named>,
    problems: Vec<Problem>,
    /// Those that may go well another time.
    left: Vec<Want>,
    /// How many were done before the circle that is gone through just now.
    circle: Option<usize>,
    /// The old names are given back.
    back: bool,
    /// Some of them may be in others.
    nested: bool,
    /// The folders that have to wait with those that kept their name.
    stuck: HashSet<String>,
}

/// Two names with the same are one to Windows. When this says so of more than Windows does, one waits for nothing: no harm.
fn key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

fn depth(path: &Path) -> usize {
    path.components().count()
}

/// Where `path` is when the folders it is in are called as `folders` says.
fn really(path: &Path, folders: &HashMap<String, &OsStr>) -> PathBuf {
    let (Some(folder), Some(name), false) = (path.parent(), path.file_name(), folders.is_empty()) else {
        return path.into();
    };
    let above: Vec<&Path> = folder.ancestors().collect();
    let mut out = PathBuf::new();
    for folder in above.into_iter().rev() {
        match folders.get(&key(folder)).copied().or(folder.file_name()) {
            Some(name) => out.push(name),
            None => out.push(folder),
        }
    }
    out.join(name)
}

impl Changer<'_> {
    pub(super) fn rename_all(&mut self, pairs: &[(PathBuf, PathBuf)], let_go: &dyn Fn(&Path) -> bool) -> Told {
        let want =
            |(from, to): &(PathBuf, PathBuf)| Want { from: from.clone(), to: to.clone(), id: None, now: from.clone() };
        let Outcome { done, problems, left, .. } = self.give_names(pairs.iter().map(want).collect(), false, let_go);
        if problems.iter().any(|problem| !problem.stopped) && !left.is_empty() {
            self.again = Some(Job::RenameAll(left.into_iter().map(|want| (want.from, want.to)).collect()));
        }
        let told = self.tell_names(&done, false, pairs.len(), &problems, "renamed");
        if !done.is_empty() {
            self.did(Done::RenamedAll(done));
        }
        told
    }

    /// Gives them their old names back, or when not `back` the new ones again. What does not go now can be tried again.
    pub(super) fn rename_again(&mut self, all: Vec<Named>, back: bool, let_go: &dyn Fn(&Path) -> bool) -> Told {
        let count = all.len();
        let want = |Named { from, to, id }| {
            let (from, to) = if back { (to, from) } else { (from, to) };
            Want { now: from.clone(), from, to, id: Some(id) }
        };
        let Outcome { done, problems, left, .. } = self.give_names(all.into_iter().map(want).collect(), back, let_go);
        let told = self.tell_names(&done, back, count, &problems, if back { "called as before" } else { "renamed" });
        // The list has them as they were asked for.
        let as_asked = |from: PathBuf, to: PathBuf, id: Id| {
            if back { Named { from: to, to: from, id } } else { Named { from, to, id } }
        };
        let done: Vec<Named> = done.into_iter().map(|Named { from, to, id }| as_asked(from, to, id)).collect();
        let left: Vec<Named> =
            left.into_iter().filter_map(|want| Some(as_asked(want.from, want.to, want.id?))).collect();
        let (job, of, at) = (if back { Job::Undo } else { Job::Redo }, self.of, self.at);
        if !left.is_empty() {
            self.again = Some(job);
            if back { self.put_undo(of, Done::RenamedAll(left)) } else { self.put_redo(of, Done::RenamedAll(left)) }
        }
        if !done.is_empty() {
            if back { self.put_redo(at, Done::RenamedAll(done)) } else { self.put_undo(at, Done::RenamedAll(done)) }
        }
        told
    }

    fn tell_names(&mut self, done: &[Named], back: bool, count: usize, problems: &[Problem], what: &str) -> Told {
        let mut depths = done.iter().map(|named| depth(&named.from));
        let first = depths.next();
        let nested = depths.any(|depth| Some(depth) != first);
        // What the folders are called that a path given here does not know of.
        let folders: HashMap<String, &OsStr> = done
            .iter()
            .filter(|_| nested)
            .filter_map(|Named { from, to, .. }| {
                let (known, called) = if back { (to, from) } else { (from, to) };
                Some((key(known), called.file_name()?))
            })
            .collect();
        let brought = |Named { from, to, .. }: &Named| {
            let (from, to) =
                if back { (really(from, &folders), to.clone()) } else { (from.clone(), really(to, &folders)) };
            Some(Brought { from: Some(from), entry: entry(&to).ok()?, to })
        };
        let files = done.iter().filter_map(brought).collect();
        Told::Brought { files, problem: self.say(several(count, problems, what)) }
    }

    fn give_names(&mut self, wants: Vec<Want>, back: bool, let_go: &dyn Fn(&Path) -> bool) -> Outcome {
        let (all, mut ready) = (wants.len(), 0);
        let mut levels: BTreeMap<usize, Vec<Want>> = BTreeMap::new();
        for want in wants {
            levels.entry(depth(&want.from)).or_default().push(want);
        }
        let mut out = Outcome { back, nested: levels.len() > 1, ..Outcome::default() };
        while let Some((_, level)) = if back { levels.pop_first() } else { levels.pop_last() } {
            // Once it is stopped each of them says so itself.
            let free = out.stuck.is_empty() || (self.stopped)();
            let (free, waits): (Vec<Want>, Vec<Want>) =
                level.into_iter().partition(|want| free || !out.has_to_wait(&want.from));
            for want in waits {
                let what = if back { "its folder" } else { "what is in it" };
                out.fail(&want, Problem::new(format!("{} waits for {what}", shown(&want.from)), true));
            }
            self.give_level(free, (all, &mut ready), &mut out, let_go);
        }
        out
    }

    /// The same for some of which none is in another.
    fn give_level(
        &mut self,
        mut wants: Vec<Want>,
        (all, ready): (usize, &mut usize),
        out: &mut Outcome,
        let_go: &dyn Fn(&Path) -> bool,
    ) {
        let count = wants.len();
        // Who has which name, of those that are to lose it.
        let mut holds: HashMap<String, usize> =
            wants.iter().enumerate().map(|(i, want)| (key(&want.from), i)).collect();
        let mut waits: Vec<Vec<usize>> = vec![Vec::new(); count];
        let mut over = vec![false; count];
        let mut next: Vec<usize> = (0..count).rev().collect();
        let mut first = 0;
        loop {
            while let Some(i) = next.pop() {
                if over[i] {
                    continue;
                }
                if let Some(&other) = holds.get(&key(&wants[i].to)).filter(|&&other| other != i) {
                    waits[other].push(i);
                    continue;
                }
                over[i] = true;
                holds.remove(&key(&wants[i].from));
                next.append(&mut waits[i]);
                self.give_name(&mut wants[i], out, let_go);
                *ready += 1;
                if all >= LONG && *ready % (all / 100) == 0 {
                    (self.step)(Step { hundredths: (*ready * 100 / all) as u32, speed: 0 });
                }
            }
            first += over[first..].iter().take_while(|over| **over).count();
            if first == count {
                break;
            }
            // All that are left wait for one another, so somewhere they go round.
            let mut seen = HashSet::new();
            let mut i = first;
            while seen.insert(i) {
                i = holds[&key(&wants[i].to)];
            }
            // Again after those that waited for its name.
            next.push(i);
            next.append(&mut waits[i]);
            holds.remove(&key(&wants[i].from));
            match self.put_between(&mut wants[i], let_go) {
                Ok(()) => out.circle = Some(out.done.len()),
                Err(problem) => {
                    over[i] = true;
                    out.fail(&wants[i], problem);
                }
            }
        }
    }

    /// Gives one its name, which none of the others has by now.
    fn give_name(&mut self, want: &mut Want, out: &mut Outcome, let_go: &dyn Fn(&Path) -> bool) {
        let between = want.now != want.from;
        // Not within a circle: somebody has a name there that nobody has asked for.
        let done = if out.circle.is_none() && (self.stopped)() {
            Err(Problem { stopped: true, ..Problem::new("It was stopped", true) })
        } else {
            self.give(want, &want.to.clone(), let_go).map_err(|refused| problem(&want.from, Some(&want.to), refused))
        };
        match (done, want.id) {
            (Ok(()), Some(id)) => out.done.push(Named { from: want.from.clone(), to: want.to.clone(), id }),
            // It has its name, but cannot be told from others, so nothing can be undone.
            (Ok(()), None) => {}
            (Err(problem), _) if want.now != want.from => {
                let between = shown(&want.now);
                self.take_back(out, let_go);
                match self.give(want, &want.from.clone(), let_go) {
                    Ok(()) => out.fail(want, problem),
                    Err(_) => {
                        let before = format!("{} is called {between} now. ", shown(&want.from));
                        out.keeps(want);
                        out.problems.push(Problem { passing: false, ..problem.after(&before) });
                    }
                }
            }
            (Err(problem), _) => out.fail(want, problem),
        }
        if between {
            out.circle = None;
        }
    }

    /// Somebody in a circle keeps its name, so all others in it get theirs back, the last one first.
    fn take_back(&mut self, out: &mut Outcome, let_go: &dyn Fn(&Path) -> bool) {
        for Named { from, to, id } in out.done.split_off(out.circle.unwrap_or(out.done.len())).into_iter().rev() {
            match self.shift(&to, &from, Some(id), let_go) {
                Ok(new) => {
                    self.became(id, new);
                    let words = format!("{} waits for the name of another one", shown(&from));
                    out.fail(&Want { now: from.clone(), from, to, id: Some(new) }, Problem::new(words, true));
                }
                Err(_) => out.done.push(Named { from, to, id }),
            }
        }
    }

    fn give(&mut self, want: &mut Want, to: &Path, let_go: &dyn Fn(&Path) -> bool) -> Result<(), Refused> {
        let before = want.id.or_else(|| change::id(&want.now).ok());
        let id = self.shift(&want.now, to, want.id, let_go)?;
        if let Some(before) = before {
            self.became(before, id);
        }
        (want.now, want.id) = (to.into(), Some(id));
        Ok(())
    }

    /// Takes one out of a circle: until its name is free it is called like that, with a word after it.
    fn put_between(&mut self, want: &mut Want, let_go: &dyn Fn(&Path) -> bool) -> Result<(), Problem> {
        let taken = |refused: &Refused| matches!(refused, Refused::Windows(error) if error.kind() == std::io::ErrorKind::AlreadyExists);
        let mut done = Ok(());
        for i in 1..=TRIES {
            let mut name = want.to.clone().into_os_string();
            name.push(if i == 1 { format!(".{BETWEEN}") } else { format!(".{BETWEEN} ({i})") });
            done = self.give(want, Path::new(&name), let_go);
            if !done.as_ref().is_err_and(taken) {
                break;
            }
        }
        done.map_err(|refused| problem(&want.from, Some(&want.to), refused))
    }
}

impl Outcome {
    /// This one has not got its name. Who depends on that has to wait: the folders it is in, or what is in it when those names
    /// are given back.
    fn keeps(&mut self, want: &Want) {
        if self.nested {
            if self.back {
                self.stuck.insert(key(&want.to));
            } else {
                self.stuck.extend(want.from.ancestors().skip(1).map(key));
            }
        }
    }

    fn has_to_wait(&self, path: &Path) -> bool {
        if self.back {
            path.ancestors().skip(1).any(|folder| self.stuck.contains(&key(folder)))
        } else {
            self.stuck.contains(&key(path))
        }
    }

    /// This one is called as it was.
    fn fail(&mut self, want: &Want, problem: Problem) {
        self.keeps(want);
        if problem.passing {
            let Want { from, to, id, now } = want;
            self.left.push(Want { from: from.clone(), to: to.clone(), id: *id, now: now.clone() });
        }
        self.problems.push(problem);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::change::tests::{Folder, brought, changer, never};
    use std::cell::Cell;
    use std::fs;
    use std::os::windows::fs::OpenOptionsExt;

    /// Makes files that hold their own names, and the job that renames them as `a>b` says.
    fn begin(folder: &Folder, pairs: &str) -> Job {
        let pair = |pair: &str| {
            let (from, to) = pair.split_once('>').unwrap();
            fs::write(folder.at(from), from).unwrap();
            (folder.at(from), folder.at(to))
        };
        Job::RenameAll(pairs.split(' ').map(pair).collect())
    }

    /// What each file is called now, and was at first.
    fn now(folder: &Folder) -> String {
        let one = |name: &str| format!("{name}={}", fs::read_to_string(folder.at(name)).unwrap());
        folder.names().split(", ").map(one).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn names_go_round_and_back_and_nothing_is_ever_replaced() {
        for (pairs, then) in [
            ("a>b b>a", "a=b b=a"),
            ("1>2 2>3 3>4", "2=1 3=2 4=3"),
            ("a>b b>c c>a x>y t>x", "a=c b=a c=b x=t y=x"),
            // Two circles, and one that hangs on each.
            ("a>B b>A c>d d>c p>q", "A=b B=a c=d d=c q=p"),
            ("ż>Ż a>ż", "a=a Ż=ż"),
        ] {
            let folder = Folder::new("round");
            let mut all = changer();
            let job = begin(&folder, pairs);
            let before = now(&folder);
            let (_, problem) = brought(all.run(job, &never));
            assert_eq!(now(&folder), then, "{pairs}");
            assert_eq!(problem.is_some(), pairs.contains('Ż'), "{problem:?}: the new name of one is that of another");
            for _ in 0..2 {
                assert_eq!(brought(all.run(Job::Undo, &never)).1, None, "{pairs}");
                assert_eq!(now(&folder), before, "{pairs}");
                assert_eq!(brought(all.run(Job::Redo, &never)).1, None, "{pairs}");
                assert_eq!(now(&folder), then, "{pairs}");
            }
        }
    }

    #[test]
    fn one_that_is_open_keeps_its_name_and_is_tried_again() {
        let folder = Folder::new("many-open");
        let mut all = changer();
        let job = begin(&folder, "1>2 2>3 3>4 x>y y>x");
        let open = |name: &str| fs::OpenOptions::new().read(true).share_mode(1).open(folder.at(name)).unwrap();
        let (two, x) = (open("2"), open("x"));
        let (_, problem) = brought(all.run(job, &never));
        assert!(problem.is_some_and(|words| words.starts_with("4 of 5 are not renamed. ")));
        assert_eq!(now(&folder), "1=1 2=2 4=3 x=x y=y", "and nobody took their names");
        drop((two, x));
        let again = all.again().unwrap();
        assert!(matches!(&again, Job::RenameAll(left) if left.len() == 4));
        assert_eq!(brought(all.run(again, &never)).1, None);
        assert_eq!(now(&folder), "2=1 3=2 4=3 x=y y=x");
        all.run(Job::Undo, &never);
        all.run(Job::Undo, &never);
        assert_eq!(now(&folder), "1=1 2=2 3=3 x=x y=y");
    }

    #[test]
    fn a_circle_is_gone_through_whole_or_not_at_all() {
        for held in ["a", "b", "c"] {
            let folder = Folder::new("many-circle");
            let mut all = changer();
            let job = begin(&folder, "a>b b>c c>a x>y");
            let open = fs::OpenOptions::new().read(true).share_mode(1).open(folder.at(held)).unwrap();
            let (files, problem) = brought(all.run(job, &never));
            assert_eq!(files, [(true, "y".into())], "{held}");
            assert!(problem.is_some_and(|words| words.starts_with("3 of 4 are not renamed. ")), "{held}");
            assert_eq!(now(&folder), "a=a b=b c=c y=x", "{held}");
            drop(open);
            let again = all.again().unwrap();
            assert_eq!(brought(all.run(again, &never)).1, None);
            assert_eq!(now(&folder), "a=c b=a c=b y=x", "{held}");
        }
    }

    #[test]
    fn stopped_anywhere_every_file_has_its_old_or_its_new_name() {
        for stop in 0..9 {
            let folder = Folder::new("many-stop");
            let left = Cell::new(stop);
            let stopped = || left.replace(left.get() - 1) <= 0;
            let mut all = Changer { stopped: &stopped, ..changer() };
            let job = begin(&folder, "a>b b>c c>a 1>2 2>3 x>y");
            let Job::RenameAll(pairs) = job.clone() else { unreachable!() };
            let (files, problem) = brought(all.run(job, &never));
            // Within the circle nobody asks.
            assert_eq!(problem.is_some(), stop < 3, "{stop}");
            assert!(all.again().is_none(), "the user wanted it so");
            assert_eq!(now(&folder).split(' ').count(), 6);
            for (from, to) in &pairs {
                let was = shown(from);
                let has = |path: &Path| fs::read_to_string(path).is_ok_and(|text| text == was);
                assert!(has(from) || has(to), "{stop}: {}", now(&folder));
            }
            left.set(i32::MAX);
            if !files.is_empty() {
                all.run(Job::Undo, &never);
            }
            assert_eq!(now(&folder), "1=1 2=2 a=a b=b c=c x=x", "{stop}");
        }
    }

    /// All files below, with what they were called at first, by their way from `folder`.
    fn all_below(folder: &Path, way: &str) -> Vec<String> {
        let mut out = Vec::new();
        for found in fs::read_dir(folder).unwrap().map(Result::unwrap) {
            let name = format!("{way}{}", found.file_name().to_string_lossy());
            if found.file_type().unwrap().is_dir() {
                out.extend(all_below(&found.path(), &format!("{name}/")));
            } else {
                out.push(format!("{name}={}", fs::read_to_string(found.path()).unwrap()));
            }
        }
        out.sort();
        out
    }

    #[test]
    fn a_folder_and_what_is_in_it_get_other_names_together_and_back() {
        let folder = Folder::new("many-nested");
        let mut all = changer();
        fs::create_dir_all(folder.at("a").join("in")).unwrap();
        fs::create_dir_all(folder.at("b")).unwrap();
        for name in [r"a\1", r"a\2", r"a\in\3", r"b\1"] {
            fs::write(folder.at(name), name.replace('\\', "/")).unwrap();
        }
        let below = || all_below(&folder.0, "").join(" ");
        let before = below();
        // The folders change names with one another, and so do two files in one of them.
        let pairs = [("a", "b"), ("b", "a"), (r"a\1", r"a\2"), (r"a\2", r"a\1"), (r"a\in", r"a\out")];
        let pairs = pairs.into_iter().chain([(r"a\in\3", r"a\in\4"), (r"b\1", r"b\9")]);
        let job = Job::RenameAll(pairs.map(|(from, to)| (folder.at(from), folder.at(to))).collect());
        let ways = |told: Told| {
            let Told::Brought { files, problem: None } = told else { panic!("{told:?}") };
            let way = |path: &Path| path.strip_prefix(&folder.0).unwrap().to_string_lossy().replace('\\', "/");
            let mut out: Vec<String> =
                files.iter().map(|file| format!("{}>{}", way(file.from.as_ref().unwrap()), way(&file.to))).collect();
            out.sort();
            out.join(" ")
        };
        let then = "a/9=b/1 b/1=a/2 b/2=a/1 b/out/4=a/in/3";
        let there = "a/1>b/2 a/2>b/1 a/in/3>b/out/4 a/in>b/out a>b b/1>a/9 b>a";
        assert_eq!((ways(all.run(job.clone(), &never)).as_str(), below().as_str()), (there, then));
        for _ in 0..2 {
            let back = "a/9>b/1 a>b b/1>a/2 b/2>a/1 b/out/4>a/in/3 b/out>a/in b>a";
            assert_eq!((ways(all.run(Job::Undo, &never)).as_str(), below()), (back, before.clone()));
            assert_eq!((ways(all.run(Job::Redo, &never)).as_str(), below().as_str()), (there, then));
        }
        all.run(Job::Undo, &never);

        // One file that is open keeps its name, and so the folders around it wait.
        let open = |name: &str| fs::OpenOptions::new().read(true).share_mode(1).open(folder.at(name)).unwrap();
        let held = open(r"a\in\3");
        assert!(brought(all.run(job, &never)).1.is_some());
        // Who wanted the name of a folder that kept it waits as well.
        assert_eq!(below(), "a/1=a/2 a/2=a/1 a/in/3=a/in/3 b/9=b/1");
        drop(held);
        let again = all.again().unwrap();
        assert_eq!(brought(all.run(again, &never)).1, None);
        assert_eq!(below(), then);
        // The same on the way back, where what is in a folder waits for it. Two steps by now.
        let held = open(r"b\out\4");
        assert!(brought(all.run(Job::Undo, &never)).1.is_some());
        assert_eq!(all_below(&folder.0, "").len(), 4);
        drop(held);
        for _ in 0..3 {
            all.run(Job::Undo, &never);
        }
        assert_eq!(below(), before);
    }

    #[test]
    fn hard_names_and_a_file_that_came_meanwhile() {
        let folder = Folder::new("many-hard");
        let mut all = changer();
        let hard = ["dot.", "space ", "nul", "zażółć 🍡.txt"];
        for name in hard {
            fs::write(super::super::exact(&folder.at(name)), name).unwrap();
        }
        fs::write(folder.at("3"), "theirs").unwrap();
        let pairs = hard.iter().enumerate().map(|(i, name)| (folder.at(name), folder.at(&i.to_string()))).collect();
        let (files, problem) = brought(all.run(Job::RenameAll(pairs), &never));
        assert_eq!((files.len(), problem.as_deref()), (3, Some("1 of 4 are not renamed. 3 is here already")));
        assert_eq!(fs::read_to_string(folder.at("3")).unwrap(), "theirs");
        assert_eq!(fs::read_to_string(folder.at("0")).unwrap(), "dot.");
        all.run(Job::Undo, &never);
        assert_eq!(fs::read_to_string(super::super::exact(&folder.at("space "))).unwrap(), "space ");
        // Another file with the name of one of them is not taken for it.
        all.run(Job::Redo, &never);
        fs::remove_file(folder.at("1")).unwrap();
        fs::write(folder.at("1"), "new").unwrap();
        let (_, problem) = brought(all.run(Job::Undo, &never));
        assert_eq!(problem.as_deref(), Some("1 of 3 are not called as before. 1 is another file by now"));
        assert_eq!(fs::read_to_string(folder.at("1")).unwrap(), "new");
    }
}

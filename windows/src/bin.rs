//! The Recycle Bin: moving a file there and never deleting it instead, bringing it back, and what is in it.
//!
//! Moving there may run other programs' code (they can have a say in what happens to folders): only a helper process may
//! call `Bin`. Bringing back is a rename, and runs none.

use std::cell::RefCell;
use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

use windows::Win32::Foundation::{E_ABORT, ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION};
use windows::Win32::Storage::FileSystem::GetDriveTypeW;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode};
use windows::Win32::UI::Shell::{
    FOF_ALLOWUNDO, FOF_NO_UI, FOFX_RECYCLEONDELETE, FileOperation, IFileOperation, IFileOperationProgressSink,
    IFileOperationProgressSink_Impl, IShellItem, SHCNE_UPDATEDIR, SHCNF_FLUSHNOWAIT, SHCNF_PATHW, SHChangeNotify,
    SHCreateItemFromParsingName, SIGDN, SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_FILESYSPATH,
    TSF_DELETE_RECYCLE_IF_POSSIBLE,
};
use windows::core::{HRESULT, HSTRING, PCWSTR, Ref, Result, implement};

use crate::access::{self, User};
use crate::change::{self, Id, Refused, exact};
use crate::com::Com;

/// The longest path that the shell takes, with the 0 after it.
const LONGEST: usize = 260;

/// What became of a file that was to go into the bin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fate {
    /// It is there, under this path.
    Binned(PathBuf),
    /// There is no bin for it, or Windows cannot put one with such a path there, so it is where it was.
    NoBin,
    /// It is where it was, for the reason that this code of Windows (as in `io::Error`) gives.
    Failed(i32),
}

/// The code of Windows in what the shell gives, which has some of its own for the same.
fn code(result: HRESULT) -> i32 {
    match result.0 as u32 {
        // COPYENGINE_E_ACCESS_DENIED_… and COPYENGINE_E_SHARING_VIOLATION_…, each _SRC and _DEST, and either comes.
        0x8027_0021 | 0x8027_0022 => ERROR_ACCESS_DENIED.0 as i32,
        0x8027_0027 | 0x8027_0028 => ERROR_SHARING_VIOLATION.0 as i32,
        code if code >> 16 == 0x8007 => (code & 0xFFFF) as i32,
        code => code as i32,
    }
}

/// Moves files to the Recycle Bin on the thread that made it.
pub struct Bin {
    _com: Com,
}

impl Bin {
    /// Also keeps this process from showing message boxes of Windows' own when an extension fails.
    pub fn start() -> Self {
        unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX) };
        Self { _com: Com::start() }
    }

    /// Moves the files, folders and links with these paths there, and says what became of each.
    pub fn take(&self, paths: &[PathBuf]) -> Vec<Fate> {
        let mut fates: Vec<Option<Fate>> = vec![None; paths.len()];
        loop {
            // One that has no bin ends the operation, so those after it need another. Many in one are ten times faster
            // than one by one.
            let left: Vec<usize> = (0..paths.len()).filter(|&i| fates[i].is_none()).collect();
            if left.is_empty() {
                break;
            }
            let seen: Vec<Rc<RefCell<Option<Fate>>>> = left.iter().map(|_| Rc::default()).collect();
            let done = take(left.iter().map(|&i| paths[i].as_path()).zip(&seen));
            let mut any = false;
            for (i, seen) in left.iter().zip(seen) {
                fates[*i] = seen.take();
                any |= fates[*i].is_some();
            }
            if !any {
                // Nothing said about any of them, so nothing done.
                let code = code(done.err().map_or(E_ABORT, |error| error.code()));
                left.into_iter().for_each(|i| fates[i] = Some(Fate::Failed(code)));
            }
        }
        fates.into_iter().flatten().collect()
    }
}

pub(crate) fn name(item: &IShellItem, form: SIGDN) -> Result<PathBuf> {
    let text = unsafe { item.GetDisplayName(form) }?;
    // SAFETY: the call above gave a text ending in 0, which is ours until it is freed.
    Ok(crate::known::take(text))
}

/// One operation for all of them. What became of each is written beside it, as far as the operation got.
fn take<'a>(all: impl Iterator<Item = (&'a Path, &'a Rc<RefCell<Option<Fate>>>)>) -> Result<()> {
    let operation: IFileOperation = unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_ALL) }?;
    unsafe { operation.SetOperationFlags(FOFX_RECYCLEONDELETE | FOF_ALLOWUNDO | FOF_NO_UI)? };
    let mut any = false;
    for (path, fate) in all {
        // Windows tidies some names, as those ending in a dot, and would then take another file.
        if path.as_os_str().encode_wide().count() >= LONGEST || tidied(path) {
            fate.replace(Some(Fate::NoBin));
            continue;
        }
        let item: Result<IShellItem> = unsafe { SHCreateItemFromParsingName(&HSTRING::from(path), None) };
        let item = item.and_then(|item| Ok(is_same(&name(&item, SIGDN_DESKTOPABSOLUTEPARSING)?, path).then_some(item)));
        let item = match item {
            Ok(Some(item)) => item,
            Ok(None) => {
                fate.replace(Some(Fate::NoBin));
                continue;
            }
            Err(error) => {
                fate.replace(Some(Fate::Failed(code(error.code()))));
                continue;
            }
        };
        let sink: IFileOperationProgressSink = Sink(fate.clone()).into();
        unsafe { operation.DeleteItem(&item, &sink)? };
        any = true;
    }
    if any { unsafe { operation.PerformOperations() } } else { Ok(()) }
}

/// Whether what the shell calls `named` is the file at `path`. It writes short names out in full, and letters as they are on the
/// drive, so another way to write it is no other file.
pub(crate) fn is_same(named: &Path, path: &Path) -> bool {
    named == path || matches!((change::id(named), change::id(path)), (Ok(named), Ok(path)) if named == path)
}

/// Whether Windows would leave out the end of a name in `path`.
pub fn tidied(path: &Path) -> bool {
    path.components().any(
        |part| matches!(part, Component::Normal(name) if matches!(name.as_encoded_bytes().last(), Some(b'.' | b' '))),
    )
}

#[implement(IFileOperationProgressSink)]
struct Sink(Rc<RefCell<Option<Fate>>>);

impl IFileOperationProgressSink_Impl for Sink_Impl {
    fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> Result<()> {
        // Without this mark Windows is about to delete it for good, whatever it was asked for. An error here stops it.
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
            self.0.replace(Some(Fate::NoBin));
            return Err(E_ABORT.into());
        }
        Ok(())
    }

    fn PostDeleteItem(&self, _: u32, _: Ref<IShellItem>, result: HRESULT, new: Ref<IShellItem>) -> Result<()> {
        let kept = || new.as_ref().and_then(|item| name(item, SIGDN_FILESYSPATH).ok());
        let mut fate = self.0.borrow_mut();
        // What stopped it is said again here, as a failure.
        if fate.is_none() {
            *fate = Some(match kept() {
                _ if result.is_err() => Fate::Failed(code(result)),
                Some(kept) => Fate::Binned(kept),
                None => Fate::Failed(code(E_ABORT)),
            });
        }
        Ok(())
    }

    fn StartOperations(&self) -> Result<()> {
        Ok(())
    }

    fn FinishOperations(&self, _: HRESULT) -> Result<()> {
        Ok(())
    }

    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }

    fn PostRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> Result<()> {
        Ok(())
    }

    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }

    fn PostMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> Result<()> {
        Ok(())
    }

    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }

    fn PostCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> Result<()> {
        Ok(())
    }

    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }

    fn PostNewItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> Result<()> {
        Ok(())
    }

    fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> {
        Ok(())
    }

    fn ResetTimer(&self) -> Result<()> {
        Ok(())
    }

    fn PauseTimer(&self) -> Result<()> {
        Ok(())
    }

    fn ResumeTimer(&self) -> Result<()> {
        Ok(())
    }
}

/// Where the bin keeps what it knows of the file it has at `kept`: `$Iname` for `$Rname`.
fn note(kept: &Path) -> Option<PathBuf> {
    let name = kept.file_name()?.to_str()?;
    Some(kept.with_file_name(format!("$I{}", name.strip_prefix("$R")?)))
}

/// Brings what the bin has at `kept` back to `to`, when it is the one `expected`. Fails with `AlreadyExists` when there is
/// something with that name again. Also gives whether it has its permissions again.
pub fn restore(kept: &Path, to: &Path, expected: Id) -> std::result::Result<(Id, bool), Refused> {
    let id = change::rename(kept, to, Some(expected))?;
    forget(kept);
    // On its way into the bin the shell gave it the bin's permissions: only its user could open it.
    Ok((id, access::inherit(to).is_ok()))
}

/// What the bin had at `kept`, in one of its folders, is there no longer. Without this it would still list it, and so would Explorer.
pub fn forget(kept: &Path) {
    let Some(note) = note(kept) else { return };
    let _ = std::fs::remove_file(exact(&note));
    if let Some(bin) = kept.parent() {
        let bin = HSTRING::from(bin);
        unsafe { SHChangeNotify(SHCNE_UPDATEDIR, SHCNF_PATHW | SHCNF_FLUSHNOWAIT, Some(bin.as_ptr().cast()), None) };
    }
}

/// Something in the bin, as its note has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binned {
    /// Where the bin has it.
    pub kept: PathBuf,
    /// Where it was.
    pub path: PathBuf,
    /// Bytes, of a folder all that is in it.
    pub size: u64,
    /// When it was deleted, in Windows' time.
    pub deleted: u64,
}

/// The longest note there is: a path of 32,767 units and what goes before it.
const NOTE: u64 = 28 + 2 * 32_768;

/// What a note says: its version, the size, the time, and the old path, which since Windows 10 has its length before it.
fn read(note: &[u8]) -> Option<(u64, u64, PathBuf)> {
    let number = |at: usize| Some(u64::from_le_bytes(note.get(at..at + 8)?.try_into().ok()?));
    let from = match number(0)? {
        1 => 24,
        2 => 28,
        _ => return None,
    };
    let units = note.get(from..)?.as_chunks().0.iter().map(|pair| u16::from_le_bytes(*pair));
    let path = PathBuf::from(OsString::from_wide(&units.take_while(|unit| *unit != 0).collect::<Vec<_>>()));
    // Whatever wrote it, nothing goes back to a place that is not said whole.
    let whole = path.is_absolute() && path.file_name().is_some();
    let whole = whole && !path.components().any(|part| part == Component::ParentDir);
    whole.then_some(Some((number(8)?, number(16)?, path)))?
}

/// What the bin knows of the file that it has at `kept`, which has to be in one of its folders.
pub fn origin(kept: &Path) -> Option<Binned> {
    let note = exact(&note(kept)?);
    if std::fs::metadata(&note).ok()?.len() > NOTE {
        return None;
    }
    let (size, deleted, path) = read(&std::fs::read(note).ok()?)?;
    Some(Binned { kept: kept.into(), path, size, deleted })
}

/// The folders in which this user's bin is, one on each drive that has any.
pub fn folders() -> Vec<PathBuf> {
    // As GetDriveTypeW says it: a stick or a disk in this PC. Servers have no bin, and asking one can take a minute.
    const LOCAL: [u32; 2] = [2, 3];
    let Some(user) = User::this().and_then(|user| user.text().ok()) else { return Vec::new() };
    let local = |letter: &char| LOCAL.contains(&unsafe { GetDriveTypeW(&HSTRING::from(format!(r"{letter}:\"))) });
    let bins = ('A'..='Z').filter(local).map(|letter| PathBuf::from(format!(r"{letter}:\$Recycle.Bin\{user}")));
    bins.filter(|bin| bin.is_dir()).collect()
}

/// What is in one of `folders`. Notes without their file are left out, as Explorer does.
pub fn held(folder: &Path) -> io::Result<Vec<(Binned, std::fs::Metadata)>> {
    let mut out = Vec::new();
    for found in std::fs::read_dir(exact(folder))?.flatten() {
        let name = found.file_name();
        let Some(kept) = name.to_str().and_then(|name| name.strip_prefix("$I")) else { continue };
        let kept = folder.join(format!("$R{kept}"));
        if let (Ok(data), Some(binned)) = (std::fs::symlink_metadata(exact(&kept)), origin(&kept)) {
            out.push((binned, data));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, OpenOptions};
    use std::os::windows::fs::OpenOptionsExt;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("mochi-files-bin-{name}-{}", std::process::id()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(exact(&self.0));
        }
    }

    fn run(command: &str, args: &[&str], path: &Path) -> String {
        let out = std::process::Command::new(command).arg(path).args(args).output().unwrap();
        assert!(out.status.success(), "{command} {args:?}");
        String::from_utf8_lossy(&out.stdout).replace(&path.display().to_string(), "")
    }

    /// Who may do what with it.
    fn access(path: &Path) -> String {
        run("icacls", &[], path)
    }

    fn link(from: &Path, to: &Path) {
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(from).arg(to).output();
        assert!(made.unwrap().status.success());
    }

    /// Into the bin and back out of it.
    fn there_and_back(bin: &Bin, path: &Path) {
        let Fate::Binned(kept) = bin.take(&[path.into()]).remove(0) else { panic!("{path:?}") };
        assert!(!fs::exists(exact(path)).unwrap() && note(&kept).is_some_and(|note| note.exists()));
        let (_, whole) = restore(&kept, path, change::id(&kept).unwrap()).unwrap();
        assert!(whole && !kept.exists() && note(&kept).is_some_and(|note| !note.exists()), "nothing is left there");
    }

    #[test]
    fn notes_of_old_and_new_windows_are_read_and_others_are_not() {
        let units = |path: &str| path.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        let note = |version: u64, path: &str| {
            let mut out = [version, 5, 9].map(u64::to_le_bytes).concat();
            if version == 2 {
                out.extend((path.encode_utf16().count() as u32 + 1).to_le_bytes());
            }
            out.extend(units(path));
            out
        };
        let path = r"C:\zażółć 🍡\a.txt";
        for version in [1, 2] {
            assert_eq!(read(&note(version, path)), Some((5, 9, path.into())));
        }
        assert_eq!(read(&note(3, path)), None);
        for wrong in ["", "a.txt", r"C:\", r"C:\a\..\b", r"\a"] {
            assert_eq!(read(&note(2, wrong)), None, "{wrong}");
        }
        let whole = note(2, path);
        (0..28).for_each(|end| assert_eq!(read(&whole[..end]), None));
    }

    #[test]
    fn the_bin_says_what_it_has() {
        let folder = Folder::new("held");
        let path = folder.0.join("dir");
        fs::create_dir(&path).unwrap();
        fs::write(path.join("in it"), "12345").unwrap();
        let Fate::Binned(kept) = Bin::start().take(std::slice::from_ref(&path)).remove(0) else { panic!() };
        let bins = folders();
        let all: Vec<_> = bins.iter().flat_map(|bin| held(bin).unwrap()).collect();
        let same = |found: &&(Binned, fs::Metadata)| change::id(&found.0.kept).unwrap() == change::id(&kept).unwrap();
        let (found, data) = all.iter().find(same).expect("it is in there");
        assert!(data.is_dir() && found.size == 5 && found.path.file_name() == path.file_name(), "{found:?}");
        fs::remove_dir_all(exact(&kept)).unwrap();
        forget(&kept);
        assert_eq!(origin(&kept), None);
    }

    #[test]
    fn every_name_goes_there_and_back_or_stays() {
        let folder = Folder::new("names");
        let deep = folder.0.join("d".repeat(200)).join("e".repeat(100));
        fs::create_dir_all(exact(&deep)).unwrap();
        let bin = Bin::start();
        let mut binned = 0;
        for at in [&folder.0, &deep] {
            for name in change::tests::hard() {
                let path = at.join(&name);
                // What Windows would take in its place.
                let tidy = at.join(name.to_string_lossy().trim_end_matches(['.', ' ']));
                fs::write(exact(&tidy), "another").unwrap();
                fs::write(exact(&path), "what is in it").unwrap();
                let fits = path.as_os_str().encode_wide().count() < LONGEST;
                if fits && !tidied(&path) {
                    there_and_back(&bin, &path);
                    binned += 1;
                } else {
                    assert_eq!(bin.take(std::slice::from_ref(&path)), [Fate::NoBin]);
                    assert!(fs::exists(exact(&tidy)).unwrap(), "{name:?}");
                }
                assert_eq!(fs::read(exact(&path)).unwrap(), b"what is in it");
                fs::remove_file(exact(&path)).unwrap();
                let _ = fs::remove_file(exact(&tidy));
            }
        }
        assert_eq!(binned, 5);
    }

    #[test]
    fn a_path_in_other_letters_is_the_same_file() {
        let folder = Folder::new("letters");
        fs::write(folder.0.join("a.txt"), "what is in it").unwrap();
        there_and_back(&Bin::start(), Path::new(&folder.0.join("A.TXT").to_string_lossy().to_uppercase()));
    }

    #[test]
    fn permissions_and_marks_come_back_too() {
        let folder = Folder::new("access");
        let at = |name: &str| folder.0.join(name);
        let everyone = |path: &Path| drop(run("icacls", &["/grant", "*S-1-1-0:(R)"], path));
        // One more that everything here takes from the folder.
        run("icacls", &["/grant", "*S-1-5-32-545:(OI)(CI)(RX)"], &folder.0);
        fs::write(at("own"), "x").unwrap();
        everyone(&at("own"));
        fs::write(at("apart"), "x").unwrap();
        run("icacls", &["/inheritance:d"], &at("apart"));
        everyone(&at("apart"));
        fs::create_dir(at("target")).unwrap();
        fs::write(at("target").join("kept"), "x").unwrap();
        fs::create_dir(at("tree")).unwrap();
        fs::write(at("tree").join("child"), "x").unwrap();
        everyone(&at("tree").join("child"));
        link(&at("tree").join("to target"), &at("target"));
        link(&at("link"), &at("target"));
        let mut rights = fs::metadata(at("apart")).unwrap().permissions();
        rights.set_readonly(true);
        fs::set_permissions(at("apart"), rights).unwrap();
        let bin = Bin::start();
        let all = ["own", "apart", "tree", r"tree\child", "link", "target", r"target\kept"];
        let before = all.map(|name| access(&at(name)));
        for name in ["own", "apart", "tree", "link"] {
            there_and_back(&bin, &at(name));
        }
        assert_eq!(all.map(|name| access(&at(name))), before);
        assert!(fs::metadata(at("apart")).unwrap().permissions().readonly() && fs::read_link(at("link")).is_ok());
        assert!(before[0].contains("(I)(RX)") && before[2] != before[3]);
        run("attrib", &["-r"], &at("apart"));
    }

    #[test]
    fn one_that_cannot_go_does_not_keep_the_others() {
        let folder = Folder::new("many");
        let at = |name: &str| folder.0.join(name);
        let names = ["a", "in use", "gone", "dot.", "b", "tree"];
        for name in ["a", "in use", "dot.", "b"] {
            fs::write(exact(&at(name)), name).unwrap();
        }
        // Deeper than the shell can name, in a folder that it can.
        let deep = at("tree").join("d".repeat(200)).join("e".repeat(100));
        fs::create_dir_all(exact(&deep)).unwrap();
        fs::write(exact(&deep.join("dot.")), "deep").unwrap();
        let open = OpenOptions::new().read(true).share_mode(0).open(at("in use")).unwrap();
        let fates = Bin::start().take(&names.map(at));
        drop(open);
        assert_eq!(fates[1..4], [Fate::Failed(32), Fate::Failed(2), Fate::NoBin]);
        assert!(!at("a").exists() && !at("b").exists() && at("in use").exists());
        fs::write(at("a"), "a new one").unwrap();
        for (name, fate) in names.into_iter().zip(fates) {
            let Fate::Binned(kept) = fate else { continue };
            let back = restore(&kept, &at(name), change::id(&kept).unwrap());
            if name == "a" {
                let Err(Refused::Windows(error)) = back else { panic!("{back:?}") };
                assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
                assert_eq!(fs::read(at("a")).unwrap(), b"a new one");
                restore(&kept, &at("a (2)"), change::id(&kept).unwrap()).unwrap();
            } else {
                back.unwrap();
            }
        }
        assert_eq!(
            (fs::read(at("b")).unwrap(), fs::read(exact(&deep.join("dot."))).unwrap()),
            (b"b".into(), b"deep".into())
        );
        assert_eq!(fs::read(at("a (2)")).unwrap(), b"a");
    }

    /// Run with a folder on a server or a drive without a bin in `MOCHI_NO_BIN`, such as `\\localhost\C$\Temp`. Without
    /// the check in `PreDeleteItem`, Windows deletes the file for good.
    #[test]
    #[ignore = "needs a place without a bin"]
    fn without_a_bin_files_stay() {
        let at = PathBuf::from(std::env::var_os("MOCHI_NO_BIN").expect("a folder without a bin"));
        let paths = ["1", "2", "3"].map(|name| at.join(format!("mochi-files-no-bin-{name}")));
        paths.iter().for_each(|path| fs::write(path, "x").unwrap());
        let fates = Bin::start().take(&paths);
        let there = paths.iter().filter(|path| path.exists()).count();
        paths.iter().for_each(|path| drop(fs::remove_file(path)));
        assert_eq!((fates, there), (vec![Fate::NoBin; 3], 3));
    }
}

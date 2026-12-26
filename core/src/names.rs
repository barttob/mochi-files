//! Names as the user gives them to files: what Windows takes, and which part is chosen to be typed over. And paths once a
//! folder in them has another name.

use std::path::{Component, Path, PathBuf};

/// The longest name on every file system there is, in units of UTF-16.
const LONGEST: usize = 255;
/// Names of devices. Windows opens the device instead of a file with such a name, whatever its extension.
const DEVICES: [&str; 6] = ["con", "prn", "aux", "nul", "conin$", "conout$"];

/// The ends of the names of archives that open like folders. A longer one goes before its own end.
const ARCHIVES: [&str; 4] = [".tar.gz", ".tgz", ".tar", ".zip"];

/// `name` without its end, when it is that of an archive that opens like a folder.
pub fn archive_stem(name: &str) -> Option<&str> {
    ARCHIVES.iter().find_map(|end| {
        let at = name.len().checked_sub(end.len()).filter(|at| *at > 0)?;
        name.get(at..)?.eq_ignore_ascii_case(end).then(|| &name[..at])
    })
}

/// The name for a file or folder that `typed` means, or why it cannot be one.
///
/// Dots and spaces at the end go, as everywhere in Windows: most programs cannot open a file with such a name.
pub fn check(typed: &str) -> Result<String, String> {
    let name = typed.trim_start_matches(' ').trim_end_matches(['.', ' ']);
    if name.is_empty() {
        return Err("A name needs at least one letter or digit".into());
    }
    if let Some(sign) = name.chars().find(|c| r#"\/:*?"<>|"#.contains(*c)) {
        return Err(format!("A name cannot have {sign} in it"));
    }
    if name.contains(|c: char| c.is_control()) {
        return Err("A name cannot have a line break or tab in it".into());
    }
    let stem = name.split('.').next().unwrap_or(name).trim_end().to_lowercase();
    let port = |stem: &str| {
        let number = stem.strip_prefix("com").or(stem.strip_prefix("lpt"));
        number.is_some_and(|n| matches!(n, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"))
    };
    if DEVICES.contains(&stem.as_str()) || port(&stem) {
        return Err(format!("Windows keeps the name {stem} for itself"));
    }
    if name.encode_utf16().count() > LONGEST {
        return Err(format!("A name can have {LONGEST} characters at most"));
    }
    Ok(name.into())
}

/// How many bytes of `name` come before its extension: what is chosen when it is about to be changed.
pub fn stem(name: &str, folder: bool) -> usize {
    name.rfind('.').filter(|&at| at > 0 && !folder).unwrap_or(name.len())
}

/// `path` now that `from`, which is it or holds it, is called `to`; None when it is elsewhere.
pub fn rebase(path: &Path, from: &Path, to: &Path) -> Option<PathBuf> {
    let same = |a: Component, b: Component| a.as_os_str().eq_ignore_ascii_case(b.as_os_str());
    let mut rest = path.components();
    for part in from.components() {
        rest.next().filter(|next| same(*next, part))?;
    }
    let rest = rest.as_path();
    Some(if rest.as_os_str().is_empty() { to.to_path_buf() } else { to.join(rest) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archives_are_known_by_the_end_of_their_name() {
        for (name, stem) in [
            ("a.zip", Some("a")),
            ("mochi-1.2.TAR.GZ", Some("mochi-1.2")),
            ("b.tgz", Some("b")),
            ("c.tar", Some("c")),
            (".zip", None),
            ("ż.gz", None),
            ("zip", None),
            ("żip", None),
        ] {
            assert_eq!(archive_stem(name), stem, "{name}");
        }
    }

    #[test]
    fn names_windows_refuses_or_would_change_are_known_before() {
        for (typed, name) in [
            ("zażółć 🍡.txt", "zażółć 🍡.txt"),
            ("  a b . . ", "a b"),
            (".gitignore", ".gitignore"),
            ("...a", "...a"),
            ("console.txt", "console.txt"),
            ("com10", "com10"),
            ("שלום", "שלום"),
        ] {
            assert_eq!(check(typed), Ok(name.into()));
        }
        for wrong in
            ["", " ", "..", ". .", "a/b", r"a\b", "a:b", "what?", "a\tb", "con", "CON.txt", "nul .x", "Lpt1.a.b"]
        {
            assert!(check(wrong).is_err(), "{wrong}");
        }
        assert!(check(&"ż".repeat(255)).is_ok() && check(&"ż".repeat(256)).is_err());
        assert!(check(&"🍡".repeat(128)).is_err(), "two units each");
    }

    #[test]
    fn the_extension_is_left_alone() {
        let chosen = |name: &'static str, folder| &name[..stem(name, folder)];
        assert_eq!(chosen("a.tar.gz", false), "a.tar");
        assert_eq!(
            (chosen("v1.2", true), chosen(".bashrc", false), chosen("README", false)),
            ("v1.2", ".bashrc", "README")
        );
    }

    #[test]
    fn paths_below_a_renamed_folder_go_with_it() {
        let now = |path: &str| rebase(Path::new(path), Path::new(r"C:\a\Old"), Path::new(r"C:\a\new"));
        assert_eq!(now(r"C:\a\Old"), Some(r"C:\a\new".into()));
        assert_eq!(now(r"c:\A\old\x\y"), Some(r"C:\a\new\x\y".into()));
        assert_eq!((now(r"C:\a\Older"), now(r"C:\a"), now(r"D:\a\Old")), (None, None, None));
        assert_eq!(
            rebase(Path::new(r"\\nas\s\a\b"), Path::new(r"\\nas\s\a"), Path::new(r"\\nas\s\c")),
            Some(r"\\nas\s\c\b".into())
        );
    }
}

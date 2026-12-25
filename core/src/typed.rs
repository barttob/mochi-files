//! Paths as people type them: `%APPDATA%\x`, `~\Documents`, quotes and slashes either way.

/// Splits `text` into the folder it names so far, with its last separator, and the beginning of a name in it.
pub fn split(text: &str) -> (&str, &str) {
    text.split_at(text.rfind(['\\', '/']).map_or(0, |at| at + 1))
}

/// `text` without the quotes and spaces around it, and with each `%NAME%` that `variable` knows and a leading `~`
/// replaced. What `variable` does not know stays, since a name may have a `%` in it.
pub fn expand(text: &str, home: &str, variable: &dyn Fn(&str) -> Option<String>) -> String {
    let text = text.trim().trim_matches('"').trim();
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    if let Some(after) = text.strip_prefix('~').filter(|after| after.is_empty() || after.starts_with(['\\', '/'])) {
        out.push_str(home);
        rest = after;
    }
    while let Some((before, after)) = rest.split_once('%') {
        out.push_str(before);
        match after.split_once('%').and_then(|(name, after)| Some((variable(name)?, after))) {
            Some((value, after)) => {
                out.push_str(&value);
                rest = after;
            }
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_folders_expand_and_other_signs_stay() {
        let variable = |name: &str| name.eq_ignore_ascii_case("temp").then(|| r"D:\t".to_string());
        let cases = [
            (r"%TEMP%\x", r"D:\t\x"),
            (" \"%temp%\" ", r"D:\t"),
            ("~", r"C:\me"),
            (r"~\a", r"C:\me\a"),
            (r"C:\~\a", r"C:\~\a"),
            ("~old", "~old"),
            (r"C:\100% sure\50%", r"C:\100% sure\50%"),
            (r"C:\100% of %temp%", r"C:\100% of D:\t"),
            ("%%", "%%"),
            ("", ""),
        ];
        for (typed, expected) in cases {
            assert_eq!(expand(typed, r"C:\me", &variable), expected, "{typed}");
        }
    }

    #[test]
    fn a_path_splits_after_its_last_separator() {
        assert_eq!(split(r"C:\Users\m"), (r"C:\Users\", "m"));
        assert_eq!(split("C:/Us"), ("C:/", "Us"));
        assert_eq!(split("doc"), ("", "doc"));
    }
}

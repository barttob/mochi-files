//! The Recycle Bin as a folder that can be gone to: what it is called, and which paths lead into it.

use std::path::{Component, Path};

use crate::entry::{Column, Order};

/// Its path here, which is what Windows calls it. No file can have it, for the colon.
pub const PLACE: &str = "shell:RecycleBinFolder";
pub const NAME: &str = "Recycle Bin";
/// What was deleted last comes first, unless the user wants another order.
pub const ORDER: Order = Order { column: Column::Modified, descending: true };
/// The folder on each drive that Windows keeps its part in.
const KEPT: &str = "$Recycle.Bin";

/// Whether `path` is the Recycle Bin.
pub fn is(path: &Path) -> bool {
    path.as_os_str().eq_ignore_ascii_case(PLACE)
}

/// Whether `path` is where a drive keeps what was deleted, or in it.
pub fn holds(path: &Path) -> bool {
    path.components().any(|part| matches!(part, Component::Normal(name) if name.eq_ignore_ascii_case(KEPT)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_deleted_is_told_from_everything_else() {
        assert!(holds(Path::new(r"D:\$RECYCLE.BIN\S-1-5-21\$R1.txt")) && holds(Path::new(r"C:\$Recycle.Bin")));
        assert!(!holds(Path::new(r"C:\my $Recycle.Bin\a")) && !holds(Path::new(PLACE)));
        assert!(is(Path::new("SHELL:recyclebinfolder")) && !is(Path::new(r"shell:RecycleBinFolder\a")));
    }
}

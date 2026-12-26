//! `mochi-files benchmark` from start to end, as a program of its own: it uses Windows' graphics, which no other test may do beside it.

use std::process::{Command, Stdio};

#[test]
fn it_measures_everything_and_leaves_nothing_behind() {
    let program = env!("CARGO_BIN_EXE_mochi-files");
    let mut run = Command::new(program);
    run.args(["benchmark", "--files", "2000", "--no-windows"]).stdout(Stdio::piped()).stderr(Stdio::piped());
    let run = run.spawn().unwrap();
    let folder = std::env::temp_dir().join(format!("mochi-files-benchmark-{}", run.id()));
    let done = run.wait_with_output().unwrap();
    let (said, wrong) = (String::from_utf8(done.stdout).unwrap(), String::from_utf8_lossy(&done.stderr).into_owned());
    // A debug build may be over budget, which is 1. Anything else is a crash.
    let over = done.status.code() == Some(1) && wrong.contains("over budget");
    assert!(done.status.success() || over, "{:?} {wrong}", done.status);
    assert_eq!(said.matches("| An event: ").count(), 6, "{said}");
    assert!(said.contains("| Read a folder: everything, in order |") && !said.contains("| Start"));
    assert!(!folder.exists());
}

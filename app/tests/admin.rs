//! The helper with an administrator's rights, as Windows starts it, but with the rights of this test.

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use files_windows::admin::{self, End};

#[test]
fn the_helper_does_nothing_without_a_whole_order_and_ends_with_the_window() {
    let start = |name: &str| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_mochi-files"));
        command.args([files_services::ADMIN, name]).stderr(Stdio::null()).spawn().unwrap()
    };
    // Nobody is at the pipe.
    assert!(!start(&admin::name()).wait().unwrap().success());
    for order in [&[][..], &[0, 0, 0, 0, 1], &[99, 0, 0, 0]] {
        let name = admin::name();
        let ends = ["up", "down"].map(|end| End::new(&format!("{name}-{end}")).unwrap());
        let mut helper = start(&name);
        let begun = Instant::now();
        let over = || begun.elapsed() > Duration::from_secs(20);
        let [mut up, mut down] = ends.map(|end| end.wait_for(helper.id(), &over).unwrap());
        down.write_all(order).unwrap();
        drop(down);
        assert!(!helper.wait().unwrap().success(), "{order:?}");
        let mut said = Vec::new();
        up.read_to_end(&mut said).unwrap();
        assert!(said.is_empty());
    }
}

//! Sizes in words.

/// `bytes` in the largest unit that keeps it at 1 or more, with a decimal below 10: `820 B`, `1.4 MB`, `23 GB`.
pub fn words(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["KB", "MB", "GB", "TB", "PB", "EB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    // Compared as it is written, so that nothing reads `1024 KB`.
    while value.round() >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    let digits = usize::from(value < 9.95);
    format!("{value:.digits$} {}", UNITS[unit])
}

#[cfg(test)]
mod tests {
    #[test]
    fn sizes_change_unit_where_they_should() {
        let cases: [(u64, &str); 8] = [
            (0, "0 B"),
            (1023, "1023 B"),
            (1024, "1.0 KB"),
            (10_189, "10 KB"),
            (1024 * 1024 - 1, "1.0 MB"),
            (1_500_000, "1.4 MB"),
            (25 << 30, "25 GB"),
            (u64::MAX, "16 EB"),
        ];
        for (bytes, words) in cases {
            assert_eq!(super::words(bytes), words, "{bytes}");
        }
    }
}

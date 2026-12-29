pub fn size_label(bytes: u64) -> String {
    let kilobytes = bytes.div_ceil(1000);
    let megabytes = bytes as f64 / 1_000_000.0;
    if kilobytes < 1000 {
        format!("{kilobytes} KB")
    } else if megabytes < 99.95 {
        format!("{megabytes:.1} MB")
    } else if megabytes < 999.5 {
        format!("{megabytes:.0} MB")
    } else {
        format!("{:.1} GB", megabytes / 1000.0)
    }
}

#[cfg(test)]
#[path = "size_test.rs"]
mod tests;

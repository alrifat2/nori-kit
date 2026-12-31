use std::{io, path::Path, sync::LazyLock};

use regex::{Captures, Regex};

use super::package_copy::copy_package;

static UNSHOWN_CELL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(<c\s(?:[^>]*\s)?t=")([be])("[^>]*>(?:<f[^<]*</f>|<f[^>]*/>)?<v>)([^<]*)(</v>)"#)
        .expect("the pattern is valid")
});

pub fn copy_with_shown_cells(input: &Path, output: &Path) -> io::Result<()> {
    copy_package(
        input,
        output,
        |name| name.starts_with("xl/worksheets/") && name.ends_with(".xml"),
        |sheet| Ok(with_shown_cells(sheet)),
    )
}

fn with_shown_cells(sheet: &str) -> String {
    let as_text = |cell: &Captures| {
        let value = match (&cell[2], &cell[4]) {
            ("b", "1") => "TRUE",
            ("b", _) => "FALSE",
            (_, error) => error,
        };
        format!("{}str{}{value}{}", &cell[1], &cell[3], &cell[5])
    };
    UNSHOWN_CELL.replace_all(sheet, as_text).into_owned()
}

#[cfg(test)]
#[path = "shown_cells_test.rs"]
mod tests;

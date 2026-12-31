use std::{
    fs::File,
    io::{self, Read, Write},
    path::Path,
};

use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

pub fn copy_package(
    input: &Path,
    output: &Path,
    should_change: impl Fn(&str) -> bool,
    mut change: impl FnMut(&str) -> io::Result<String>,
) -> io::Result<()> {
    let mut source = ZipArchive::new(File::open(input)?)?;
    let mut copy = ZipWriter::new(File::create(output)?);
    let packed = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for index in 0..source.len() {
        let part = source.by_index_raw(index)?;
        let name = part.name()?.into_owned();
        if !should_change(&name) {
            copy.raw_copy_file(part)?;
            continue;
        }
        drop(part);
        let mut text = String::new();
        source.by_index(index)?.read_to_string(&mut text)?;
        copy.start_file(name, packed)?;
        copy.write_all(change(&text)?.as_bytes())?;
    }
    copy.finish()?;
    Ok(())
}

use std::{
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const LONGEST_RUN: Duration = Duration::from_secs(120);
const CHECK_INTERVAL: Duration = Duration::from_millis(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextFormat {
    Word,
    Plain,
}

impl TextFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Word => "docx",
            Self::Plain => "txt",
        }
    }
}

pub fn office_preview(
    input: &Path,
    folder: &Path,
    is_cancelled: &dyn Fn() -> bool,
) -> io::Result<PathBuf> {
    let mut command = Command::new("/usr/bin/qlmanage");
    command.args(["-p", "-o"]).arg(folder).arg(input);
    run(&mut command, is_cancelled)?;
    let mut name = input.file_name().unwrap_or_default().to_owned();
    name.push(".qlpreview");
    let page = folder.join(name).join("Preview.html");
    if page.is_file() {
        Ok(page)
    } else {
        Err(io::Error::other("the file cannot be read"))
    }
}

pub fn rewrite_text(
    input: &Path,
    output: &Path,
    format: TextFormat,
    is_cancelled: &dyn Fn() -> bool,
) -> io::Result<()> {
    let mut command = Command::new("/usr/bin/textutil");
    command.args(["-convert", format.extension(), "-noload", "-nostore"]);
    command.args(["-inputencoding", "UTF-8", "-encoding", "UTF-8"]);
    command.args([OsStr::new("-output"), output.as_os_str(), OsStr::new("--")]);
    command.arg(input);
    run(&mut command, is_cancelled)?;
    match fs::metadata(output) {
        Ok(_) => Ok(()),
        Err(_) => Err(io::Error::other("the file cannot be read")),
    }
}

fn run(command: &mut Command, is_cancelled: &dyn Fn() -> bool) -> io::Result<()> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return if status.success() {
                Ok(())
            } else {
                Err(io::Error::other("the file cannot be read"))
            };
        }
        let stopped = if is_cancelled() {
            Some(io::ErrorKind::Interrupted)
        } else if started.elapsed() > LONGEST_RUN {
            Some(io::ErrorKind::TimedOut)
        } else {
            None
        };
        if let Some(reason) = stopped {
            child.kill()?;
            child.wait()?;
            return Err(reason.into());
        }
        thread::sleep(CHECK_INTERVAL);
    }
}

#[cfg(test)]
#[path = "converter_test.rs"]
mod tests;

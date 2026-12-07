use crate::error::{Error, Result};
use crate::ui;
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// The server accepts JSON bodies up to 2 MB; stay slightly below that.
pub const MAX_BODY_BYTES: usize = 2_000_000;

/// Default fragment name for data read from stdin.
pub const DEFAULT_STDIN_NAME: &str = "snippet.txt";

/// A local file (or stdin) read for upload.
#[derive(Debug, Clone, PartialEq)]
pub struct InputFile {
    pub file_name: String,
    pub code: String,
}

fn decode(bytes: Vec<u8>, what: &str) -> Result<String> {
    String::from_utf8(bytes)
        .map_err(|_| Error::invalid(format!("{what}: binary/non-UTF-8 content is not supported")))
}

/// Read and validate a regular UTF-8 file.
pub fn read_input_file(path: &Path) -> Result<InputFile> {
    let shown = path.display().to_string();
    let meta = fs::metadata(path).map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            Error::invalid(format!("file does not exist: {shown}"))
        } else {
            Error::io(&shown, e)
        }
    })?;
    if !meta.is_file() {
        return Err(Error::invalid(format!("not a regular file: {shown}")));
    }
    if meta.len() >= MAX_BODY_BYTES as u64 {
        return Err(Error::invalid(format!(
            "{shown}: file is too large (limit is 2 MB in total)"
        )));
    }
    let bytes = fs::read(path).map_err(|e| Error::io(&shown, e))?;
    let code = decode(bytes, &shown)?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| Error::invalid(format!("invalid file name: {shown}")))?
        .to_string();
    Ok(InputFile { file_name, code })
}

/// Read a UTF-8 fragment from the given reader (normally stdin).
pub fn read_from(reader: &mut dyn Read, name: &str) -> Result<InputFile> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_BODY_BYTES as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| Error::io("<stdin>", e))?;
    if bytes.len() >= MAX_BODY_BYTES {
        return Err(Error::invalid(
            "<stdin>: input is too large (limit is 2 MB)",
        ));
    }
    let code = decode(bytes, "<stdin>")?;
    Ok(InputFile {
        file_name: safe_file_name(name)?,
        code,
    })
}

const WINDOWS_RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Reduce an untrusted file name to a single name that is safe on every platform.
///
/// Both `/` and `\` count as separators; only the last non-empty component is
/// kept. Characters that are invalid on some platform (`: < > " | ? *`) and
/// control characters become `_`, trailing dots and spaces are dropped and
/// reserved Windows device names get a `_` prefix. Names consisting only of
/// dots or spaces (including `.` and `..`) and names with NUL are rejected.
pub fn safe_file_name(name: &str) -> Result<String> {
    let unsafe_name = || Error::invalid(format!("unsafe file name: {}", ui::clean_line(name)));
    if name.contains('\0') {
        return Err(unsafe_name());
    }
    let base = name
        .rsplit(['/', '\\'])
        .find(|c| !c.is_empty())
        .unwrap_or("");
    let replaced: String = base
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, ':' | '<' | '>' | '"' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = replaced.trim_end_matches(['.', ' ']);
    if trimmed.is_empty() || replaced.chars().all(|c| c == '.' || c == ' ') {
        return Err(unsafe_name());
    }
    let stem = trimmed.split('.').next().unwrap_or("").trim_end();
    if WINDOWS_RESERVED
        .iter()
        .any(|r| r.eq_ignore_ascii_case(stem))
    {
        return Ok(format!("_{trimmed}"));
    }
    Ok(trimmed.to_string())
}

/// Safe names for all `names`; fails if two of them collide after cleaning.
pub fn unique_safe_names<'a>(names: impl IntoIterator<Item = &'a str>) -> Result<Vec<String>> {
    let mut seen: Vec<(String, &str)> = Vec::new();
    let mut out = Vec::new();
    for raw in names {
        let safe = safe_file_name(raw)?;
        let key = safe.to_lowercase();
        if let Some((_, first)) = seen.iter().find(|(k, _)| *k == key) {
            return Err(Error::invalid(format!(
                "files {:?} and {:?} would both be written as {safe:?}; select one with -f <NAME>",
                ui::clean_line(first),
                ui::clean_line(raw)
            )));
        }
        seen.push((key, raw));
        out.push(safe);
    }
    Ok(out)
}

/// What to do when the target file already exists.
pub enum Overwrite<'a> {
    /// Fail with an error.
    Never,
    /// Replace silently.
    Always,
    /// Ask the callback; `false` skips the file.
    Ask(&'a mut dyn FnMut(&Path) -> Result<bool>),
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Write `code` to `dir/<safe name>`. Returns `None` if the file was skipped.
///
/// A new file is created exclusively. An existing file (or symlink) is
/// replaced by renaming a temporary file over it, so links are never followed.
pub fn write_fragment(
    dir: &Path,
    file_name: &str,
    code: &str,
    mut overwrite: Overwrite,
) -> Result<Option<PathBuf>> {
    let name = safe_file_name(file_name)?;
    fs::create_dir_all(dir).map_err(|e| Error::io(dir.display().to_string(), e))?;
    let path = dir.join(&name);
    if path.parent() != Some(dir) {
        return Err(Error::invalid(format!(
            "refusing to write outside {}",
            dir.display()
        )));
    }
    let shown = path.display().to_string();
    let exists_err =
        || Error::invalid(format!("{shown} already exists (use --force to overwrite)"));

    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let created = OpenOptions::new().write(true).create_new(true).open(&path);
            match created {
                Ok(mut f) => {
                    f.write_all(code.as_bytes())
                        .map_err(|e| Error::io(&shown, e))?;
                    Ok(Some(path))
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(exists_err()),
                Err(e) => Err(Error::io(&shown, e)),
            }
        }
        Err(e) => Err(Error::io(&shown, e)),
        Ok(meta) => {
            if !(meta.is_file() || meta.file_type().is_symlink()) {
                return Err(Error::invalid(format!("{shown} exists and is not a file")));
            }
            let replace = match &mut overwrite {
                Overwrite::Never => return Err(exists_err()),
                Overwrite::Always => true,
                Overwrite::Ask(ask) => ask(&path)?,
            };
            if !replace {
                return Ok(None);
            }
            replace_file(dir, &path, code)?;
            Ok(Some(path))
        }
    }
}

/// Write to a fresh temporary file next to `path` and rename it over `path`.
fn replace_file(dir: &Path, path: &Path, code: &str) -> Result<()> {
    let shown = path.display().to_string();
    let tmp = dir.join(format!(
        ".bytestashy.{}.{}.tmp",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| -> io::Result<()> {
        let mut f = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        f.write_all(code.as_bytes())?;
        f.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if let Err(e) = result {
        let _ = fs::remove_file(&tmp);
        return Err(Error::io(shown, e));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_names_reduce_to_basename() {
        assert_eq!(safe_file_name("../x").unwrap(), "x");
        assert_eq!(safe_file_name("/etc/passwd").unwrap(), "passwd");
        assert_eq!(safe_file_name("a/../../b").unwrap(), "b");
        assert_eq!(safe_file_name("C:\\x").unwrap(), "x");
        assert_eq!(safe_file_name("..\\..\\evil.sh").unwrap(), "evil.sh");
        assert_eq!(safe_file_name("plain.txt").unwrap(), "plain.txt");
        assert_eq!(safe_file_name("dir/").unwrap(), "dir");
        assert_eq!(safe_file_name(".bashrc").unwrap(), ".bashrc");
    }

    #[test]
    fn platform_unsafe_names_are_neutralized() {
        assert_eq!(safe_file_name("C:evil.bat").unwrap(), "C_evil.bat");
        assert_eq!(safe_file_name("a.txt:ads").unwrap(), "a.txt_ads");
        assert_eq!(safe_file_name("NUL.txt").unwrap(), "_NUL.txt");
        assert_eq!(safe_file_name("con").unwrap(), "_con");
        assert_eq!(safe_file_name("Lpt1").unwrap(), "_Lpt1");
        assert_eq!(safe_file_name("com10").unwrap(), "com10");
        assert_eq!(safe_file_name("a<b>|\"?*c").unwrap(), "a_b_____c");
        assert_eq!(safe_file_name("x\x1b[31m.sh").unwrap(), "x_[31m.sh");
        assert_eq!(safe_file_name("name. . ").unwrap(), "name");
        assert_eq!(safe_file_name("a\tb").unwrap(), "a_b");
    }

    #[test]
    fn colliding_names_are_detected() {
        assert_eq!(unique_safe_names(["a", "b"]).unwrap(), ["a", "b"]);
        let err = unique_safe_names(["../a", "a"]).unwrap_err();
        assert!(err.to_string().contains("-f <NAME>"));
        assert!(unique_safe_names(["A.txt", "a.txt"]).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_replaced_not_followed() {
        let tmp = tempfile::tempdir().unwrap();
        let outside = tmp.path().join("outside.txt");
        fs::write(&outside, "precious").unwrap();
        let dir = tmp.path().join("dir");
        fs::create_dir(&dir).unwrap();
        std::os::unix::fs::symlink(&outside, dir.join("a.txt")).unwrap();

        assert!(write_fragment(&dir, "a.txt", "x", Overwrite::Never).is_err());
        write_fragment(&dir, "a.txt", "new", Overwrite::Always).unwrap();
        assert_eq!(fs::read_to_string(&outside).unwrap(), "precious");
        assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "new");
        assert!(
            !fs::symlink_metadata(dir.join("a.txt"))
                .unwrap()
                .file_type()
                .is_symlink()
        );

        // dangling symlink and Ask path
        std::os::unix::fs::symlink(tmp.path().join("nope"), dir.join("b.txt")).unwrap();
        let mut yes = |_: &Path| Ok(true);
        write_fragment(&dir, "b.txt", "b", Overwrite::Ask(&mut yes)).unwrap();
        assert!(!tmp.path().join("nope").exists());
        assert_eq!(fs::read_to_string(dir.join("b.txt")).unwrap(), "b");
    }

    #[test]
    fn directories_are_not_overwritten() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("d")).unwrap();
        assert!(write_fragment(tmp.path(), "d", "x", Overwrite::Always).is_err());
    }

    #[test]
    fn unsafe_names_rejected() {
        for bad in ["", ".", "..", "/", "a/..", "../..", "a\\..", "x\0y"] {
            assert!(safe_file_name(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn write_never_escapes_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("out");
        let p = write_fragment(&dir, "../evil.sh", "x", Overwrite::Never)
            .unwrap()
            .unwrap();
        assert_eq!(p, dir.join("evil.sh"));
        assert!(!tmp.path().join("evil.sh").exists());
    }

    #[test]
    fn existing_files_are_protected() {
        let tmp = tempfile::tempdir().unwrap();
        write_fragment(tmp.path(), "a.txt", "one", Overwrite::Never).unwrap();
        assert!(write_fragment(tmp.path(), "a.txt", "two", Overwrite::Never).is_err());
        assert_eq!(fs::read_to_string(tmp.path().join("a.txt")).unwrap(), "one");
        let mut no = |_: &Path| Ok(false);
        assert!(
            write_fragment(tmp.path(), "a.txt", "two", Overwrite::Ask(&mut no))
                .unwrap()
                .is_none()
        );
        write_fragment(tmp.path(), "a.txt", "two", Overwrite::Always).unwrap();
        assert_eq!(fs::read_to_string(tmp.path().join("a.txt")).unwrap(), "two");
    }

    #[test]
    fn rejects_non_utf8_and_dirs_and_missing() {
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path().join("b.bin");
        fs::write(&bin, [0xff, 0xfe, 0x00]).unwrap();
        let err = read_input_file(&bin).unwrap_err();
        assert!(err.to_string().contains("non-UTF-8"));
        assert!(read_input_file(tmp.path()).is_err());
        assert!(read_input_file(&tmp.path().join("nope")).is_err());
        let ok = tmp.path().join("ok.rs");
        fs::write(&ok, "fn main(){}").unwrap();
        let f = read_input_file(&ok).unwrap();
        assert_eq!(f.file_name, "ok.rs");
    }
}

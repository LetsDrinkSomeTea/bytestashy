use colored::Colorize;
use std::io::IsTerminal;

/// Per-invocation settings shared by all commands.
#[derive(Debug, Clone)]
pub struct Ctx {
    /// `--url` override
    pub url: Option<String>,
    /// Machine-readable output
    pub json: bool,
    /// Suppress informational messages
    pub quiet: bool,
    /// Prompts are allowed (stdin, stdout and stderr are all terminals)
    pub interactive: bool,
}

impl Ctx {
    /// Informational message on stderr (hidden by `--quiet`).
    pub fn info(&self, msg: impl AsRef<str>) {
        if !self.quiet {
            eprintln!("{}", msg.as_ref());
        }
    }

    /// Warning on stderr (hidden by `--quiet`).
    pub fn warn(&self, msg: impl AsRef<str>) {
        if !self.quiet {
            eprintln!("{} {}", "warning:".yellow().bold(), msg.as_ref());
        }
    }
}

/// True if prompts can be shown to a human.
pub fn is_interactive() -> bool {
    std::io::stdin().is_terminal()
        && std::io::stdout().is_terminal()
        && std::io::stderr().is_terminal()
}

pub fn stdin_is_tty() -> bool {
    std::io::stdin().is_terminal()
}

/// Decide about colored output: disabled by `--no-color`, `NO_COLOR` or when
/// stdout is not a terminal.
pub fn setup_colors(no_color: bool) {
    let env_no_color = std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty());
    if no_color || env_no_color || !std::io::stdout().is_terminal() {
        colored::control::set_override(false);
    }
}

/// Write to stdout; a closed pipe (e.g. `| head`) ends the process quietly.
pub fn out(text: impl AsRef<str>) {
    use std::io::Write;
    let mut stdout = std::io::stdout().lock();
    if let Err(e) = stdout
        .write_all(text.as_ref().as_bytes())
        .and_then(|()| stdout.flush())
    {
        if e.kind() == std::io::ErrorKind::BrokenPipe {
            std::process::exit(0);
        }
        eprintln!("error: cannot write to stdout: {e}");
        std::process::exit(1);
    }
}

/// Make untrusted text safe for one line of terminal output: whitespace
/// control characters become spaces, all other control characters (ESC, BEL,
/// NUL, C1, ...) become `?`.
pub fn clean_line(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\n' | '\r' | '\t' => ' ',
            c if c.is_control() => '?',
            c => c,
        })
        .collect()
}

/// Like [`clean_line`], but keeps newlines and tabs (for multi-line text).
pub fn clean_text(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\n' | '\t' => c,
            c if c.is_control() => '?',
            c => c,
        })
        .collect()
}

/// Shorten `s` to at most `max` characters (not bytes), adding an ellipsis.
/// Control characters are neutralized as in [`clean_line`].
pub fn truncate(s: &str, max: usize) -> String {
    let flat = clean_line(s);
    if flat.chars().count() <= max {
        return flat;
    }
    let keep = max.saturating_sub(1);
    let mut out: String = flat.chars().take(keep).collect();
    out.push('…');
    out
}

/// Pad `s` with spaces on the right to `width` characters.
pub fn pad(s: &str, width: usize) -> String {
    let n = s.chars().count();
    if n >= width {
        s.to_string()
    } else {
        format!("{s}{}", " ".repeat(width - n))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_is_unicode_safe() {
        assert_eq!(truncate("hello", 10), "hello");
        assert_eq!(truncate("héllo wörld", 6), "héllo…");
        assert_eq!(truncate("日本語のテキスト", 4), "日本語…");
        assert_eq!(truncate("a\nb", 10), "a b");
        assert_eq!(truncate("abc", 0), "…");
    }

    #[test]
    fn control_characters_are_neutralized() {
        assert_eq!(clean_line("a\x1b]0;pwn\x07b\nc"), "a?]0;pwn?b c");
        assert_eq!(clean_text("a\x1b[2Jb\nc\td\r"), "a?[2Jb\nc\td?");
        assert_eq!(truncate("x\x1b[31my", 20), "x?[31my");
        assert_eq!(clean_line("ünï\u{85}"), "ünï?");
    }

    #[test]
    fn pad_counts_chars() {
        assert_eq!(pad("é", 3), "é  ");
        assert_eq!(pad("abc", 2), "abc");
    }
}

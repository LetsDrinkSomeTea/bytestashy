use super::{client, print_json};
use crate::cli::GetArgs;
use crate::error::{Error, Result};
use crate::files::{self, Overwrite};
use crate::models::{Fragment, Snippet};
use crate::ui::{self, Ctx};
use colored::Colorize;
use dialoguer::Confirm;
use serde_json::json;
use std::path::{Path, PathBuf};

pub fn run(ctx: &Ctx, args: &GetArgs) -> Result<()> {
    let snippet = client(ctx)?.get_snippet(args.id)?;
    let fragments = select_fragments(&snippet, args.file.as_deref())?;

    if ctx.json {
        return match &args.output {
            // stdout must stay a single JSON document
            Some(dir) => {
                let written = write_all(ctx, &fragments, dir, args.force, false)?;
                let written: Vec<String> =
                    written.iter().map(|p| p.display().to_string()).collect();
                print_json(&json!({ "snippet": &snippet, "written": written }))
            }
            None => print_json(&snippet),
        };
    }

    if args.output.is_none() && !args.print {
        if ctx.interactive {
            return interactive(ctx, &snippet, &fragments, args.force);
        }
        // Not a terminal: behave like --print so pipes just work.
        print_code(&fragments);
        return Ok(());
    }

    if let Some(dir) = &args.output {
        let written = write_all(ctx, &fragments, dir, args.force, false)?;
        report_written(ctx, &written, args.print);
    }
    if args.print {
        print_code(&fragments);
    }
    Ok(())
}

/// Tell the user which files were written (stdout, unless stdout carries code).
fn report_written(ctx: &Ctx, written: &[PathBuf], code_on_stdout: bool) {
    for path in written {
        let line = path.display().to_string();
        if code_on_stdout {
            ctx.info(line);
        } else if !ctx.quiet {
            ui::out(format!("{line}\n"));
        }
    }
}

/// Choose the fragments to work on (`-f NAME` selects the first file with that name).
fn select_fragments<'a>(snippet: &'a Snippet, name: Option<&str>) -> Result<Vec<&'a Fragment>> {
    let mut all: Vec<&Fragment> = snippet.fragments.iter().collect();
    all.sort_by_key(|f| f.position);
    let Some(name) = name else {
        return Ok(all);
    };
    if let Some(found) = all.iter().copied().find(|f| f.file_name == name) {
        return Ok(vec![found]);
    }
    let available: Vec<String> = all.iter().map(|f| ui::clean_line(&f.file_name)).collect();
    Err(Error::invalid(format!(
        "snippet {} has no file named {:?} (available: {})",
        snippet.id,
        ui::clean_line(name),
        available.join(", ")
    )))
}

/// Print code to stdout; several fragments get a `==> name <==` header.
fn print_code(fragments: &[&Fragment]) {
    let to_terminal = std::io::IsTerminal::is_terminal(&std::io::stdout());
    let multiple = fragments.len() > 1;
    let mut text = String::new();
    for f in fragments {
        if multiple {
            text.push_str(&format!("==> {} <==\n", ui::clean_line(&f.file_name)));
        }
        // Raw code only when piped; on a terminal, neutralize escape sequences.
        if to_terminal {
            text.push_str(&ui::clean_text(&f.code.replace("\r\n", "\n")));
        } else {
            text.push_str(&f.code);
        }
        if multiple && !f.code.ends_with('\n') {
            text.push('\n');
        }
    }
    ui::out(text);
}

/// Write fragments below `dir`; returns the paths written.
fn write_all(
    ctx: &Ctx,
    fragments: &[&Fragment],
    dir: &Path,
    force: bool,
    ask: bool,
) -> Result<Vec<PathBuf>> {
    // Detect name collisions before anything is written.
    files::unique_safe_names(fragments.iter().map(|f| f.file_name.as_str()))?;

    let mut written = Vec::new();
    let mut confirm = |p: &Path| -> Result<bool> {
        Ok(Confirm::new()
            .with_prompt(format!(
                "{} exists. Overwrite?",
                ui::clean_line(&p.display().to_string())
            ))
            .default(false)
            .interact()?)
    };
    for f in fragments {
        let mode = if force {
            Overwrite::Always
        } else if ask {
            Overwrite::Ask(&mut confirm)
        } else {
            Overwrite::Never
        };
        match files::write_fragment(dir, &f.file_name, &f.code, mode)? {
            Some(path) => written.push(path),
            None => ctx.info(format!("skipped {}", ui::clean_line(&f.file_name))),
        }
    }
    Ok(written)
}

fn interactive(ctx: &Ctx, snippet: &Snippet, fragments: &[&Fragment], force: bool) -> Result<()> {
    print_details(snippet);

    if fragments.is_empty() {
        return Ok(());
    }

    let show = Confirm::new()
        .with_prompt("Show code?".bold().to_string())
        .default(false)
        .interact()?;
    if show {
        if fragments.len() == 1 {
            print_code(fragments);
        } else {
            for f in fragments {
                let this = Confirm::new()
                    .with_prompt(format!(
                        "Show {}",
                        ui::clean_line(&f.file_name).bright_purple().bold()
                    ))
                    .default(true)
                    .interact()?;
                if this {
                    print_code(&[*f]);
                    ui::out("\n");
                }
            }
        }
    }

    let prompt = if fragments.len() > 1 {
        "Should the files be downloaded to the current directory?"
    } else {
        "Should the file be downloaded to the current directory?"
    };
    let download = Confirm::new()
        .with_prompt(prompt.bold().to_string())
        .default(true)
        .interact()?;
    if download {
        let written = write_all(ctx, fragments, Path::new("."), force, true)?;
        report_written(ctx, &written, false);
    }
    Ok(())
}

fn print_details(s: &Snippet) {
    let mut out = format!(
        "{} {}\n",
        ui::clean_line(&s.title).bright_purple().bold(),
        format!("(#{})", s.id).dimmed()
    );
    if !s.description.is_empty() {
        out.push_str(&format!("{}\n", ui::clean_text(&s.description)));
    }
    if !s.categories.is_empty() {
        let cats: Vec<String> = s.categories.iter().map(|c| ui::clean_line(c)).collect();
        out.push_str(&format!("{} {}\n", "Categories:".white(), cats.join(", ")));
    }
    let visibility = if s.is_public { "public" } else { "private" };
    out.push_str(&format!(
        "{} {}  {}\n",
        "Updated:".white(),
        ui::clean_line(&s.updated_at),
        visibility
    ));
    out.push_str(&format!("{}\n", "Files:".white()));
    for f in &s.fragments {
        out.push_str(&format!(
            "- {} {}\n",
            ui::clean_line(&f.file_name),
            format!("({})", ui::clean_line(&f.language)).dimmed()
        ));
    }
    ui::out(out);
}

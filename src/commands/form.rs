//! Snippet metadata handling and fragment assembly shared by create and update.

use crate::error::{Error, Result};
use crate::files::{self, InputFile};
use crate::lang;
use crate::models::FragmentInput;
use crate::ui::{self, Ctx};
use colored::Colorize;
use dialoguer::{Confirm, Input};
use std::path::PathBuf;

/// Metadata of a snippet.
#[derive(Debug, Clone, PartialEq)]
pub struct Meta {
    pub title: String,
    pub description: String,
    pub is_public: bool,
    pub categories: Vec<String>,
}

/// Values given on the command line (`None` = not given).
pub struct MetaFlags<'a> {
    pub title: Option<&'a str>,
    pub description: Option<&'a str>,
    pub is_public: Option<bool>,
    /// Empty means "not given".
    pub categories: &'a [String],
}

/// Trim categories and drop empty ones.
pub fn clean_categories<S: AsRef<str>>(raw: &[S]) -> Vec<String> {
    raw.iter()
        .map(|c| c.as_ref().trim())
        .filter(|c| !c.is_empty())
        .map(str::to_string)
        .collect()
}

/// Resolve metadata: flags first, then (if allowed) interactive prompts
/// pre-filled with `current`, then defaults. Without a current value the
/// title is mandatory.
pub fn resolve_meta(
    ctx: &Ctx,
    yes: bool,
    flags: MetaFlags,
    current: Option<&Meta>,
) -> Result<Meta> {
    let prompt = ctx.interactive && !yes;

    let title = match (flags.title, current) {
        (Some(t), _) => t.trim().to_string(),
        (None, cur) if prompt => {
            let mut input = Input::<String>::new().with_prompt("Title".bold().to_string());
            if let Some(c) = cur {
                input = input.default(c.title.clone());
            }
            input.interact_text()?.trim().to_string()
        }
        (None, Some(c)) => c.title.clone(),
        (None, None) => {
            return Err(Error::invalid(
                "a title is required: pass --title (prompts are disabled)",
            ));
        }
    };
    if title.is_empty() {
        return Err(Error::invalid("the title must not be empty"));
    }

    let description = match flags.description {
        Some(d) => d.to_string(),
        None if prompt => Input::<String>::new()
            .with_prompt("Description (optional)".bold().to_string())
            .default(current.map(|c| c.description.clone()).unwrap_or_default())
            .allow_empty(true)
            .interact_text()?,
        None => current.map(|c| c.description.clone()).unwrap_or_default(),
    };

    let is_public = match flags.is_public {
        Some(p) => p,
        None if prompt => Confirm::new()
            .with_prompt(format!("Should the snippet be {}?", "public".bold()))
            .default(current.is_some_and(|c| c.is_public))
            .interact()?,
        None => current.is_some_and(|c| c.is_public),
    };

    let categories = if !flags.categories.is_empty() {
        clean_categories(flags.categories)
    } else if prompt {
        let raw: String = Input::new()
            .with_prompt(format!(
                "{} (comma-separated, e.g. \"cli,homelab\")",
                "Categories".bold()
            ))
            .default(current.map(|c| c.categories.join(",")).unwrap_or_default())
            .allow_empty(true)
            .interact_text()?;
        clean_categories(&raw.split(',').collect::<Vec<_>>())
    } else {
        current.map(|c| c.categories.clone()).unwrap_or_default()
    };

    Ok(Meta {
        title,
        description,
        is_public,
        categories,
    })
}

/// Read all input files (and stdin for `-`) into upload fragments.
///
/// With no `paths` and a piped stdin, stdin is used as the only file.
pub fn read_inputs(paths: &[PathBuf], stdin_name: Option<&str>) -> Result<Vec<FragmentInput>> {
    let stdin_marker = std::path::Path::new("-");
    let mut paths: Vec<PathBuf> = paths.to_vec();
    if paths.is_empty() {
        if ui::stdin_is_tty() {
            return Err(Error::invalid(
                "provide at least one file, or pipe data on stdin",
            ));
        }
        paths.push(stdin_marker.to_path_buf());
    }
    if paths.iter().filter(|p| p.as_path() == stdin_marker).count() > 1 {
        return Err(Error::invalid("stdin (`-`) can only be used once"));
    }

    let mut inputs: Vec<InputFile> = Vec::new();
    for p in &paths {
        if p.as_path() == stdin_marker {
            let name = stdin_name.unwrap_or(files::DEFAULT_STDIN_NAME);
            inputs.push(files::read_from(&mut std::io::stdin().lock(), name)?);
        } else {
            inputs.push(files::read_input_file(p)?);
        }
    }
    Ok(to_fragments(inputs))
}

/// Attach languages and positions.
pub fn to_fragments(inputs: Vec<InputFile>) -> Vec<FragmentInput> {
    inputs
        .into_iter()
        .enumerate()
        .map(|(position, f)| FragmentInput {
            language: lang::detect(&f.file_name).to_string(),
            file_name: f.file_name,
            code: f.code,
            position,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(interactive: bool) -> Ctx {
        Ctx {
            url: None,
            json: false,
            quiet: false,
            interactive,
        }
    }

    #[test]
    fn categories_are_cleaned() {
        assert_eq!(clean_categories(&[" a ", "", "b"]), ["a", "b"]);
    }

    #[test]
    fn non_interactive_requires_title() {
        let flags = MetaFlags {
            title: None,
            description: None,
            is_public: None,
            categories: &[],
        };
        let err = resolve_meta(&ctx(false), false, flags, None).unwrap_err();
        assert_eq!(err.exit_code(), 2);
    }

    #[test]
    fn update_keeps_current_values() {
        let cur = Meta {
            title: "T".into(),
            description: "D".into(),
            is_public: true,
            categories: vec!["x".into()],
        };
        let flags = MetaFlags {
            title: None,
            description: Some("new"),
            is_public: None,
            categories: &[],
        };
        let m = resolve_meta(&ctx(false), true, flags, Some(&cur)).unwrap();
        assert_eq!(m.title, "T");
        assert_eq!(m.description, "new");
        assert!(m.is_public);
        assert_eq!(m.categories, ["x"]);
    }

    #[test]
    fn fragments_get_language_and_position() {
        let f = to_fragments(vec![
            InputFile {
                file_name: "a.rs".into(),
                code: "x".into(),
            },
            InputFile {
                file_name: "b.unknown".into(),
                code: "y".into(),
            },
        ]);
        assert_eq!(f[0].language, "rust");
        assert_eq!(f[1].language, "plaintext");
        assert_eq!(f[1].position, 1);
    }
}

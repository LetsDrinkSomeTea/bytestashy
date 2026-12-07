use super::{client, form, print_json};
use crate::cli::UpdateArgs;
use crate::error::Result;
use crate::models::SnippetInput;
use crate::ui::{self, Ctx};
use colored::Colorize;

pub fn run(ctx: &Ctx, args: &UpdateArgs) -> Result<()> {
    // Read new files first so bad input fails before any request.
    let new_fragments = if args.files.is_empty() {
        None
    } else {
        Some(form::read_inputs(&args.files, args.name.as_deref())?)
    };
    let client = client(ctx)?;
    let current = client.get_snippet(args.id)?;

    let current_meta = form::Meta {
        title: current.title.clone(),
        description: current.description.clone(),
        is_public: current.is_public,
        categories: current.categories.clone(),
    };
    let is_public = match (args.public, args.private) {
        (true, _) => Some(true),
        (_, true) => Some(false),
        _ => None,
    };
    let meta = form::resolve_meta(
        ctx,
        args.yes,
        form::MetaFlags {
            title: args.title.as_deref(),
            description: args.description.as_deref(),
            is_public,
            categories: &args.category,
        },
        Some(&current_meta),
    )?;

    let fragments = match new_fragments {
        Some(f) => f,
        None => {
            let mut existing = current.fragments.clone();
            existing.sort_by_key(|f| f.position);
            existing
                .iter()
                .enumerate()
                .map(|(i, f)| f.to_input(i))
                .collect()
        }
    };

    let updated = client.update_snippet(
        args.id,
        &SnippetInput {
            title: meta.title,
            description: meta.description,
            is_public: meta.is_public,
            categories: meta.categories,
            fragments,
        },
    )?;

    if ctx.json {
        print_json(&updated)
    } else {
        ui::out(format!(
            "{}\n",
            client.snippet_url(updated.id).bright_purple().underline()
        ));
        Ok(())
    }
}

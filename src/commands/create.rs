use super::{client, form, print_json};
use crate::cli::CreateArgs;
use crate::error::Result;
use crate::models::SnippetInput;
use crate::ui::{self, Ctx};
use colored::Colorize;

pub fn run(ctx: &Ctx, args: &CreateArgs) -> Result<()> {
    // Read and validate input before talking to the server.
    let fragments = form::read_inputs(&args.files, args.name.as_deref())?;
    let client = client(ctx)?;

    let meta = form::resolve_meta(
        ctx,
        args.yes,
        form::MetaFlags {
            title: args.title.as_deref(),
            description: args.description.as_deref(),
            is_public: args.public.then_some(true),
            categories: &args.category,
        },
        None,
    )?;

    let snippet = client.create_snippet(&SnippetInput {
        title: meta.title,
        description: meta.description,
        is_public: meta.is_public,
        categories: meta.categories,
        fragments,
    })?;

    if ctx.json {
        print_json(&snippet)
    } else {
        ui::out(format!(
            "{}\n",
            client.snippet_url(snippet.id).bright_purple().underline()
        ));
        Ok(())
    }
}

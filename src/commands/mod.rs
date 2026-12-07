mod auth;
mod create;
mod delete;
mod form;
mod get;
mod list;
mod update;

use crate::api::Client;
use crate::cli::{Cli, Command};
use crate::config;
use crate::error::{Error, Result};
use crate::ui::{self, Ctx};
use clap::CommandFactory;
use serde::Serialize;

/// Execute the parsed command line.
pub fn run(cli: Cli) -> Result<()> {
    let ctx = Ctx {
        url: cli.url,
        json: cli.json,
        quiet: cli.quiet,
        interactive: ui::is_interactive(),
    };
    match cli.command {
        Command::Login(args) => auth::login(&ctx, &args),
        Command::Logout => auth::logout(&ctx),
        Command::Create(args) => create::run(&ctx, &args),
        Command::Get(args) => get::run(&ctx, &args),
        Command::Update(args) => update::run(&ctx, &args),
        Command::Delete(args) => delete::delete(&ctx, &args),
        Command::List(args) => list::list(&ctx, &args),
        Command::Search(args) => list::search(&ctx, &args),
        Command::Pin(args) => delete::pin(&ctx, &args),
        Command::Favorite(args) => delete::favorite(&ctx, &args),
        Command::Restore(args) => delete::restore(&ctx, &args),
        Command::Completions { shell } => {
            let mut cmd = Cli::command();
            clap_complete::generate(shell, &mut cmd, "bytestashy", &mut std::io::stdout());
            Ok(())
        }
    }
}

/// Build an API client from the resolved credentials.
fn client(ctx: &Ctx) -> Result<Client> {
    let creds = config::load_credentials(ctx.url.as_deref())?;
    Client::new(&creds.url, Some(&creds.api_key))
}

/// Print a value as pretty JSON on stdout.
fn print_json<T: Serialize>(value: &T) -> Result<()> {
    let text = serde_json::to_string_pretty(value)
        .map_err(|e| Error::config(format!("cannot serialize output: {e}")))?;
    ui::out(format!("{text}\n"));
    Ok(())
}

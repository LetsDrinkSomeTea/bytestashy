//! Commands that change the state of one snippet: delete, pin, favorite, restore.

use super::{client, print_json};
use crate::cli::{DeleteArgs, FlagArgs, IdArgs};
use crate::error::{Error, Result};
use crate::ui::Ctx;
use colored::Colorize;
use dialoguer::Confirm;
use serde_json::json;

pub fn delete(ctx: &Ctx, args: &DeleteArgs) -> Result<()> {
    if !args.force && !ctx.interactive {
        return Err(Error::invalid(
            "refusing to delete without confirmation: pass --force when not running in a terminal",
        ));
    }
    let client = client(ctx)?;

    if !args.force {
        let snippet = client.get_snippet(args.id)?;
        let action = if args.recycle {
            "recycle"
        } else {
            "permanently delete"
        };
        let confirmed = Confirm::new()
            .with_prompt(format!(
                "Really {action} snippet {} [{}]?",
                crate::ui::clean_line(&snippet.title).bright_purple().bold(),
                args.id
            ))
            .default(false)
            .interact()?;
        if !confirmed {
            ctx.info("Cancelled");
            return Ok(());
        }
    }

    if args.recycle {
        client.recycle_snippet(args.id)?;
    } else {
        client.delete_snippet(args.id)?;
    }

    if ctx.json {
        let key = if args.recycle { "recycled" } else { "deleted" };
        print_json(&json!({ "id": args.id, key: true }))
    } else {
        let what = if args.recycle {
            "moved to the recycle bin"
        } else {
            "deleted"
        };
        ctx.info(format!("Snippet {} {what}", args.id));
        Ok(())
    }
}

pub fn pin(ctx: &Ctx, args: &FlagArgs) -> Result<()> {
    let pinned = !args.off;
    client(ctx)?.set_pinned(args.id, pinned)?;
    report(
        ctx,
        args.id,
        "is_pinned",
        pinned,
        if pinned { "pinned" } else { "unpinned" },
    )
}

pub fn favorite(ctx: &Ctx, args: &FlagArgs) -> Result<()> {
    let favorite = !args.off;
    client(ctx)?.set_favorite(args.id, favorite)?;
    report(
        ctx,
        args.id,
        "is_favorite",
        favorite,
        if favorite {
            "marked as favorite"
        } else {
            "removed from favorites"
        },
    )
}

pub fn restore(ctx: &Ctx, args: &IdArgs) -> Result<()> {
    client(ctx)?.restore_snippet(args.id)?;
    report(ctx, args.id, "restored", true, "restored")
}

fn report(ctx: &Ctx, id: u64, key: &str, value: bool, message: &str) -> Result<()> {
    if ctx.json {
        print_json(&json!({ "id": id, key: value }))
    } else {
        ctx.info(format!("Snippet {id} {message}"));
        Ok(())
    }
}

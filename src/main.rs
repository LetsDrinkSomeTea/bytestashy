mod api;
mod cli;
mod commands;
mod config;
mod error;
mod files;
mod lang;
mod models;
mod ui;

use clap::Parser;
use colored::Colorize;

fn main() {
    let cli = cli::Cli::parse();
    ui::setup_colors(cli.no_color);

    if let Err(e) = commands::run(cli) {
        eprintln!("{} {e}", "error:".red().bold());
        std::process::exit(e.exit_code());
    }
}

use crate::models::SortOrder;
use clap::{Args, Parser, Subcommand, ValueEnum};
use clap_complete::Shell;
use std::path::PathBuf;

/// Command-line client for ByteStash snippet servers.
#[derive(Parser, Debug)]
#[command(
    name = "bytestashy",
    version,
    about = "CLI to push snippets to ByteStash",
    after_help = "Environment:\n  BYTESTASH_URL      server URL (overridden by --url)\n  BYTESTASH_API_KEY  API key (never passed as an argument)\n  BYTESTASH_CONFIG   path of the config file (default: OS config directory)\n  NO_COLOR           disable colored output\n\nExit codes: 0 ok, 1 general error, 2 invalid input, 3 API error, 4 authentication missing/invalid"
)]
pub struct Cli {
    /// ByteStash server URL (default: $BYTESTASH_URL, then the saved config)
    #[arg(long, global = true, value_name = "URL")]
    pub url: Option<String>,

    /// Machine-readable JSON output
    #[arg(long, global = true)]
    pub json: bool,

    /// Disable colored output (also honors NO_COLOR)
    #[arg(long, global = true)]
    pub no_color: bool,

    /// Suppress informational messages
    #[arg(short, long, global = true)]
    pub quiet: bool,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// Authenticate and save credentials
    #[command(
        long_about = "Authenticate against a ByteStash server and save the API key.\n\nWithout --api-key-stdin you are asked whether to log in with username and password (a new API key is created) or to enter an existing API key (e.g. for OIDC accounts). The key is verified before it is saved. By default it is stored in the system keyring; use --store plaintext where no keyring is available (e.g. over SSH), or set BYTESTASH_API_KEY instead."
    )]
    Login(LoginArgs),

    /// Remove the saved API key
    Logout,

    /// Create a snippet from files or stdin
    Create(CreateArgs),

    /// Show a snippet or download its files
    Get(GetArgs),

    /// Update a snippet
    Update(UpdateArgs),

    /// Delete a snippet (or move it to the recycle bin)
    Delete(DeleteArgs),

    /// List snippets
    List(ListArgs),

    /// Search snippets (same as `list --search`)
    Search(SearchArgs),

    /// Pin a snippet
    Pin(FlagArgs),

    /// Mark a snippet as favorite
    Favorite(FlagArgs),

    /// Restore a snippet from the recycle bin
    Restore(IdArgs),

    /// Print a shell completion script to stdout
    Completions {
        /// Target shell
        shell: Shell,
    },
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, ValueEnum)]
pub enum StoreKind {
    /// System keyring (default)
    Keyring,
    /// Config file (mode 0600)
    Plaintext,
}

#[derive(Args, Debug)]
pub struct LoginArgs {
    /// URL of the ByteStash server (may include a base path)
    #[arg(value_name = "URL")]
    pub server_url: String,

    /// Read an existing API key from stdin instead of prompting
    #[arg(long)]
    pub api_key_stdin: bool,

    /// Where to store the API key
    #[arg(long, value_enum, default_value = "keyring")]
    pub store: StoreKind,

    /// Name of the API key created on the server (username/password login)
    #[arg(long, value_name = "NAME", default_value = "bytestashy")]
    pub key_name: String,
}

#[derive(Args, Debug)]
pub struct IdArgs {
    /// Snippet ID
    pub id: u64,
}

#[derive(Args, Debug)]
pub struct FlagArgs {
    /// Snippet ID
    pub id: u64,
    /// Remove the flag instead of setting it
    #[arg(long)]
    pub off: bool,
}

#[derive(Args, Debug)]
pub struct CreateArgs {
    /// Files to upload; `-` reads stdin (default when stdin is piped)
    #[arg(value_name = "FILES")]
    pub files: Vec<PathBuf>,

    /// Snippet title
    #[arg(short, long)]
    pub title: Option<String>,

    /// Snippet description
    #[arg(short, long)]
    pub description: Option<String>,

    /// Make the snippet public
    #[arg(long)]
    pub public: bool,

    /// Category (repeat or comma-separate)
    #[arg(short, long, value_delimiter = ',', value_name = "CATEGORY")]
    pub category: Vec<String>,

    /// File name for data read from stdin
    #[arg(long, value_name = "NAME")]
    pub name: Option<String>,

    /// Do not prompt; use defaults for missing metadata
    #[arg(short = 'y', long)]
    pub yes: bool,
}

#[derive(Args, Debug)]
pub struct GetArgs {
    /// Snippet ID
    pub id: u64,

    /// Write the files into DIR without asking
    #[arg(short, long, value_name = "DIR")]
    pub output: Option<PathBuf>,

    /// Print the code to stdout
    #[arg(long)]
    pub print: bool,

    /// Only this file of the snippet
    #[arg(short, long, value_name = "NAME")]
    pub file: Option<String>,

    /// Overwrite existing files
    #[arg(long)]
    pub force: bool,
}

#[derive(Args, Debug)]
pub struct UpdateArgs {
    /// Snippet ID
    pub id: u64,

    /// Replacement files (default: keep the existing files); `-` reads stdin
    #[arg(value_name = "FILES")]
    pub files: Vec<PathBuf>,

    /// New title
    #[arg(short, long)]
    pub title: Option<String>,

    /// New description
    #[arg(short, long)]
    pub description: Option<String>,

    /// Make the snippet public
    #[arg(long, conflicts_with = "private")]
    pub public: bool,

    /// Make the snippet private
    #[arg(long)]
    pub private: bool,

    /// Replace the categories (repeat or comma-separate)
    #[arg(short, long, value_delimiter = ',', value_name = "CATEGORY")]
    pub category: Vec<String>,

    /// File name for data read from stdin
    #[arg(long, value_name = "NAME")]
    pub name: Option<String>,

    /// Do not prompt; keep current values for everything not given
    #[arg(short = 'y', long)]
    pub yes: bool,
}

#[derive(Args, Debug)]
pub struct DeleteArgs {
    /// Snippet ID
    pub id: u64,

    /// Do not ask for confirmation
    #[arg(short, long)]
    pub force: bool,

    /// Move to the recycle bin instead of deleting permanently
    #[arg(long)]
    pub recycle: bool,
}

/// Filters and paging shared by `list` and `search`.
#[derive(Args, Debug)]
pub struct ListOpts {
    /// Snippets per page (max 100)
    #[arg(short = 'n', long, default_value_t = 20, value_parser = clap::value_parser!(u32).range(1..=100))]
    pub limit: u32,

    /// Page number, starting at 1
    #[arg(short, long, default_value_t = 1, value_parser = clap::value_parser!(u64).range(1..), conflicts_with = "all")]
    pub page: u64,

    /// Fetch all pages
    #[arg(short, long)]
    pub all: bool,

    /// Also search inside the code
    #[arg(long)]
    pub search_code: bool,

    /// Sort order
    #[arg(long, value_enum)]
    pub sort: Option<SortOrder>,

    /// Only snippets with all of these categories (repeat or comma-separate)
    #[arg(short, long, value_delimiter = ',', value_name = "CATEGORY")]
    pub category: Vec<String>,

    /// Only snippets containing this language
    #[arg(short, long)]
    pub language: Option<String>,

    /// Only favorites
    #[arg(long)]
    pub favorites: bool,

    /// Only pinned snippets
    #[arg(long)]
    pub pinned: bool,

    /// Only snippets in the recycle bin
    #[arg(long)]
    pub recycled: bool,
}

#[derive(Args, Debug)]
pub struct ListArgs {
    /// Search term
    #[arg(short, long, value_name = "QUERY")]
    pub search: Option<String>,

    #[command(flatten)]
    pub opts: ListOpts,
}

#[derive(Args, Debug)]
pub struct SearchArgs {
    /// Search term
    pub query: String,

    #[command(flatten)]
    pub opts: ListOpts,
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn categories_split_on_commas_and_repeat() {
        let cli =
            Cli::try_parse_from(["bytestashy", "create", "-c", "a,b", "-c", "c", "f.rs"]).unwrap();
        let Command::Create(args) = cli.command else {
            panic!("not create")
        };
        assert_eq!(args.category, ["a", "b", "c"]);
    }

    #[test]
    fn page_and_all_conflict() {
        assert!(Cli::try_parse_from(["bytestashy", "list", "-a", "-p", "2"]).is_err());
        assert!(Cli::try_parse_from(["bytestashy", "list", "-p", "0"]).is_err());
        assert!(Cli::try_parse_from(["bytestashy", "list", "-n", "101"]).is_err());
    }

    #[test]
    fn global_flags_after_subcommand() {
        let cli = Cli::try_parse_from(["bytestashy", "list", "--json", "--url", "http://x", "-q"])
            .unwrap();
        assert!(cli.json && cli.quiet);
        assert_eq!(cli.url.as_deref(), Some("http://x"));
    }
}

# bytestashy

`bytestashy` is a command-line client for [ByteStash](https://github.com/jordan-dalby/ByteStash).
It stores files (or stdin) as snippets and lets you list, search, fetch, update and delete them
without opening a browser. It works interactively and in scripts.

> **Requires a current ByteStash server** (API under `/api/snippets`). Servers that still only
> serve the old `/api/v1` API are no longer supported; use bytestashy 0.3.x for those.

## Installation

```bash
cargo install bytestashy
```

Pre-built binaries for Linux, macOS and Windows are attached to each
[GitHub release](https://github.com/LetsDrinkSomeTea/bytestashy/releases).
Building from source needs Rust 1.85 or newer; on Linux also `libdbus-1-dev` and `pkg-config`
(for the system keyring):

```bash
cargo build --release
```

## Authentication

```bash
bytestashy login https://bytestash.example.com
```

You can either log in with username and password (an API key named `bytestashy` is created for
you, change it with `--key-name`) or paste an existing API key. The latter also works for
OIDC/SSO accounts: create a key in the ByteStash web UI and paste it.

The key is checked against the server and then stored in the **system keyring**. If no keyring is
available (SSH sessions, containers, headless servers), choose one of:

```bash
# store the key in the config file (mode 0600)
bytestashy login https://bytestash.example.com --store plaintext

# or provide everything via environment variables, nothing is stored
export BYTESTASH_URL=https://bytestash.example.com
export BYTESTASH_API_KEY=...          # e.g. from your secret manager
```

Keys are never accepted as command-line arguments (they would end up in your shell history).
To pipe a key in, use `--api-key-stdin`:

```bash
pass show bytestash | bytestashy login https://bytestash.example.com --api-key-stdin
```

Resolution order: `--url` → `$BYTESTASH_URL` → config file for the URL, and
`$BYTESTASH_API_KEY` → config file → keyring for the key. A stored key is only sent to the server
it was saved for. `bytestashy logout` removes the stored key.

The config lives in the OS config directory, e.g. `$XDG_CONFIG_HOME/bytestashy/config.json` on Linux;
`$BYTESTASH_CONFIG` overrides the path.
Servers behind a sub-path (`BASE_PATH`) work: `bytestashy login https://host/bytestash`.

## Usage

```bash
# create – prompts for missing metadata when run in a terminal
bytestashy create main.rs lib.rs
bytestashy create deploy.sh -t "Deploy script" -c ops,homelab --public -y
kubectl get pods -o yaml | bytestashy create --name pods.yaml -t "Pods" -y

# list / search (server-side pagination and filters)
bytestashy list                       # first 20
bytestashy list -n 50 -p 2
bytestashy list --all --sort alpha-asc
bytestashy list -c homelab -l python --pinned
bytestashy search docker --search-code

# get
bytestashy get 42                     # show details, ask whether to print/download
bytestashy get 42 --print             # code to stdout (single file: raw content)
bytestashy get 42 --print -f setup.sh | bash
bytestashy get 42 -o ./snippet        # write files into ./snippet (no overwrite without --force)

# update – without files, the existing files are kept
bytestashy update 42 -t "New title" -y
bytestashy update 42 main.rs          # replace the files
bytestashy update 42 -c "" -y         # clear categories

# organise
bytestashy pin 42          # --off to unpin
bytestashy favorite 42     # --off to remove
bytestashy delete 42 --recycle        # move to recycle bin
bytestashy restore 42
bytestashy delete 42 -f               # delete permanently, no confirmation
```

The language of each file is derived from its extension. File names received from the server are
reduced to their base name before writing, so a snippet cannot write outside the target directory.

### Scripting

- Without a terminal, bytestashy never prompts: missing required input is an error.
- `--json` prints machine-readable output for `list`, `search`, `get`, `create` and `update`.
- `-q/--quiet` suppresses informational messages; results go to stdout, messages to stderr.
- `--no-color` or `NO_COLOR=1` disables colors.
- `get --print` writes code byte-for-byte when piped; on a terminal, control/escape characters are
  shown as `?` so a snippet cannot manipulate your terminal.

Exit codes: `0` ok, `1` general error, `2` invalid input, `3` API error (including not found),
`4` authentication missing or invalid.

### Shell completions

```bash
bytestashy completions bash > ~/.local/share/bash-completion/completions/bytestashy
bytestashy completions zsh  > ~/.zsh/completions/_bytestashy
bytestashy completions fish > ~/.config/fish/completions/bytestashy.fish
```

`powershell` and `elvish` are supported as well.

## Upgrading from 0.3.x

- Re-run `bytestashy login` once; keys stored by 0.3.x are not picked up.
- `--shell <SHELL>` became `bytestashy completions <SHELL>`.
- `login <URL> <KEY>` is gone; use the interactive prompt or `--api-key-stdin`.
- `list -n` is now the server-side page size; `search` accepts the same filters as `list`.

## License

GPLv3, see [LICENSE](LICENSE).

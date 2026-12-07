use super::print_json;
use crate::api::Client;
use crate::cli::{LoginArgs, StoreKind};
use crate::config::{
    self, FileConfig, KeyStorage, SecretStore, SystemKeyring, config_path, load_file,
    normalize_url, save_file,
};
use crate::error::{Error, Result};
use crate::ui::Ctx;
use dialoguer::{Input, Password, Select};
use serde_json::json;
use std::io::Read;

pub fn login(ctx: &Ctx, args: &LoginArgs) -> Result<()> {
    let url = normalize_url(&args.server_url)?;

    let api_key = if args.api_key_stdin {
        read_key_from_stdin()?
    } else {
        prompt_for_key(ctx, &url, &args.key_name)?
    };

    // Verify before anything is stored.
    Client::new(&url, Some(&api_key))?.verify()?;

    let path = config_path()?;
    match args.store {
        StoreKind::Keyring => {
            SystemKeyring.set(&url, &api_key).map_err(|e| {
                Error::config(format!(
                    "could not store the API key in the system keyring ({e}); \
                     re-run with `--store plaintext` to save it in the config file, \
                     or set {} instead",
                    config::ENV_API_KEY
                ))
            })?;
            save_file(
                &path,
                &FileConfig {
                    url: Some(url.clone()),
                    key_storage: KeyStorage::Keyring,
                    api_key: None,
                    legacy: false,
                },
            )?;
        }
        StoreKind::Plaintext => {
            save_file(
                &path,
                &FileConfig {
                    url: Some(url.clone()),
                    key_storage: KeyStorage::File,
                    api_key: Some(api_key),
                    legacy: false,
                },
            )?;
            // Drop a stale keyring entry, if any; the keyring may not exist here.
            let _ = SystemKeyring.delete(&url);
            ctx.warn(format!(
                "API key stored in plain text in {} (mode 0600)",
                path.display()
            ));
        }
    }

    if ctx.json {
        print_json(&json!({ "url": url, "stored": match args.store {
            StoreKind::Keyring => "keyring",
            StoreKind::Plaintext => "plaintext",
        } }))
    } else {
        ctx.info(format!("Logged in to {url}"));
        Ok(())
    }
}

fn read_key_from_stdin() -> Result<String> {
    let mut buf = String::new();
    std::io::stdin()
        .lock()
        .take(4096)
        .read_to_string(&mut buf)
        .map_err(|e| Error::io("<stdin>", e))?;
    let key = buf.trim().to_string();
    if key.is_empty() {
        return Err(Error::invalid("no API key received on stdin"));
    }
    Ok(key)
}

/// Ask how to authenticate and return an API key.
fn prompt_for_key(ctx: &Ctx, url: &str, key_name: &str) -> Result<String> {
    if !ctx.interactive {
        return Err(Error::invalid(
            "login needs a terminal; pipe the key instead: `bytestashy login <URL> --api-key-stdin`",
        ));
    }
    let choice = Select::new()
        .with_prompt("How do you want to authenticate?")
        .items(&[
            "Username and password (creates a new API key)",
            "Enter an existing API key (e.g. for OIDC accounts)",
        ])
        .default(0)
        .interact()?;

    if choice == 1 {
        let key = Password::new().with_prompt("API key").interact()?;
        let key = key.trim().to_string();
        if key.is_empty() {
            return Err(Error::invalid("the API key must not be empty"));
        }
        return Ok(key);
    }

    let username: String = Input::new().with_prompt("Username").interact_text()?;
    let password = Password::new().with_prompt("Password").interact()?;
    let client = Client::new(url, None)?;
    let jwt = client.login(&username, &password)?;
    let key = client.create_api_key(&jwt, key_name)?;
    ctx.info(format!("Created API key {key_name:?} on the server"));
    Ok(key)
}

pub fn logout(ctx: &Ctx) -> Result<()> {
    let path = config_path()?;
    let mut file = load_file(&path)?;
    let url = match config::resolve_url(ctx.url.as_deref(), &config::process_env, file.as_ref()) {
        Ok(u) => u,
        Err(_) => {
            ctx.info("Not logged in");
            return Ok(());
        }
    };

    let mut removed = false;
    let same_server = |f: &FileConfig| {
        f.url
            .as_deref()
            .and_then(|u| normalize_url(u).ok())
            .is_some_and(|u| u == url)
    };
    let key_in_file = file
        .as_ref()
        .is_some_and(|f| same_server(f) && f.api_key.is_some());
    // Only complain about the keyring if a key could actually be stored there.
    let keyring_expected = file
        .as_ref()
        .is_some_and(|f| same_server(f) && f.key_storage == KeyStorage::Keyring);

    if !key_in_file {
        match SystemKeyring.delete(&url) {
            Ok(r) => removed |= r,
            Err(e) if keyring_expected => {
                ctx.warn(format!("could not remove the key from the keyring: {e}"));
            }
            Err(_) => {}
        }
    }

    if key_in_file && let Some(f) = file.as_mut() {
        f.api_key = None;
        f.key_storage = KeyStorage::Keyring;
        save_file(&path, f)?;
        removed = true;
    }

    if ctx.json {
        print_json(&json!({ "url": url, "removed": removed }))
    } else if removed {
        ctx.info(format!("Logged out of {url}"));
        Ok(())
    } else {
        ctx.info(format!("No saved credentials for {url}"));
        Ok(())
    }
}

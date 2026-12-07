//! Resolution and storage of the server URL and API key.
//!
//! Order (highest priority first): `--url` / `BYTESTASH_URL`, `BYTESTASH_API_KEY`,
//! the `api_key` stored in the config file, the system keyring.

use crate::error::{Error, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const ENV_URL: &str = "BYTESTASH_URL";
pub const ENV_API_KEY: &str = "BYTESTASH_API_KEY";
const KEYRING_SERVICE: &str = "bytestashy";

/// Where the API key of a logged-in server is stored.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum KeyStorage {
    #[default]
    Keyring,
    File,
}

/// Contents of `config.json`.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct FileConfig {
    #[serde(default, alias = "api_url", skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default)]
    pub key_storage: KeyStorage,
    /// Only present when `key_storage` is `file`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// Set when read from a pre-0.4 file (`api_url` without `key_storage`).
    #[serde(skip)]
    pub legacy: bool,
}

/// Fully resolved connection settings.
#[derive(Clone)]
pub struct Credentials {
    pub url: String,
    pub api_key: String,
}

// Manual Debug so the key can never end up in a log or panic message.
impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credentials")
            .field("url", &self.url)
            .field("api_key", &"<redacted>")
            .finish()
    }
}

/// Source of environment variables (injectable for tests).
pub type EnvSource<'a> = &'a dyn Fn(&str) -> Option<String>;

/// The real process environment.
pub fn process_env(key: &str) -> Option<String> {
    std::env::var(key).ok()
}

fn non_empty(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// Secret storage backend (system keyring; faked in tests).
pub trait SecretStore {
    fn get(&self, user: &str) -> Result<Option<String>>;
    fn set(&self, user: &str, secret: &str) -> Result<()>;
    /// Returns whether an entry was removed.
    fn delete(&self, user: &str) -> Result<bool>;
}

/// The operating system keyring (service `bytestashy`, user = server URL).
pub struct SystemKeyring;

fn keyring_err(e: keyring::Error) -> Error {
    Error::config(format!("keyring unavailable: {e}"))
}

impl SecretStore for SystemKeyring {
    fn get(&self, user: &str) -> Result<Option<String>> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, user).map_err(keyring_err)?;
        match entry.get_password() {
            Ok(p) => Ok(Some(p)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(keyring_err(e)),
        }
    }

    fn set(&self, user: &str, secret: &str) -> Result<()> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, user).map_err(keyring_err)?;
        entry.set_password(secret).map_err(keyring_err)
    }

    fn delete(&self, user: &str) -> Result<bool> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, user).map_err(keyring_err)?;
        match entry.delete_credential() {
            Ok(()) => Ok(true),
            Err(keyring::Error::NoEntry) => Ok(false),
            Err(e) => Err(keyring_err(e)),
        }
    }
}

/// Validate a server URL and bring it into canonical form (no trailing slash,
/// no query or fragment; a base path such as `/bytestash` is kept).
pub fn normalize_url(raw: &str) -> Result<String> {
    let mut url = url::Url::parse(raw.trim())
        .map_err(|e| Error::invalid(format!("invalid URL {raw:?}: {e}")))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(Error::invalid("URL must use http or https scheme"));
    }
    if url.host().is_none() {
        return Err(Error::invalid("URL must have a valid host"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(Error::invalid("URL must not contain credentials"));
    }
    url.set_query(None);
    url.set_fragment(None);
    Ok(url.as_str().trim_end_matches('/').to_string())
}

/// Path of `config.json` (`$BYTESTASH_CONFIG` overrides the OS default).
pub fn config_path() -> Result<PathBuf> {
    if let Some(p) = std::env::var_os("BYTESTASH_CONFIG").filter(|p| !p.is_empty()) {
        return Ok(PathBuf::from(p));
    }
    ProjectDirs::from("", "", "bytestashy")
        .map(|d| d.config_dir().join("config.json"))
        .ok_or_else(|| Error::config("could not determine the configuration directory"))
}

/// Read the config file; `None` if it does not exist.
pub fn load_file(path: &Path) -> Result<Option<FileConfig>> {
    match fs::read_to_string(path) {
        Ok(s) => {
            let invalid = |e: serde_json::Error| {
                Error::config(format!("invalid config file {}: {e}", path.display()))
            };
            let value: serde_json::Value = serde_json::from_str(&s).map_err(invalid)?;
            let legacy = value.get("api_url").is_some() && value.get("key_storage").is_none();
            let mut cfg: FileConfig = serde_json::from_value(value).map_err(invalid)?;
            cfg.legacy = legacy;
            Ok(Some(cfg))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Error::io(path.display().to_string(), e)),
    }
}

/// Write the config file atomically; it is created with mode 0600 from the start.
pub fn save_file(path: &Path, cfg: &FileConfig) -> Result<()> {
    let shown = path.display().to_string();
    let dir = path
        .parent()
        .ok_or_else(|| Error::config(format!("invalid config path {shown}")))?;

    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder
        .create(dir)
        .map_err(|e| Error::io(dir.display().to_string(), e))?;

    let json = serde_json::to_string_pretty(cfg)
        .map_err(|e| Error::config(format!("cannot serialize config: {e}")))?;

    let tmp = dir.join(format!(".config.json.{}.tmp", std::process::id()));
    let _ = fs::remove_file(&tmp);
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let result = (|| -> std::io::Result<()> {
        let mut f = opts.open(&tmp)?;
        f.write_all(json.as_bytes())?;
        f.write_all(b"\n")?;
        f.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if let Err(e) = result {
        let _ = fs::remove_file(&tmp);
        return Err(Error::io(shown, e));
    }
    Ok(())
}

/// Determine the server URL: flag, then environment, then config file.
pub fn resolve_url(
    cli_url: Option<&str>,
    env: EnvSource,
    file: Option<&FileConfig>,
) -> Result<String> {
    let raw = non_empty(cli_url.map(str::to_string))
        .or_else(|| non_empty(env(ENV_URL)))
        .or_else(|| non_empty(file.and_then(|f| f.url.clone())))
        .ok_or_else(|| {
            Error::Unauthorized(format!(
                "no server configured: run `bytestashy login <URL>`, pass --url or set {ENV_URL}"
            ))
        })?;
    normalize_url(&raw)
}

/// Determine URL and API key.
pub fn resolve(
    cli_url: Option<&str>,
    env: EnvSource,
    file: Option<&FileConfig>,
    store: &dyn SecretStore,
) -> Result<Credentials> {
    let url = resolve_url(cli_url, env, file)?;

    if let Some(api_key) = non_empty(env(ENV_API_KEY)) {
        return Ok(Credentials { url, api_key });
    }

    // A key from the file is only ever sent to the server it was saved for.
    if let Some(f) = file {
        let same_server = f
            .url
            .as_deref()
            .and_then(|u| normalize_url(u).ok())
            .is_some_and(|u| u == url);
        if same_server && let Some(api_key) = non_empty(f.api_key.clone()) {
            return Ok(Credentials { url, api_key });
        }
    }

    let migration = if file.is_some_and(|f| f.legacy) {
        format!(
            "; bytestashy 0.4 stores keys differently, please run `bytestashy login {url}` once"
        )
    } else {
        String::new()
    };
    match store.get(&url) {
        Ok(Some(api_key)) if !api_key.trim().is_empty() => Ok(Credentials { url, api_key }),
        Ok(_) => Err(Error::Unauthorized(format!(
            "not logged in to {url}: run `bytestashy login {url}` or set {ENV_API_KEY}{migration}"
        ))),
        Err(e) => Err(Error::Unauthorized(format!(
            "no API key available ({e}); set {ENV_API_KEY} or log in with `bytestashy login {url} --store plaintext`{migration}"
        ))),
    }
}

/// Load the config file from its default location and resolve credentials.
pub fn load_credentials(cli_url: Option<&str>) -> Result<Credentials> {
    let file = load_file(&config_path()?)?;
    resolve(cli_url, &process_env, file.as_ref(), &SystemKeyring)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;

    #[derive(Default)]
    struct FakeStore {
        map: RefCell<HashMap<String, String>>,
        fail: bool,
    }

    impl SecretStore for FakeStore {
        fn get(&self, user: &str) -> Result<Option<String>> {
            if self.fail {
                return Err(Error::config("keyring unavailable: no secret service"));
            }
            Ok(self.map.borrow().get(user).cloned())
        }
        fn set(&self, user: &str, secret: &str) -> Result<()> {
            self.map.borrow_mut().insert(user.into(), secret.into());
            Ok(())
        }
        fn delete(&self, user: &str) -> Result<bool> {
            Ok(self.map.borrow_mut().remove(user).is_some())
        }
    }

    fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |k| map.get(k).cloned()
    }

    fn file_cfg(url: &str, key: Option<&str>) -> FileConfig {
        FileConfig {
            url: Some(url.into()),
            key_storage: if key.is_some() {
                KeyStorage::File
            } else {
                KeyStorage::Keyring
            },
            api_key: key.map(Into::into),
            legacy: false,
        }
    }

    #[test]
    fn env_beats_file_and_keyring() {
        let env = env_of(&[(ENV_URL, "https://env.example/"), (ENV_API_KEY, "envkey")]);
        let file = file_cfg("https://file.example", Some("filekey"));
        let store = FakeStore::default();
        store.set("https://env.example", "ringkey").unwrap();
        let c = resolve(None, &env, Some(&file), &store).unwrap();
        assert_eq!(c.url, "https://env.example");
        assert_eq!(c.api_key, "envkey");
    }

    #[test]
    fn flag_beats_env_for_url() {
        let env = env_of(&[(ENV_URL, "https://env.example"), (ENV_API_KEY, "k")]);
        let c = resolve(
            Some("https://flag.example"),
            &env,
            None,
            &FakeStore::default(),
        )
        .unwrap();
        assert_eq!(c.url, "https://flag.example");
    }

    #[test]
    fn file_beats_keyring() {
        let env = env_of(&[]);
        let file = file_cfg("https://h.example/bytestash/", Some("filekey"));
        let store = FakeStore::default();
        store.set("https://h.example/bytestash", "ringkey").unwrap();
        let c = resolve(None, &env, Some(&file), &store).unwrap();
        assert_eq!(c.url, "https://h.example/bytestash");
        assert_eq!(c.api_key, "filekey");
    }

    #[test]
    fn file_key_is_not_sent_to_another_server() {
        let env = env_of(&[(ENV_URL, "https://other.example")]);
        let file = file_cfg("https://file.example", Some("filekey"));
        let err = resolve(None, &env, Some(&file), &FakeStore::default()).unwrap_err();
        assert!(matches!(err, Error::Unauthorized(_)));
        assert!(!err.to_string().contains("filekey"));
    }

    #[test]
    fn keyring_used_last_and_keyed_by_url() {
        let env = env_of(&[]);
        let file = file_cfg("https://h.example", None);
        let store = FakeStore::default();
        store.set("https://h.example", "ringkey").unwrap();
        assert_eq!(
            resolve(None, &env, Some(&file), &store).unwrap().api_key,
            "ringkey"
        );
    }

    #[test]
    fn missing_pieces_are_auth_errors() {
        let env = env_of(&[]);
        let store = FakeStore::default();
        assert!(matches!(
            resolve(None, &env, None, &store).unwrap_err(),
            Error::Unauthorized(_)
        ));
        let env = env_of(&[(ENV_URL, "https://h.example")]);
        assert!(matches!(
            resolve(None, &env, None, &store).unwrap_err(),
            Error::Unauthorized(_)
        ));
        let failing = FakeStore {
            fail: true,
            ..Default::default()
        };
        let err = resolve(None, &env, None, &failing).unwrap_err();
        assert!(err.to_string().contains(ENV_API_KEY));
    }

    #[test]
    fn env_key_works_when_keyring_is_broken() {
        let env = env_of(&[(ENV_URL, "https://h.example"), (ENV_API_KEY, " k \n")]);
        let failing = FakeStore {
            fail: true,
            ..Default::default()
        };
        assert_eq!(resolve(None, &env, None, &failing).unwrap().api_key, "k");
    }

    #[test]
    fn url_normalization() {
        assert_eq!(
            normalize_url("https://h.example/").unwrap(),
            "https://h.example"
        );
        assert_eq!(
            normalize_url("https://h.example/bytestash///").unwrap(),
            "https://h.example/bytestash"
        );
        assert_eq!(
            normalize_url("http://localhost:5000/?x=1#f").unwrap(),
            "http://localhost:5000"
        );
        assert!(normalize_url("ftp://h.example").is_err());
        assert!(normalize_url("h.example").is_err());
        assert!(normalize_url("https://u:p@h.example").is_err());
    }

    #[test]
    fn debug_hides_key() {
        let c = Credentials {
            url: "https://h".into(),
            api_key: "secret".into(),
        };
        assert!(!format!("{c:?}").contains("secret"));
    }

    #[test]
    fn config_file_roundtrip_and_mode() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("sub").join("config.json");
        assert!(load_file(&path).unwrap().is_none());
        let cfg = file_cfg("https://h.example", Some("k"));
        save_file(&path, &cfg).unwrap();
        assert_eq!(load_file(&path).unwrap().unwrap(), cfg);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(r#""key_storage": "file""#));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        // keyring mode never writes a key
        save_file(&path, &file_cfg("https://h.example", None)).unwrap();
        assert!(!fs::read_to_string(&path).unwrap().contains("api_key"));
    }

    #[test]
    fn old_config_format_is_readable() {
        let f: FileConfig = serde_json::from_str(r#"{"api_url":"https://old.example"}"#).unwrap();
        assert_eq!(f.url.as_deref(), Some("https://old.example"));
        assert_eq!(f.key_storage, KeyStorage::Keyring);
    }

    #[test]
    fn legacy_config_triggers_migration_hint() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("config.json");
        fs::write(&path, r#"{"api_url":"https://old.example"}"#).unwrap();
        let file = load_file(&path).unwrap().unwrap();
        assert!(file.legacy);
        let err = resolve(None, &env_of(&[]), Some(&file), &FakeStore::default()).unwrap_err();
        assert!(err.to_string().contains("stores keys differently"));
        assert!(
            err.to_string()
                .contains("bytestashy login https://old.example")
        );

        // a modern file has no such hint, and saving never writes the flag
        save_file(&path, &file_cfg("https://h.example", None)).unwrap();
        let modern = load_file(&path).unwrap().unwrap();
        assert!(!modern.legacy);
        let err = resolve(None, &env_of(&[]), Some(&modern), &FakeStore::default()).unwrap_err();
        assert!(!err.to_string().contains("differently"));
    }
}

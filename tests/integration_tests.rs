use assert_cmd::Command;
use assert_cmd::cargo::cargo_bin_cmd;
use mockito::{Matcher, Server, ServerGuard};
use predicates::prelude::*;
use serde_json::json;
use std::fs;
use tempfile::TempDir;

const KEY: &str = "test-secret-key-123";

/// Command with an isolated config dir and the server taken from the environment.
fn cmd(server: &ServerGuard, home: &TempDir) -> Command {
    let mut c = bare_cmd(home);
    c.env("BYTESTASH_URL", server.url())
        .env("BYTESTASH_API_KEY", KEY);
    c
}

/// Command without any credentials.
fn bare_cmd(home: &TempDir) -> Command {
    let mut c = cargo_bin_cmd!("bytestashy");
    c.env_remove("BYTESTASH_URL")
        .env_remove("BYTESTASH_API_KEY")
        .env("HOME", home.path())
        .env("XDG_CONFIG_HOME", home.path().join("config"))
        .env(
            "BYTESTASH_CONFIG",
            home.path().join("config/bytestashy/config.json"),
        )
        .env("NO_COLOR", "1")
        .write_stdin("");
    c
}

fn snippet_json(id: u64) -> serde_json::Value {
    json!({
        "id": id,
        "title": "Hello",
        "description": "desc",
        "updated_at": "2026-01-01T00:00:00Z",
        "is_public": 0,
        "is_pinned": 1,
        "is_favorite": false,
        "username": "me",
        "categories": ["a", "b"],
        "fragments": [
            {"id": 11, "file_name": "main.rs", "code": "fn main() {}\n", "language": "rust", "position": 0},
            {"id": 12, "file_name": "notes.md", "code": "# notes", "language": "markdown", "position": 1}
        ],
        "share_count": 0,
        "unknown_field": [1, 2, 3]
    })
}

#[test]
fn help_lists_commands() {
    let home = TempDir::new().unwrap();
    bare_cmd(&home)
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "CLI to push snippets to ByteStash",
        ))
        .stdout(predicate::str::contains("completions"))
        .stdout(predicate::str::contains("--json"));
}

#[test]
fn version_command() {
    let home = TempDir::new().unwrap();
    bare_cmd(&home)
        .arg("--version")
        .assert()
        .success()
        .stdout(predicate::str::contains("bytestashy 0.4.0"));
}

#[test]
fn completions_for_all_shells() {
    let home = TempDir::new().unwrap();
    for shell in ["bash", "zsh", "fish", "powershell", "elvish"] {
        bare_cmd(&home)
            .args(["completions", shell])
            .assert()
            .success()
            .stdout(predicate::str::contains("bytestashy"));
    }
}

#[test]
fn create_from_stdin_sends_json_body() {
    let mut server = Server::new();
    let m = server
        .mock("POST", "/api/snippets")
        .match_header("x-api-key", KEY)
        .match_header(
            "user-agent",
            concat!("bytestashy/", env!("CARGO_PKG_VERSION")),
        )
        .match_body(Matcher::Json(json!({
            "title": "My title",
            "description": "d",
            "is_public": true,
            "categories": ["x", "y"],
            "fragments": [
                {"file_name": "hello.py", "code": "print(1)\n", "language": "python", "position": 0}
            ]
        })))
        .with_status(201)
        .with_header("content-type", "application/json")
        .with_body(snippet_json(5).to_string())
        .create();

    let home = TempDir::new().unwrap();
    cmd(&server, &home)
        .args([
            "create", "-t", "My title", "-d", "d", "--public", "-c", "x,y", "--name", "hello.py",
        ])
        .write_stdin("print(1)\n")
        .assert()
        .success()
        .stdout(format!("{}/snippets/5\n", server.url()));
    m.assert();
}

#[test]
fn create_from_files_detects_language_and_default_stdin_name() {
    let mut server = Server::new();
    let m = server
        .mock("POST", "/api/snippets")
        .match_body(Matcher::Json(json!({
            "title": "T",
            "description": "",
            "is_public": false,
            "categories": [],
            "fragments": [
                {"file_name": "a.rs", "code": "fn a() {}", "language": "rust", "position": 0},
                {"file_name": "snippet.txt", "code": "from stdin", "language": "plaintext", "position": 1}
            ]
        })))
        .with_status(201)
        .with_body(snippet_json(9).to_string())
        .create();

    let home = TempDir::new().unwrap();
    let file = home.path().join("a.rs");
    fs::write(&file, "fn a() {}").unwrap();
    cmd(&server, &home)
        .args(["create", "-y", "-t", "T", "--json"])
        .arg(&file)
        .arg("-")
        .write_stdin("from stdin")
        .assert()
        .success()
        .stdout(predicate::str::contains("\"id\": 9"));
    m.assert();
}

#[test]
fn create_without_title_fails_without_tty() {
    let server = Server::new();
    let home = TempDir::new().unwrap();
    cmd(&server, &home)
        .arg("create")
        .write_stdin("data")
        .assert()
        .code(2)
        .stderr(predicate::str::contains("title is required"));
}

#[test]
fn create_rejects_missing_binary_and_empty_input() {
    let server = Server::new();
    let home = TempDir::new().unwrap();
    cmd(&server, &home)
        .args(["create", "-t", "x", "/nonexistent/file.txt"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("does not exist"));

    let bin = home.path().join("b.bin");
    fs::write(&bin, [0xffu8, 0xfe, 0x00, 0x80]).unwrap();
    cmd(&server, &home)
        .args(["create", "-t", "x"])
        .arg(&bin)
        .assert()
        .code(2)
        .stderr(predicate::str::contains("non-UTF-8"));

    cmd(&server, &home)
        .args(["create", "-t", "x"])
        .arg(home.path())
        .assert()
        .code(2)
        .stderr(predicate::str::contains("not a regular file"));
}

#[test]
fn list_sends_pagination_and_filter_parameters() {
    let mut server = Server::new();
    let m = server
        .mock("GET", "/api/snippets")
        .match_header("x-api-key", KEY)
        .match_query(Matcher::AllOf(vec![
            Matcher::UrlEncoded("limit".into(), "10".into()),
            Matcher::UrlEncoded("offset".into(), "20".into()),
            Matcher::UrlEncoded("search".into(), "foo bar".into()),
            Matcher::UrlEncoded("searchCode".into(), "true".into()),
            Matcher::UrlEncoded("category".into(), "a,b".into()),
            Matcher::UrlEncoded("language".into(), "rust".into()),
            Matcher::UrlEncoded("sort".into(), "alpha-asc".into()),
            Matcher::UrlEncoded("favorites".into(), "true".into()),
        ]))
        .with_status(200)
        .with_body(
            json!({
                "data": [snippet_json(3)],
                "pagination": {"total": 21, "offset": 20, "limit": 10, "hasMore": false}
            })
            .to_string(),
        )
        .create();

    let home = TempDir::new().unwrap();
    cmd(&server, &home)
        .args([
            "list",
            "-n",
            "10",
            "-p",
            "3",
            "-s",
            "foo bar",
            "--search-code",
            "-c",
            "a,b",
            "-l",
            "rust",
            "--sort",
            "alpha-asc",
            "--favorites",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("Hello"))
        .stdout(predicate::str::contains("a,b"))
        .stderr(predicate::str::contains("21-21 of 21").or(predicate::str::contains("of 21")));
    m.assert();
}

#[test]
fn list_defaults_to_20_and_search_is_an_alias() {
    let mut server = Server::new();
    let m = server
        .mock("GET", "/api/snippets")
        .match_query(Matcher::AllOf(vec![
            Matcher::UrlEncoded("limit".into(), "20".into()),
            Matcher::UrlEncoded("offset".into(), "0".into()),
            Matcher::UrlEncoded("search".into(), "needle".into()),
        ]))
        .with_body(
            json!({"data": [], "pagination": {"total": 0, "offset": 0, "limit": 20, "hasMore": false}})
                .to_string(),
        )
        .expect(1)
        .create();
    let home = TempDir::new().unwrap();
    cmd(&server, &home)
        .args(["search", "needle"])
        .assert()
        .success();
    m.assert();
}

#[test]
fn list_all_walks_every_page_and_json_is_machine_readable() {
    let mut server = Server::new();
    let p1 = server
        .mock("GET", "/api/snippets")
        .match_query(Matcher::AllOf(vec![
            Matcher::UrlEncoded("limit".into(), "100".into()),
            Matcher::UrlEncoded("offset".into(), "0".into()),
        ]))
        .with_body(
            json!({"data": [snippet_json(1), snippet_json(2)],
                   "pagination": {"total": 3, "offset": 0, "limit": 100, "hasMore": true}})
            .to_string(),
        )
        .expect(1)
        .create();
    let p2 = server
        .mock("GET", "/api/snippets")
        .match_query(Matcher::AllOf(vec![
            Matcher::UrlEncoded("limit".into(), "100".into()),
            Matcher::UrlEncoded("offset".into(), "2".into()),
        ]))
        .with_body(
            json!({"data": [snippet_json(3)],
                   "pagination": {"total": 3, "offset": 2, "limit": 100, "hasMore": false}})
            .to_string(),
        )
        .expect(1)
        .create();

    let home = TempDir::new().unwrap();
    let out = cmd(&server, &home)
        .args(["list", "--all", "--json"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let v: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(v["data"].as_array().unwrap().len(), 3);
    assert_eq!(v["data"][0]["is_public"], false);
    assert_eq!(v["data"][0]["is_pinned"], true);
    p1.assert();
    p2.assert();
}

#[test]
fn works_with_base_path() {
    let mut server = Server::new();
    let m = server
        .mock("GET", "/bytestash/api/snippets/4")
        .match_header("x-api-key", KEY)
        .with_body(snippet_json(4).to_string())
        .create();
    let home = TempDir::new().unwrap();
    let mut c = cmd(&server, &home);
    c.env("BYTESTASH_URL", format!("{}/bytestash/", server.url()));
    c.args(["get", "4", "--print", "-f", "main.rs"])
        .assert()
        .success()
        .stdout("fn main() {}\n");
    m.assert();
}

#[test]
fn get_print_single_and_multiple_fragments() {
    let mut server = Server::new();
    server
        .mock("GET", "/api/snippets/4")
        .with_body(snippet_json(4).to_string())
        .expect_at_least(1)
        .create();
    let home = TempDir::new().unwrap();

    cmd(&server, &home)
        .args(["get", "4", "--print"])
        .assert()
        .success()
        .stdout("==> main.rs <==\nfn main() {}\n==> notes.md <==\n# notes\n");

    // not a terminal and no option: same as --print
    cmd(&server, &home)
        .args(["get", "4", "-f", "notes.md"])
        .assert()
        .success()
        .stdout("# notes");

    cmd(&server, &home)
        .args(["get", "4", "--print", "-f", "missing.rs"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("main.rs, notes.md"));
}

#[test]
fn get_output_neutralizes_malicious_file_names() {
    let mut server = Server::new();
    let mut s = snippet_json(8);
    s["fragments"] = json!([
        {"id": 1, "file_name": "../evil.sh", "code": "echo pwned", "language": "bash", "position": 0},
        {"id": 2, "file_name": "/etc/cron.d/x", "code": "y", "language": "bash", "position": 1}
    ]);
    server
        .mock("GET", "/api/snippets/8")
        .with_body(s.to_string())
        .create();

    let home = TempDir::new().unwrap();
    let out = home.path().join("out");
    cmd(&server, &home)
        .args(["get", "8", "-o"])
        .arg(&out)
        .assert()
        .success();

    assert_eq!(
        fs::read_to_string(out.join("evil.sh")).unwrap(),
        "echo pwned"
    );
    assert_eq!(fs::read_to_string(out.join("x")).unwrap(), "y");
    assert!(!home.path().join("evil.sh").exists());

    // second run must not overwrite without --force
    cmd(&server, &home)
        .args(["get", "8", "-o"])
        .arg(&out)
        .assert()
        .code(2)
        .stderr(predicate::str::contains("already exists"));
    cmd(&server, &home)
        .args(["get", "8", "--force", "-o"])
        .arg(&out)
        .assert()
        .success();
}

#[test]
fn unauthorized_exits_with_4_and_does_not_leak_key() {
    let mut server = Server::new();
    server
        .mock("GET", "/api/snippets")
        .match_query(Matcher::Any)
        .with_status(401)
        .with_body(r#"{"error":"Invalid API key"}"#)
        .create();
    let home = TempDir::new().unwrap();
    cmd(&server, &home)
        .arg("list")
        .assert()
        .code(4)
        .stderr(predicate::str::contains("Invalid API key"))
        .stderr(predicate::str::contains(KEY).not());
}

#[test]
fn missing_credentials_exit_with_4() {
    let home = TempDir::new().unwrap();
    bare_cmd(&home)
        .env("BYTESTASH_URL", "http://127.0.0.1:9")
        .arg("list")
        .assert()
        .code(4)
        .stderr(
            predicate::str::contains("BYTESTASH_API_KEY").or(predicate::str::contains("login")),
        );
    bare_cmd(&home)
        .arg("list")
        .assert()
        .code(4)
        .stderr(predicate::str::contains("no server configured"));
}

#[test]
fn not_found_has_clear_message() {
    let mut server = Server::new();
    server
        .mock("GET", "/api/snippets/99")
        .with_status(404)
        .with_body(r#"{"error":"Snippet not found"}"#)
        .create();
    let home = TempDir::new().unwrap();
    cmd(&server, &home)
        .args(["get", "99", "--print"])
        .assert()
        .code(3)
        .stderr(predicate::str::contains("not found: Snippet not found"));
}

#[test]
fn server_error_and_network_error() {
    let mut server = Server::new();
    server
        .mock("GET", "/api/snippets/1")
        .with_status(500)
        .with_body(r#"{"error":"Internal server error"}"#)
        .create();
    let home = TempDir::new().unwrap();
    cmd(&server, &home)
        .args(["get", "1"])
        .assert()
        .code(3)
        .stderr(predicate::str::contains("HTTP 500"));

    let mut c = cmd(&server, &home);
    c.env("BYTESTASH_URL", "http://127.0.0.1:1");
    c.arg("list")
        .assert()
        .code(1)
        .stderr(predicate::str::contains("network error"));
}

#[test]
fn delete_requires_force_without_tty() {
    let mut server = Server::new();
    let m = server
        .mock("DELETE", "/api/snippets/3")
        .with_body(r#"{"id":3}"#)
        .expect(0)
        .create();
    let home = TempDir::new().unwrap();
    cmd(&server, &home)
        .args(["delete", "3"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("--force"));
    m.assert();
}

#[test]
fn delete_force_and_recycle() {
    let mut server = Server::new();
    let del = server
        .mock("DELETE", "/api/snippets/3")
        .match_header("x-api-key", KEY)
        .with_body(r#"{"id":3}"#)
        .expect(1)
        .create();
    let rec = server
        .mock("PATCH", "/api/snippets/4/recycle")
        .with_body(r#"{"id":4}"#)
        .expect(1)
        .create();
    let home = TempDir::new().unwrap();
    cmd(&server, &home)
        .args(["delete", "3", "-f"])
        .assert()
        .success();
    cmd(&server, &home)
        .args(["delete", "4", "-f", "--recycle", "--json"])
        .assert()
        .success()
        .stdout(predicate::str::contains("\"recycled\": true"));
    del.assert();
    rec.assert();
}

#[test]
fn pin_favorite_restore() {
    let mut server = Server::new();
    let pin = server
        .mock("PATCH", "/api/snippets/1/pin")
        .match_body(Matcher::Json(json!({"is_pinned": true})))
        .with_body("{}")
        .expect(1)
        .create();
    let unpin = server
        .mock("PATCH", "/api/snippets/1/pin")
        .match_body(Matcher::Json(json!({"is_pinned": false})))
        .with_body("{}")
        .expect(1)
        .create();
    let fav = server
        .mock("PATCH", "/api/snippets/2/favorite")
        .match_body(Matcher::Json(json!({"is_favorite": true})))
        .with_body("{}")
        .expect(1)
        .create();
    let restore = server
        .mock("PATCH", "/api/snippets/5/restore")
        .with_body(r#"{"id":5}"#)
        .expect(1)
        .create();
    let home = TempDir::new().unwrap();
    cmd(&server, &home).args(["pin", "1"]).assert().success();
    cmd(&server, &home)
        .args(["pin", "1", "--off"])
        .assert()
        .success();
    cmd(&server, &home)
        .args(["favorite", "2"])
        .assert()
        .success();
    cmd(&server, &home)
        .args(["restore", "5"])
        .assert()
        .success();
    pin.assert();
    unpin.assert();
    fav.assert();
    restore.assert();
}

#[test]
fn update_keeps_existing_fragments_without_ids() {
    let mut server = Server::new();
    server
        .mock("GET", "/api/snippets/5")
        .with_body(snippet_json(5).to_string())
        .create();
    let put = server
        .mock("PUT", "/api/snippets/5")
        .match_body(Matcher::Json(json!({
            "title": "New title",
            "description": "desc",
            "is_public": true,
            "categories": ["a", "b"],
            "fragments": [
                {"file_name": "main.rs", "code": "fn main() {}\n", "language": "rust", "position": 0},
                {"file_name": "notes.md", "code": "# notes", "language": "markdown", "position": 1}
            ]
        })))
        .with_body(snippet_json(5).to_string())
        .expect(1)
        .create();
    let home = TempDir::new().unwrap();
    cmd(&server, &home)
        .args(["update", "5", "-y", "-t", "New title", "--public"])
        .assert()
        .success()
        .stdout(format!("{}/snippets/5\n", server.url()));
    put.assert();
}

#[test]
fn login_with_key_from_stdin_stores_plaintext_and_is_used_afterwards() {
    let mut server = Server::new();
    let verify = server
        .mock("GET", "/api/snippets")
        .match_header("x-api-key", "piped-key")
        .match_query(Matcher::UrlEncoded("limit".into(), "1".into()))
        .with_body(json!({"data": [], "pagination": {"total": 0, "offset": 0, "limit": 1, "hasMore": false}}).to_string())
        .expect(1)
        .create();
    let listing = server
        .mock("GET", "/api/snippets")
        .match_header("x-api-key", "piped-key")
        .match_query(Matcher::UrlEncoded("limit".into(), "20".into()))
        .with_body(json!({"data": [], "pagination": {"total": 0, "offset": 0, "limit": 20, "hasMore": false}}).to_string())
        .expect(1)
        .create();

    let home = TempDir::new().unwrap();
    bare_cmd(&home)
        .args([
            "login",
            &server.url(),
            "--api-key-stdin",
            "--store",
            "plaintext",
        ])
        .write_stdin("  piped-key\n")
        .assert()
        .success()
        .stderr(predicate::str::contains("piped-key").not());

    let cfg_path = home.path().join("config/bytestashy/config.json");
    let cfg: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&cfg_path).unwrap()).unwrap();
    assert_eq!(cfg["key_storage"], "file");
    assert_eq!(cfg["api_key"], "piped-key");
    assert_eq!(cfg["url"], server.url());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&cfg_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    // credentials now come from the config file
    bare_cmd(&home).arg("list").assert().success();
    verify.assert();
    listing.assert();

    // logout removes the key from the file
    bare_cmd(&home)
        .arg("logout")
        .assert()
        .success()
        .stderr(predicate::str::contains("keyring").not());
    let cfg: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&cfg_path).unwrap()).unwrap();
    assert!(cfg.get("api_key").is_none());
}

#[test]
fn login_does_not_store_rejected_key() {
    let mut server = Server::new();
    server
        .mock("GET", "/api/snippets")
        .match_query(Matcher::Any)
        .with_status(401)
        .with_body(r#"{"error":"Invalid API key"}"#)
        .create();
    let home = TempDir::new().unwrap();
    bare_cmd(&home)
        .args([
            "login",
            &server.url(),
            "--api-key-stdin",
            "--store",
            "plaintext",
        ])
        .write_stdin("wrong")
        .assert()
        .code(4);
    assert!(!home.path().join("config/bytestashy/config.json").exists());
}

#[test]
fn login_without_terminal_and_without_stdin_flag_is_an_error() {
    let server = Server::new();
    let home = TempDir::new().unwrap();
    bare_cmd(&home)
        .args(["login", &server.url()])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("--api-key-stdin"));
}

#[test]
fn invalid_url_scheme_is_rejected() {
    let home = TempDir::new().unwrap();
    bare_cmd(&home)
        .args(["login", "ftp://example.com", "--api-key-stdin"])
        .write_stdin("k")
        .assert()
        .code(2)
        .stderr(predicate::str::contains("http or https"));
}

#[test]
fn key_cannot_be_passed_as_argument() {
    let home = TempDir::new().unwrap();
    bare_cmd(&home)
        .args(["--api-key", "x", "list"])
        .assert()
        .code(2);
    bare_cmd(&home)
        .args(["login", "http://localhost", "somekey"])
        .assert()
        .code(2);
}

#[test]
fn get_json_with_output_keeps_stdout_valid_json() {
    let mut server = Server::new();
    server
        .mock("GET", "/api/snippets/4")
        .with_body(snippet_json(4).to_string())
        .create();
    let home = TempDir::new().unwrap();
    let out = home.path().join("out");
    let stdout = cmd(&server, &home)
        .args(["get", "4", "--json", "-o"])
        .arg(&out)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let v: serde_json::Value = serde_json::from_slice(&stdout).unwrap();
    assert_eq!(v["snippet"]["id"], 4);
    let written = v["written"].as_array().unwrap();
    assert_eq!(written.len(), 2);
    assert!(written[0].as_str().unwrap().ends_with("main.rs"));
    assert!(out.join("notes.md").exists());
}

#[test]
fn get_detects_colliding_file_names() {
    let mut server = Server::new();
    let mut s = snippet_json(6);
    s["fragments"] = json!([
        {"id": 1, "file_name": "../a", "code": "one", "language": "text", "position": 0},
        {"id": 2, "file_name": "a", "code": "two", "language": "text", "position": 1}
    ]);
    server
        .mock("GET", "/api/snippets/6")
        .with_body(s.to_string())
        .expect_at_least(1)
        .create();
    let home = TempDir::new().unwrap();
    let out = home.path().join("out");
    cmd(&server, &home)
        .args(["get", "6", "-o"])
        .arg(&out)
        .assert()
        .code(2)
        .stderr(predicate::str::contains("-f <NAME>"));
    assert!(!out.exists() || fs::read_dir(&out).unwrap().next().is_none());

    cmd(&server, &home)
        .args(["get", "6", "-f", "../a", "-o"])
        .arg(&out)
        .assert()
        .success();
    assert_eq!(fs::read_to_string(out.join("a")).unwrap(), "one");
}

#[cfg(unix)]
#[test]
fn get_force_does_not_follow_symlinks() {
    let mut server = Server::new();
    server
        .mock("GET", "/api/snippets/4")
        .with_body(snippet_json(4).to_string())
        .create();
    let home = TempDir::new().unwrap();
    let out = home.path().join("out");
    fs::create_dir(&out).unwrap();
    let victim = home.path().join("victim.txt");
    fs::write(&victim, "keep me").unwrap();
    std::os::unix::fs::symlink(&victim, out.join("main.rs")).unwrap();

    cmd(&server, &home)
        .args(["get", "4", "--force", "-f", "main.rs", "-o"])
        .arg(&out)
        .assert()
        .success();
    assert_eq!(fs::read_to_string(&victim).unwrap(), "keep me");
    assert_eq!(
        fs::read_to_string(out.join("main.rs")).unwrap(),
        "fn main() {}\n"
    );
}

#[test]
fn control_characters_never_reach_the_terminal() {
    let mut server = Server::new();
    let mut s = snippet_json(1);
    s["title"] = json!("evil\u{1b}]0;pwned\u{7}title");
    s["description"] = json!("d\u{1b}[2Jesc");
    server
        .mock("GET", "/api/snippets")
        .match_query(Matcher::Any)
        .with_body(
            json!({"data": [s], "pagination": {"total": 1, "offset": 0, "limit": 20, "hasMore": false}})
                .to_string(),
        )
        .create();
    server
        .mock("GET", "/api/snippets/2")
        .with_status(500)
        .with_body(r#"{"error":"bad\u001b[31m thing"}"#)
        .create();
    let home = TempDir::new().unwrap();
    cmd(&server, &home)
        .arg("list")
        .assert()
        .success()
        .stdout(predicate::str::contains("\u{1b}").not())
        .stdout(predicate::str::contains("evil?]0;pwned?title"));
    cmd(&server, &home)
        .args(["get", "2"])
        .assert()
        .code(3)
        .stderr(predicate::str::contains("\u{1b}").not());
}

#[test]
fn page_overflow_is_invalid_input() {
    let server = Server::new();
    let home = TempDir::new().unwrap();
    cmd(&server, &home)
        .args(["list", "-p", "18446744073709551615"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("too large"));
}

#[test]
fn body_size_is_checked_on_serialized_json() {
    let mut server = Server::new();
    let m = server
        .mock("POST", "/api/snippets")
        .with_status(201)
        .with_body(snippet_json(1).to_string())
        .expect(0)
        .create();
    let home = TempDir::new().unwrap();
    // 1.5 MB of quotes: small as a file, ~3 MB once JSON-escaped
    let file = home.path().join("q.txt");
    fs::write(&file, "\"".repeat(1_500_000)).unwrap();
    cmd(&server, &home)
        .args(["create", "-t", "x"])
        .arg(&file)
        .assert()
        .code(2)
        .stderr(predicate::str::contains("snippet too large"));
    m.assert();
}

#[test]
fn server_413_gets_a_clear_message() {
    let mut server = Server::new();
    server
        .mock("POST", "/api/snippets")
        .with_status(413)
        .with_body("<html>Payload Too Large</html>")
        .create();
    let home = TempDir::new().unwrap();
    cmd(&server, &home)
        .args(["create", "-t", "x"])
        .write_stdin("data")
        .assert()
        .code(3)
        .stderr(predicate::str::contains("snippet too large"));
}

#[test]
fn legacy_config_gets_migration_hint() {
    let home = TempDir::new().unwrap();
    let dir = home.path().join("config/bytestashy");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("config.json"),
        r#"{"api_url":"http://127.0.0.1:9"}"#,
    )
    .unwrap();
    bare_cmd(&home)
        .arg("list")
        .assert()
        .code(4)
        .stderr(predicate::str::contains("stores keys differently"))
        .stderr(predicate::str::contains(
            "bytestashy login http://127.0.0.1:9",
        ));
}

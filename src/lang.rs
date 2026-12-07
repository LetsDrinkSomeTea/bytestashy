use std::path::Path;

/// Language used when the file type is unknown.
pub const FALLBACK: &str = "plaintext";

/// Derive the ByteStash language identifier from a file name.
pub fn detect(file_name: &str) -> &'static str {
    let name = Path::new(file_name)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(file_name);
    let lower = name.to_ascii_lowercase();

    match lower.as_str() {
        "dockerfile" => return "dockerfile",
        "makefile" | "gnumakefile" => return "makefile",
        _ => {}
    }
    if lower.starts_with("dockerfile.") {
        return "dockerfile";
    }

    let Some((_, ext)) = lower.rsplit_once('.') else {
        return FALLBACK;
    };
    match ext {
        "rs" => "rust",
        "py" => "python",
        "js" | "mjs" | "cjs" => "javascript",
        "ts" => "typescript",
        "tsx" => "tsx",
        "jsx" => "jsx",
        "go" => "go",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "c" | "h" => "c",
        "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" => "cpp",
        "cs" => "csharp",
        "rb" => "ruby",
        "php" => "php",
        "sh" | "bash" => "bash",
        "zsh" => "zsh",
        "ps1" => "powershell",
        "sql" => "sql",
        "html" | "htm" => "html",
        "css" => "css",
        "scss" => "scss",
        "json" => "json",
        "yaml" | "yml" => "yaml",
        "toml" => "toml",
        "xml" => "xml",
        "md" | "markdown" => "markdown",
        "dockerfile" => "dockerfile",
        "mk" => "makefile",
        "lua" => "lua",
        "swift" => "swift",
        "r" => "r",
        "ini" => "ini",
        "conf" | "cfg" => "ini",
        _ => FALLBACK,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_extensions() {
        assert_eq!(detect("main.rs"), "rust");
        assert_eq!(detect("a/b/script.PY"), "python");
        assert_eq!(detect("x.tsx"), "tsx");
        assert_eq!(detect("x.h"), "c");
        assert_eq!(detect("x.hpp"), "cpp");
        assert_eq!(detect("run.sh"), "bash");
        assert_eq!(detect("deploy.yml"), "yaml");
        assert_eq!(detect("README.md"), "markdown");
        assert_eq!(detect("app.conf"), "ini");
    }

    #[test]
    fn special_names() {
        assert_eq!(detect("Dockerfile"), "dockerfile");
        assert_eq!(detect("dockerfile"), "dockerfile");
        assert_eq!(detect("Dockerfile.prod"), "dockerfile");
        assert_eq!(detect("Makefile"), "makefile");
        assert_eq!(detect("dir/Makefile"), "makefile");
    }

    #[test]
    fn fallback() {
        assert_eq!(detect("snippet.txt"), "plaintext");
        assert_eq!(detect("noext"), "plaintext");
        assert_eq!(detect(".hidden"), "plaintext");
        assert_eq!(detect(""), "plaintext");
    }
}

use std::io;
use thiserror::Error;

/// The single error type of the application.
#[derive(Error, Debug)]
pub enum Error {
    /// The server answered with a non-success status code.
    #[error("server returned HTTP {status}: {message}")]
    Api { status: u16, message: String },

    /// The requested resource does not exist (HTTP 404).
    #[error("not found: {0}")]
    NotFound(String),

    /// Credentials are missing or were rejected by the server.
    #[error("{0}")]
    Unauthorized(String),

    /// The user supplied invalid arguments or data.
    #[error("{0}")]
    InvalidInput(String),

    /// A local file operation failed.
    #[error("{path}: {source}")]
    Io {
        path: String,
        #[source]
        source: io::Error,
    },

    /// Configuration or credential storage problem.
    #[error("{0}")]
    Config(String),

    /// The request could not be completed (DNS, connection, TLS, timeout, ...).
    #[error("network error: {0}")]
    Network(String),

    /// A terminal interaction failed or was aborted.
    #[error("interactive prompt failed: {0}")]
    Prompt(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn invalid(message: impl Into<String>) -> Self {
        Error::InvalidInput(message.into())
    }

    pub fn config(message: impl Into<String>) -> Self {
        Error::Config(message.into())
    }

    pub fn io(path: impl Into<String>, source: io::Error) -> Self {
        Error::Io {
            path: path.into(),
            source,
        }
    }

    /// Process exit code: 1 general, 2 invalid input, 3 API error, 4 authentication.
    pub fn exit_code(&self) -> i32 {
        match self {
            Error::InvalidInput(_) => 2,
            Error::Api { .. } | Error::NotFound(_) => 3,
            Error::Unauthorized(_) => 4,
            Error::Io { .. } | Error::Config(_) | Error::Network(_) | Error::Prompt(_) => 1,
        }
    }
}

impl From<dialoguer::Error> for Error {
    fn from(e: dialoguer::Error) -> Self {
        Error::Prompt(e.to_string())
    }
}

impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        // Strip the URL so that nothing but the plain cause is shown.
        let e = e.without_url();
        let mut msg = e.to_string();
        let mut source: Option<&dyn std::error::Error> = std::error::Error::source(&e);
        while let Some(s) = source {
            msg.push_str(": ");
            msg.push_str(&s.to_string());
            source = s.source();
        }
        if e.is_timeout() {
            msg = format!("request timed out ({msg})");
        }
        Error::Network(msg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_codes() {
        assert_eq!(Error::invalid("x").exit_code(), 2);
        assert_eq!(
            Error::Api {
                status: 500,
                message: "x".into()
            }
            .exit_code(),
            3
        );
        assert_eq!(Error::NotFound("x".into()).exit_code(), 3);
        assert_eq!(Error::Unauthorized("x".into()).exit_code(), 4);
        assert_eq!(Error::config("x").exit_code(), 1);
        assert_eq!(Error::Network("x".into()).exit_code(), 1);
    }
}

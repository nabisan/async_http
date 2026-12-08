use std::fmt;
use std::io;

use async_unix::Stop;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Head,
    Body,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    Io(io::ErrorKind),
    Tls(async_ssl::Error),
    Timeout,
    Truncated,
    Closed { sent: bool },
    Malformed(&'static str),
    TooLarge { part: Part, limit: usize },
    Config(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(k) => write!(f, "io: {k}"),
            Error::Tls(e) => write!(f, "tls: {e}"),
            Error::Timeout => f.write_str("timed out"),
            Error::Truncated => f.write_str("connection ended inside the response"),
            Error::Closed { sent: false } => f.write_str("connection closed, request not sent"),
            Error::Closed { sent: true } => {
                f.write_str("connection closed after the request was sent")
            }
            Error::Malformed(why) => write!(f, "malformed response: {why}"),
            Error::TooLarge { part, limit } => write!(f, "{part:?} over {limit} bytes"),
            Error::Config(s) => write!(f, "config: {s}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Error {
        match e.kind() {
            io::ErrorKind::TimedOut => Error::Timeout,
            k => Error::Io(k),
        }
    }
}

impl From<Stop> for Error {
    fn from(s: Stop) -> Error {
        match s {
            Stop::Error(k) => Error::Io(k),
            Stop::ConsumerLeft | Stop::Closed => Error::Io(io::ErrorKind::BrokenPipe),
        }
    }
}

impl From<async_ssl::Error> for Error {
    fn from(e: async_ssl::Error) -> Error {
        match e {
            async_ssl::Error::Io(k) => Error::Io(k),
            async_ssl::Error::Truncated => Error::Truncated,
            async_ssl::Error::Timeout => Error::Timeout,
            async_ssl::Error::Config(s) => Error::Config(s),
            e @ async_ssl::Error::Tls(_) => Error::Tls(e),
        }
    }
}

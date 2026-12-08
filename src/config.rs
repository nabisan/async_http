use std::fmt;

use async_ssl::Roots;
use time_ns::Span;

use crate::error::Error;

const MAX_HEAD: usize = 16 << 10;
const MAX_BODY: usize = 16 << 20;
const TIMEOUT: Span = Span::seconds(10);

#[derive(Clone, PartialEq, Eq)]
pub struct Header {
    pub name: String,
    pub value: String,
    pub secret: bool,
}

impl Header {
    pub fn new(name: &str, value: &str) -> Header {
        Header {
            name: name.to_owned(),
            value: value.to_owned(),
            secret: false,
        }
    }

    pub fn secret(name: &str, value: &str) -> Header {
        Header {
            secret: true,
            ..Header::new(name, value)
        }
    }
}

impl fmt::Debug for Header {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let value = if self.secret { "***" } else { &self.value };
        write!(f, "{}: {value}", self.name)
    }
}

#[derive(Clone, Debug)]
pub struct ClientConfig {
    pub tls: async_ssl::ClientConfig,
    pub headers: Vec<Header>,
    pub max_head: usize,
    pub max_body: usize,
    pub timeout: Span,
}

impl ClientConfig {
    pub fn new(roots: &Roots) -> Result<ClientConfig, Error> {
        Ok(ClientConfig {
            tls: async_ssl::ClientConfig::new(roots, &[b"http/1.1"])?,
            headers: Vec::new(),
            max_head: MAX_HEAD,
            max_body: MAX_BODY,
            timeout: TIMEOUT,
        })
    }
}

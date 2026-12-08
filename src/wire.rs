use crate::config::Header;
use crate::error::{Error, Part};
use crate::request::{Method, Request};
use crate::response::Response;

const SET_BY_CLIENT: [&str; 3] = ["host", "content-length", "transfer-encoding"];

fn is_tchar(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b)
}

fn is_token(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(is_tchar)
}

fn is_value(s: &str) -> bool {
    s.bytes().all(|b| b == b'\t' || (b >= 0x20 && b != 0x7f))
}

fn check_header(name: &str, value: &str) -> Result<(), Error> {
    if !is_token(name) {
        return Err(Error::Config(format!("header name {name:?}")));
    }
    if SET_BY_CLIENT.iter().any(|n| n.eq_ignore_ascii_case(name)) {
        return Err(Error::Config(format!("header {name} is set by the client")));
    }
    if !is_value(value) {
        return Err(Error::Config(format!(
            "header {name}: control byte in value"
        )));
    }
    Ok(())
}

fn line(out: &mut Vec<u8>, parts: &[&[u8]]) {
    for p in parts {
        out.extend_from_slice(p);
    }
    out.extend_from_slice(b"\r\n");
}

pub fn encode(
    req: &Request<'_>,
    host: &str,
    headers: &[Header],
    out: &mut Vec<u8>,
) -> Result<(), Error> {
    let t = req.target;
    if !t.starts_with('/') || !t.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(Error::Config(format!("target {t:?}")));
    }
    for h in headers {
        check_header(&h.name, &h.value)?;
    }
    for (n, v) in req.headers {
        check_header(n, v)?;
    }
    let m = req.method.as_str().as_bytes();
    line(out, &[m, b" ", t.as_bytes(), b" HTTP/1.1"]);
    line(out, &[b"Host: ", host.as_bytes()]);
    for h in headers {
        line(out, &[h.name.as_bytes(), b": ", h.value.as_bytes()]);
    }
    for (n, v) in req.headers {
        line(out, &[n.as_bytes(), b": ", v.as_bytes()]);
    }
    if !req.body.is_empty() || req.method.has_body() {
        line(
            out,
            &[b"Content-Length: ", req.body.len().to_string().as_bytes()],
        );
    }
    out.extend_from_slice(b"\r\n");
    out.extend_from_slice(req.body);
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    pub used: usize,
    pub done: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Parse {
    Head { seen: usize },
    Fixed(u64),
    Size,
    Data(u64),
    DataEnd,
    Trailer { bytes: usize },
    Close,
    Done,
}

#[derive(Clone, Debug)]
pub struct Parser {
    state: Parse,
    method: Method,
    max_head: usize,
    max_body: usize,
    keep: bool,
}

enum Next {
    Interim,
    Body(Parse),
}

fn find(hay: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    hay.get(from..)?
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|i| from + i)
}

fn tokens(v: &str) -> impl Iterator<Item = &str> {
    v.split(',').map(str::trim).filter(|s| !s.is_empty())
}

fn status_line(s: &str) -> Result<(bool, u16, usize), Error> {
    let bad = || Error::Malformed("status line");
    let rest = s.strip_prefix("HTTP/1.").ok_or_else(bad)?;
    let v11 = match rest.as_bytes().first() {
        Some(b'1') => true,
        Some(b'0') => false,
        _ => return Err(bad()),
    };
    let rest = rest[1..].strip_prefix(' ').ok_or_else(bad)?;
    let code = rest
        .get(..3)
        .filter(|c| c.bytes().all(|b| b.is_ascii_digit()));
    let status: u16 = code.and_then(|c| c.parse().ok()).ok_or_else(bad)?;
    if !(100..=599).contains(&status) {
        return Err(bad());
    }
    let reason = match rest.get(3..) {
        Some("") => s.len(),
        Some(r) if r.starts_with(' ') => s.len() - r.len() + 1,
        _ => return Err(bad()),
    };
    Ok((v11, status, reason))
}

impl Parser {
    pub fn new(method: Method, max_head: usize, max_body: usize) -> Parser {
        Parser {
            state: Parse::Head { seen: 0 },
            method,
            max_head,
            max_body,
            keep: false,
        }
    }

    pub fn is_done(&self) -> bool {
        self.state == Parse::Done
    }

    pub fn keep_alive(&self) -> bool {
        self.is_done() && self.keep
    }

    pub fn eof(&mut self) -> Result<(), Error> {
        match self.state {
            Parse::Close | Parse::Done => {
                self.state = Parse::Done;
                Ok(())
            }
            _ => Err(Error::Truncated),
        }
    }

    fn room(&self, resp: &Response, n: u64) -> Result<usize, Error> {
        let n = usize::try_from(n).map_err(|_| Error::Malformed("length"))?;
        match resp.body.len().checked_add(n) {
            Some(total) if total <= self.max_body => Ok(n),
            _ => Err(Error::TooLarge {
                part: Part::Body,
                limit: self.max_body,
            }),
        }
    }

    pub fn feed(&mut self, bytes: &[u8], resp: &mut Response) -> Result<Step, Error> {
        let mut used = 0;
        while self.state != Parse::Done {
            match self.advance(&bytes[used..], resp)? {
                Some(n) => used += n,
                None => return Ok(Step { used, done: false }),
            }
        }
        Ok(Step { used, done: true })
    }

    fn head_too_large(&self) -> Error {
        Error::TooLarge {
            part: Part::Head,
            limit: self.max_head,
        }
    }

    fn advance(&mut self, tail: &[u8], resp: &mut Response) -> Result<Option<usize>, Error> {
        match self.state {
            Parse::Done => Ok(Some(0)),
            Parse::Head { seen } => self.find_head(tail, seen, resp),
            Parse::Fixed(n) | Parse::Data(n) => {
                let k = tail.len().min(usize::try_from(n).unwrap_or(usize::MAX));
                if k == 0 {
                    return Ok(None);
                }
                resp.body.extend_from_slice(&tail[..k]);
                let left = n - k as u64;
                self.state = match (self.state, left) {
                    (Parse::Fixed(_), 0) => Parse::Done,
                    (Parse::Fixed(_), l) => Parse::Fixed(l),
                    (_, 0) => Parse::DataEnd,
                    (_, l) => Parse::Data(l),
                };
                Ok(Some(k))
            }
            Parse::DataEnd => {
                if tail.len() < 2 {
                    return Ok(None);
                }
                if &tail[..2] != b"\r\n" {
                    return Err(Error::Malformed("chunk data not followed by CRLF"));
                }
                self.state = Parse::Size;
                Ok(Some(2))
            }
            Parse::Size => {
                let Some(at) = find(tail, 0, b"\r\n") else {
                    if tail.len() > self.max_head {
                        return Err(Error::Malformed("chunk size line too long"));
                    }
                    return Ok(None);
                };
                let size = chunk_size(&tail[..at])?;
                self.room(resp, size)?;
                self.state = if size == 0 {
                    Parse::Trailer { bytes: 0 }
                } else {
                    Parse::Data(size)
                };
                Ok(Some(at + 2))
            }
            Parse::Trailer { bytes } => {
                let Some(at) = find(tail, 0, b"\r\n") else {
                    if bytes + tail.len() > self.max_head {
                        return Err(self.head_too_large());
                    }
                    return Ok(None);
                };
                let bytes = bytes + at + 2;
                if bytes > self.max_head {
                    return Err(self.head_too_large());
                }
                self.state = if at == 0 {
                    Parse::Done
                } else {
                    Parse::Trailer { bytes }
                };
                Ok(Some(at + 2))
            }
            Parse::Close => {
                if tail.is_empty() {
                    return Ok(None);
                }
                self.room(resp, tail.len() as u64)?;
                resp.body.extend_from_slice(tail);
                Ok(Some(tail.len()))
            }
        }
    }

    fn find_head(
        &mut self,
        tail: &[u8],
        seen: usize,
        resp: &mut Response,
    ) -> Result<Option<usize>, Error> {
        let Some(at) = find(tail, seen, b"\r\n\r\n") else {
            if tail.len() > self.max_head {
                return Err(self.head_too_large());
            }
            self.state = Parse::Head {
                seen: tail.len().saturating_sub(3),
            };
            return Ok(None);
        };
        if at + 4 > self.max_head {
            return Err(self.head_too_large());
        }
        self.state = match self.head(&tail[..at], resp)? {
            Next::Interim => Parse::Head { seen: 0 },
            Next::Body(p) => p,
        };
        Ok(Some(at + 4))
    }

    fn head(&mut self, bytes: &[u8], resp: &mut Response) -> Result<Next, Error> {
        let text = std::str::from_utf8(bytes).map_err(|_| Error::Malformed("head is not utf-8"))?;
        resp.clear();
        resp.head.push_str(text);
        let mut lines = text.split("\r\n");
        let first = lines.next().unwrap_or("");
        let (v11, status, reason) = status_line(first)?;
        resp.status = status;
        resp.reason = reason..first.len();
        let mut at = first.len() + 2;
        for l in lines {
            if l.starts_with([' ', '\t']) {
                return Err(Error::Malformed("folded header line"));
            }
            if l.contains(['\r', '\n']) {
                return Err(Error::Malformed("bare CR or LF in head"));
            }
            let colon = l
                .find(':')
                .ok_or(Error::Malformed("header without colon"))?;
            if !is_token(&l[..colon]) {
                return Err(Error::Malformed("header name"));
            }
            let raw = &l[colon + 1..];
            let value = raw.trim_matches([' ', '\t']);
            let start = at + colon + 1 + (raw.len() - raw.trim_start_matches([' ', '\t']).len());
            resp.fields
                .push((at..at + colon, start..start + value.len()));
            at += l.len() + 2;
        }
        if status < 200 {
            if status == 101 {
                return Err(Error::Malformed("unexpected 101"));
            }
            resp.clear();
            return Ok(Next::Interim);
        }
        self.keep = v11
            && !resp
                .headers()
                .filter(|(n, _)| n.eq_ignore_ascii_case("connection"))
                .any(|(_, v)| tokens(v).any(|t| t.eq_ignore_ascii_case("close")));
        if self.method == Method::Head || status == 204 || status == 304 {
            return Ok(Next::Body(Parse::Done));
        }
        let mut chunked = 0;
        let mut te = false;
        for (_, v) in resp
            .headers()
            .filter(|(n, _)| n.eq_ignore_ascii_case("transfer-encoding"))
        {
            for t in tokens(v) {
                te = true;
                if !t.eq_ignore_ascii_case("chunked") {
                    return Err(Error::Malformed("transfer-encoding"));
                }
                chunked += 1;
            }
        }
        let mut length: Option<u64> = None;
        for (_, v) in resp
            .headers()
            .filter(|(n, _)| n.eq_ignore_ascii_case("content-length"))
        {
            for t in tokens(v) {
                let n = t
                    .bytes()
                    .all(|b| b.is_ascii_digit())
                    .then(|| t.parse::<u64>().ok())
                    .flatten()
                    .ok_or(Error::Malformed("content-length"))?;
                if length.is_some_and(|l| l != n) {
                    return Err(Error::Malformed("content-length values differ"));
                }
                length = Some(n);
            }
        }
        if te {
            if chunked != 1 {
                return Err(Error::Malformed("transfer-encoding"));
            }
            if length.is_some() {
                self.keep = false;
            }
            return Ok(Next::Body(Parse::Size));
        }
        match length {
            None => {
                self.keep = false;
                Ok(Next::Body(Parse::Close))
            }
            Some(0) => Ok(Next::Body(Parse::Done)),
            Some(n) => {
                self.room(resp, n)?;
                Ok(Next::Body(Parse::Fixed(n)))
            }
        }
    }
}

fn chunk_size(line: &[u8]) -> Result<u64, Error> {
    let bad = Error::Malformed("chunk size");
    let digits = line.iter().take_while(|b| b.is_ascii_hexdigit()).count();
    if digits == 0 {
        return Err(bad);
    }
    let rest = &line[digits..];
    let rest = &rest[rest
        .iter()
        .take_while(|&&b| b == b' ' || b == b'\t')
        .count()..];
    if !rest.is_empty() && rest[0] != b';' {
        return Err(bad);
    }
    if rest.iter().any(|&b| b < 0x20 && b != b'\t') {
        return Err(bad);
    }
    let hex = std::str::from_utf8(&line[..digits]).map_err(|_| Error::Malformed("chunk size"))?;
    u64::from_str_radix(hex, 16).map_err(|_| bad)
}

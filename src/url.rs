use crate::error::Error;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Url {
    pub tls: bool,
    pub host: String,
    pub port: u16,
    pub target: String,
}

impl Url {
    pub fn parse(s: &str) -> Result<Url, Error> {
        let bad = |why: &str| Error::Config(format!("url: {why}"));
        let (tls, rest) = if let Some(r) = s.strip_prefix("https://") {
            (true, r)
        } else if let Some(r) = s.strip_prefix("http://") {
            (false, r)
        } else {
            return Err(bad("scheme is not http:// or https://"));
        };
        let rest = rest.split_once('#').map_or(rest, |(a, _)| a);
        let (auth, target) = rest
            .find(['/', '?'])
            .map_or((rest, "/"), |i| rest.split_at(i));
        if auth.contains('@') {
            return Err(bad("user info is not supported"));
        }
        let (host, port) = if let Some(v6) = auth.strip_prefix('[') {
            let end = v6.find(']').ok_or_else(|| bad("unclosed ["))?;
            (&auth[..end + 2], &v6[end + 1..])
        } else {
            auth.find(':').map_or((auth, ""), |i| auth.split_at(i))
        };
        if host.is_empty() {
            return Err(bad("empty host"));
        }
        let port = match port {
            "" if tls => 443,
            "" => 80,
            p => p
                .strip_prefix(':')
                .and_then(|p| p.parse().ok())
                .ok_or_else(|| bad("bad port"))?,
        };
        let target = if target.starts_with('?') {
            format!("/{target}")
        } else {
            target.to_owned()
        };
        Ok(Url {
            tls,
            host: host.to_owned(),
            port,
            target,
        })
    }

    pub fn host_header(&self) -> String {
        if self.port == if self.tls { 443 } else { 80 } {
            self.host.clone()
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    pub(crate) fn server_name(&self) -> &str {
        self.host
            .strip_prefix('[')
            .and_then(|h| h.strip_suffix(']'))
            .unwrap_or(&self.host)
    }
}

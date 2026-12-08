use std::net::SocketAddr;

use async_http::{Client, ClientConfig, Url, connect};
use async_ssl::Roots;
use async_ssl::rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use async_unix::{Config, Handle, Runtime, listen};
use time_ns::Span;

pub(crate) const T: Span = Span::seconds(5);

pub(crate) enum Side {
    Tcp(async_unix::Reader, async_unix::Writer),
    Tls(async_ssl::Reader, async_ssl::Writer),
}

impl Side {
    pub(crate) async fn line(&mut self) -> Option<Vec<u8>> {
        match self {
            Side::Tcp(r, _) => r.read_until(b'\n').await.ok().flatten().map(<[u8]>::to_vec),
            Side::Tls(r, _) => r.read_until(b'\n').await.ok().flatten().map(<[u8]>::to_vec),
        }
    }

    async fn fill(&mut self) -> bool {
        match self {
            Side::Tcp(r, _) => r.fill().await.is_ok_and(|n| n > 0),
            Side::Tls(r, _) => r.fill().await.is_ok_and(|n| n > 0),
        }
    }

    fn take(&mut self, n: usize) -> Option<Vec<u8>> {
        let data = match self {
            Side::Tcp(r, _) => r.data(),
            Side::Tls(r, _) => r.data(),
        };
        if data.len() < n {
            return None;
        }
        let out = data[..n].to_vec();
        match self {
            Side::Tcp(r, _) => r.consume(n),
            Side::Tls(r, _) => r.consume(n),
        }
        Some(out)
    }

    pub(crate) async fn request(&mut self) -> Option<(String, Vec<u8>)> {
        let first = self.line().await?;
        let mut len = 0;
        loop {
            let l = self.line().await?;
            let l = String::from_utf8(l).expect("ascii");
            let l = l.trim_end();
            if l.is_empty() {
                break;
            }
            if let Some(v) = l.strip_prefix("Content-Length: ") {
                len = v.parse().expect("length");
            }
        }
        loop {
            if let Some(b) = self.take(len) {
                let first = String::from_utf8(first).expect("ascii");
                return Some((first.trim_end().to_owned(), b));
            }
            if !self.fill().await {
                return None;
            }
        }
    }

    pub(crate) async fn send(&self, b: &[u8]) {
        match self {
            Side::Tcp(_, w) => w.write(b).expect("write"),
            Side::Tls(_, w) => w.write(b).expect("write"),
        }
        match self {
            Side::Tcp(_, w) => drop(w.flushed().await),
            Side::Tls(_, w) => drop(w.flushed().await),
        }
    }

    pub(crate) async fn close(self) {
        match self {
            Side::Tcp(_, w) => drop(w.close().await),
            Side::Tls(_, w) => drop(w.close().await),
        }
    }
}

#[derive(Clone)]
pub(crate) struct Tls {
    server: async_ssl::ServerConfig,
    roots: Roots,
}

pub(crate) fn tls() -> Tls {
    let ck = rcgen::generate_simple_self_signed(vec!["localhost".into()]).expect("cert");
    let der: CertificateDer<'static> = ck.cert.der().clone();
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(ck.signing_key.serialize_der()));
    Tls {
        server: async_ssl::ServerConfig::new(vec![der.clone()], key, &[b"http/1.1"])
            .expect("server"),
        roots: Roots::Certs(vec![der]),
    }
}

pub(crate) fn run<T: 'static>(f: impl AsyncFnOnce(Handle) -> T + 'static) -> T {
    let mut rt = Runtime::new(&Config::default()).expect("runtime");
    let h = rt.handle();
    rt.block_on(async move { f(h).await }).expect("runs")
}

pub(crate) fn serve(
    h: &Handle,
    tls: Option<&Tls>,
    session: impl AsyncFnOnce(Handle, Side) + 'static,
) -> SocketAddr {
    let mut lst = listen(h, "127.0.0.1:0".parse().expect("addr"), 16).expect("listen");
    let addr = lst.local_addr().expect("addr");
    let h2 = h.clone();
    let cfg = tls.map(|t| t.server.clone());
    drop(h.spawn(async move {
        let (r, w, _) = lst.accept().await.expect("accept");
        let side = match cfg {
            Some(c) => {
                let (r, w, _) = async_ssl::wrap_server(&h2, r, w, &c, T).await.expect("tls");
                Side::Tls(r, w)
            }
            None => Side::Tcp(r, w),
        };
        session(h2, side).await;
    }));
    addr
}

pub(crate) async fn client(
    h: &Handle,
    addr: SocketAddr,
    tls: Option<&Tls>,
    timeout: Span,
) -> Client {
    let (url, roots) = match tls {
        Some(t) => (
            format!("https://localhost:{}", addr.port()),
            t.roots.clone(),
        ),
        None => (format!("http://localhost:{}", addr.port()), Roots::Bundled),
    };
    let url = Url::parse(&url).expect("url");
    let cfg = ClientConfig {
        timeout,
        ..ClientConfig::new(&roots).expect("config")
    };
    connect(h, addr, &url, &cfg).await.expect("connect")
}

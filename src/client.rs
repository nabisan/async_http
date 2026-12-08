use std::fmt;
use std::future::Future;
use std::net::SocketAddr;

use async_unix::Handle;
use time_ns::Span;

use crate::config::ClientConfig;
use crate::error::Error;
use crate::eyeballs::{ATTEMPT_DELAY, interleave, staggered};
use crate::request::Request;
use crate::response::Response;
use crate::transport::{In, Out, Transport};
use crate::url::Url;
use crate::wire::{Parser, encode};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Conn {
    Idle,
    Spent,
    Dead,
}

pub struct Client {
    h: Handle,
    rx: In,
    tx: Out,
    host: String,
    cfg: ClientConfig,
    state: Conn,
    scratch: Vec<u8>,
}

async fn timed<T>(
    h: &Handle,
    t: Span,
    f: impl Future<Output = Result<T, Error>>,
) -> Result<T, Error> {
    h.time_source()
        .with_timeout(t, f)
        .await
        .map_err(|_| Error::Timeout)?
}

pub fn wrap_client(h: &Handle, t: Transport, url: &Url, cfg: &ClientConfig) -> Client {
    let (rx, tx) = t.split();
    Client {
        h: h.clone(),
        rx,
        tx,
        host: url.host_header(),
        cfg: cfg.clone(),
        state: Conn::Idle,
        scratch: Vec::new(),
    }
}

async fn secure(
    h: &Handle,
    r: async_unix::Reader,
    w: async_unix::Writer,
    url: &Url,
    cfg: &ClientConfig,
) -> Result<Client, Error> {
    let t = if url.tls {
        let (r, w, _) =
            async_ssl::wrap_client(h, r, w, url.server_name(), &cfg.tls, cfg.timeout).await?;
        Transport::Tls(r, w)
    } else {
        Transport::Tcp(r, w)
    };
    Ok(wrap_client(h, t, url, cfg))
}

pub async fn connect(
    h: &Handle,
    addr: SocketAddr,
    url: &Url,
    cfg: &ClientConfig,
) -> Result<Client, Error> {
    timed(h, cfg.timeout, async {
        let (r, w) = async_unix::connect(h, addr, cfg.timeout).await?;
        secure(h, r, w, url, cfg).await
    })
    .await
}

pub async fn connect_any(
    h: &Handle,
    addrs: &[SocketAddr],
    url: &Url,
    cfg: &ClientConfig,
) -> Result<(Client, SocketAddr), Error> {
    let order = interleave(addrs);
    timed(h, cfg.timeout, async {
        let won = staggered(h, &order, ATTEMPT_DELAY, |a| {
            async_unix::connect(h, a, cfg.timeout)
        })
        .await;
        let ((r, w), addr) = won.ok_or_else(|| Error::Config("no address".to_owned()))??;
        Ok((secure(h, r, w, url, cfg).await?, addr))
    })
    .await
}

fn lost(e: Error, sent: bool) -> Error {
    match e {
        Error::Io(_) | Error::Truncated => Error::Closed { sent },
        e => e,
    }
}

async fn exchange(
    rx: &mut In,
    tx: &Out,
    wire: &[u8],
    parser: &mut Parser,
    resp: &mut Response,
) -> Result<(), Error> {
    tx.write(wire).map_err(|e| lost(e, false))?;
    tx.flushed().await.map_err(|e| lost(e, true))?;
    let mut started = false;
    loop {
        if !rx.data().is_empty() {
            started = true;
            let step = parser.feed(rx.data(), resp)?;
            rx.consume(step.used);
            if step.done {
                return if rx.data().is_empty() {
                    Ok(())
                } else {
                    Err(Error::Malformed("bytes after the response"))
                };
            }
        }
        let n = match rx.fill().await {
            Ok(n) => n,
            Err(e) if !started => return Err(lost(e, true)),
            Err(e) => return Err(e),
        };
        if n == 0 {
            if !started {
                return Err(Error::Closed { sent: true });
            }
            parser.eof()?;
            return Ok(());
        }
    }
}

impl Client {
    pub async fn request(&mut self, req: &Request<'_>, resp: &mut Response) -> Result<(), Error> {
        if self.state != Conn::Idle || self.rx.is_eof() {
            self.state = Conn::Dead;
            return Err(Error::Closed { sent: false });
        }
        if !self.rx.data().is_empty() {
            self.state = Conn::Dead;
            return Err(Error::Malformed("bytes before the request"));
        }
        self.scratch.clear();
        encode(req, &self.host, &self.cfg.headers, &mut self.scratch)?;
        self.state = Conn::Dead;
        resp.clear();
        let mut parser = Parser::new(req.method, self.cfg.max_head, self.cfg.max_body);
        let wire = std::mem::take(&mut self.scratch);
        let r = timed(
            &self.h,
            self.cfg.timeout,
            exchange(&mut self.rx, &self.tx, &wire, &mut parser, resp),
        )
        .await;
        self.scratch = wire;
        r?;
        self.state = if parser.keep_alive() {
            Conn::Idle
        } else {
            Conn::Spent
        };
        Ok(())
    }

    pub fn reusable(&self) -> bool {
        self.state == Conn::Idle
    }

    pub async fn close(self) -> Result<(), Error> {
        self.tx.close().await
    }
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Client")
            .field("host", &self.host)
            .field("state", &self.state)
            .field("cfg", &self.cfg)
            .finish_non_exhaustive()
    }
}

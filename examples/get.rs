use std::io::Write;
use std::net::ToSocketAddrs;
use std::num::NonZero;
use std::rc::Rc;

use async_http::{ClientConfig, Header, Method, Request, Response, Url, connect};
use async_ssl::Roots;
use async_unix::{Config, Runtime};
use log_syntax::{Level, display, error, info};
use thread_log::{Log, Text};
use time_ns::{Counter, WallClock};

fn stderr_log() -> Log {
    let capacity = NonZero::new(256).expect("nonzero");
    Log::new(
        WallClock,
        Level::Info,
        capacity,
        vec![Box::new(Text::stderr())],
        |_| {},
    )
    .expect("log")
}

fn fail(log: &Log, step: &str, e: impl std::fmt::Display) -> ! {
    error!(*log, "failed", step = step, error = display(e));
    log.flush();
    std::process::exit(1);
}

fn main() {
    let log = Rc::new(stderr_log());
    let args: Vec<String> = std::env::args().skip(1).collect();
    let head = args.iter().any(|a| a == "--head");
    let Some(raw) = args.iter().find(|a| !a.starts_with("--")) else {
        error!(*log, "usage: get URL [--head]");
        log.flush();
        std::process::exit(2);
    };
    let url = Url::parse(raw).unwrap_or_else(|e| fail(&log, "url", e));
    let addr = (url.host.as_str(), url.port)
        .to_socket_addrs()
        .unwrap_or_else(|e| fail(&log, "resolve", e))
        .next()
        .unwrap_or_else(|| fail(&log, "resolve", "no address"));
    let mut cfg = ClientConfig::new(&Roots::Bundled).unwrap_or_else(|e| fail(&log, "config", e));
    cfg.headers.push(Header::new("user-agent", "async_http"));
    cfg.headers.push(Header::new("accept", "*/*"));
    let mut rt = Runtime::new(&Config::default()).expect("runtime");
    let h = rt.handle();
    let out = rt
        .block_on({
            let log = Rc::clone(&log);
            async move {
                let started = Counter::now();
                let mut c = connect(&h, addr, &url, &cfg).await?;
                let connected = started.elapsed();
                let method = if head { Method::Head } else { Method::Get };
                let mut resp = Response::new();
                c.request(&Request::new(method, &url.target), &mut resp)
                    .await?;
                info!(
                    *log,
                    "response",
                    addr = display(addr),
                    status = resp.status,
                    reason = resp.reason(),
                    length = resp.header("content-length").unwrap_or("-"),
                    body = resp.body.len(),
                    connect_ns = connected.ns(),
                    total_ns = started.elapsed().ns()
                );
                if c.reusable() {
                    c.close().await?;
                }
                Ok::<_, async_http::Error>(resp)
            }
        })
        .expect("runs");
    match out {
        Ok(resp) => {
            log.flush();
            if head {
                println!("{}", resp.header("content-length").unwrap_or("-"));
            } else {
                std::io::stdout().write_all(&resp.body).expect("stdout");
            }
        }
        Err(e) => fail(&log, "request", e),
    }
}

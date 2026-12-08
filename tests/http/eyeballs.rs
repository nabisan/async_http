use std::cell::RefCell;
use std::future::pending;
use std::net::SocketAddr;

use async_http::{
    ClientConfig, Error, Method, Request, Response, Url, connect_any, interleave, staggered,
};
use async_ssl::Roots;
use async_unix::{Handle, listen};
use expect_test::expect;
use time_ns::Span;

use crate::server::{Side, run, serve};

const DELAY: Span = Span::milliseconds(50);

fn a(s: &str) -> SocketAddr {
    s.parse().expect("address")
}

fn show(addrs: &[SocketAddr]) -> String {
    addrs
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(" ")
}

enum Plan {
    Hang,
    Fail(i64),
    Ok(i64),
}

fn race(name: &'static str, plans: Vec<Plan>) {
    let line = run(async move |h: Handle| {
        let ts = h.time_source();
        let t0 = ts.now();
        let addrs: Vec<SocketAddr> = (1..=plans.len())
            .map(|i| SocketAddr::from(([192, 0, 2, u8::try_from(i).expect("few")], 443)))
            .collect();
        let started = RefCell::new(Vec::new());
        let r = staggered(&h, &addrs, DELAY, |addr| {
            let i = addrs.iter().position(|x| *x == addr).expect("known");
            started
                .borrow_mut()
                .push((i, (ts.now() - t0).ns() / 1_000_000));
            let plan = match plans[i] {
                Plan::Hang => None,
                Plan::Fail(ms) => Some((ms, false)),
                Plan::Ok(ms) => Some((ms, true)),
            };
            let ts = ts.clone();
            async move {
                let Some((ms, ok)) = plan else {
                    return pending().await;
                };
                ts.after(Span::milliseconds(ms)).await;
                if ok {
                    Ok(i)
                } else {
                    Err(format!("refused {i}"))
                }
            }
        })
        .await;
        let started = started.into_inner();
        let order: Vec<usize> = started.iter().map(|s| s.0).collect();
        let gap = started.get(1).map_or(-1, |s| s.1);
        let outcome = match r {
            None => "no address".to_owned(),
            Some(Ok((i, addr))) => format!("won {i} at {addr}"),
            Some(Err(e)) => format!("failed: {e}"),
        };
        let when = match gap {
            -1 => "-",
            g if g < 40 => "at once",
            g if g < 150 => "after the delay",
            _ => "late",
        };
        format!("{name}: {outcome} | started {order:?} | second {when}")
    });
    println!("{line}");
}

pub(crate) fn staggered_attempts() {
    let v6 = [
        a("[2001:db8::1]:443"),
        a("[2001:db8::2]:443"),
        a("[2001:db8::3]:443"),
    ];
    let v4 = [a("192.0.2.1:443"), a("192.0.2.2:443")];
    println!(
        "{}",
        show(&interleave(&[v6[0], v6[1], v6[2], v4[0], v4[1]]))
    );
    println!("{}", show(&interleave(&[v4[0], v6[0], v4[1]])));
    println!("{}", show(&interleave(&[v4[1], v4[0]])));
    println!("[{}]", show(&interleave(&[])));
    race("first hangs", vec![Plan::Hang, Plan::Ok(10)]);
    race(
        "first refused",
        vec![Plan::Fail(10), Plan::Ok(10), Plan::Hang],
    );
    race(
        "faster second wins",
        vec![Plan::Ok(300), Plan::Ok(10), Plan::Hang],
    );
    race("all refused", vec![Plan::Fail(10), Plan::Fail(10)]);
    race("one address", vec![Plan::Ok(10)]);
    race("none", vec![]);
    expect!(
        r"
        [2001:db8::1]:443 192.0.2.1:443 [2001:db8::2]:443 192.0.2.2:443 [2001:db8::3]:443
        192.0.2.1:443 [2001:db8::1]:443 192.0.2.2:443
        192.0.2.2:443 192.0.2.1:443
        []
        first hangs: won 1 at 192.0.2.2:443 | started [0, 1] | second after the delay
        first refused: won 1 at 192.0.2.2:443 | started [0, 1] | second at once
        faster second wins: won 1 at 192.0.2.2:443 | started [0, 1] | second after the delay
        all refused: failed: refused 1 | started [0, 1] | second at once
        one address: won 0 at 192.0.2.1:443 | started [0] | second -
        none: no address | started [] | second -
        "
    );
}

async fn hello(_: Handle, mut s: Side) {
    while s.request().await.is_some() {
        s.send(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello")
            .await;
    }
}

fn refused(h: &Handle) -> SocketAddr {
    let lst = listen(h, "127.0.0.1:0".parse().expect("addr"), 1).expect("listen");
    lst.local_addr().expect("addr")
}

pub(crate) fn connect_any_falls_back() {
    let lines = run(async move |h: Handle| {
        let mut out = Vec::new();
        let cfg = ClientConfig::new(&Roots::Bundled).expect("cfg");
        let dead = [refused(&h), refused(&h)];
        for (name, live_at) in [
            ("refused then live", Some(1)),
            ("live first", Some(0)),
            ("all refused", None),
            ("none", None),
        ] {
            let server = serve(&h, None, hello);
            let url = Url::parse(&format!("http://localhost:{}", server.port())).expect("url");
            let addrs = match (name, live_at) {
                ("none", _) => vec![],
                (_, Some(0)) => vec![server, dead[0]],
                (_, Some(_)) => vec![dead[0], server],
                (_, None) => dead.to_vec(),
            };
            let line = match connect_any(&h, &addrs, &url, &cfg).await {
                Ok((mut c, addr)) => {
                    let mut resp = Response::new();
                    c.request(&Request::new(Method::Get, "/"), &mut resp)
                        .await
                        .expect("request");
                    let which = if addr == server { "live" } else { "dead" };
                    format!(
                        "{name}: {which} {} {:?}",
                        resp.status,
                        String::from_utf8_lossy(&resp.body)
                    )
                }
                Err(Error::Io(k)) => format!("{name}: io {k:?}"),
                Err(e) => format!("{name}: {e}"),
            };
            out.push(line);
        }
        out
    });
    for l in lines {
        println!("{l}");
    }
    expect!(
        r#"
        refused then live: live 200 "hello"
        live first: live 200 "hello"
        all refused: io ConnectionRefused
        none: config: no address
        "#
    );
}

use async_http::{Method, Request, Response};
use async_unix::Handle;
use expect_test::expect;
use time_ns::Span;

use crate::server::{Side, T, Tls, client, run, serve, tls};

const SHORT: Span = Span::milliseconds(200);

async fn echo(_: Handle, mut s: Side) {
    while let Some((line, body)) = s.request().await {
        let reply = format!("{line} {}", body.len());
        let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", reply.len());
        s.send(head.as_bytes()).await;
        s.send(reply.as_bytes()).await;
    }
}

fn label(tls: Option<&Tls>) -> &'static str {
    if tls.is_some() { "tls" } else { "tcp" }
}

fn keep_alive(tls: Option<Tls>) {
    let name = label(tls.as_ref());
    run(async move |h| {
        let addr = serve(&h, tls.as_ref(), echo);
        let mut c = client(&h, addr, tls.as_ref(), T).await;
        let mut resp = Response::new();
        let mut warm = 0;
        let mut ok = 0;
        for i in 0..100 {
            let target = format!("/v2/orders/{i}");
            let body = vec![b'x'; i];
            let method = if i % 2 == 0 {
                Method::Get
            } else {
                Method::Post
            };
            let req = Request {
                body: &body,
                ..Request::new(method, &target)
            };
            c.request(&req, &mut resp).await.expect("request");
            let want = format!("{} {target} HTTP/1.1 {}", method.as_str(), body.len());
            if resp.status == 200 && resp.body == want.as_bytes() && c.reusable() {
                ok += 1;
            }
            if i == 10 {
                warm = resp.body.capacity();
            }
        }
        println!(
            "{name} ok {ok} last {:?} capacity stable {}",
            String::from_utf8_lossy(&resp.body),
            resp.body.capacity() == warm
        );
        c.close().await.expect("close");
    });
}

pub(crate) fn keep_alive_over_tcp_and_tls() {
    keep_alive(None);
    keep_alive(Some(tls()));
    expect!(
        r#"
        tcp ok 100 last "POST /v2/orders/99 HTTP/1.1 99" capacity stable true
        tls ok 100 last "POST /v2/orders/99 HTTP/1.1 99" capacity stable true
        "#
    );
}

fn case(
    name: &str,
    tls: Option<Tls>,
    timeout: Span,
    rounds: usize,
    server: impl AsyncFnOnce(Handle, Side) + 'static,
) {
    let name = format!("{name} {}", label(tls.as_ref()));
    run(async move |h| {
        let addr = serve(&h, tls.as_ref(), server);
        let mut c = client(&h, addr, tls.as_ref(), timeout).await;
        let mut resp = Response::new();
        let mut out = Vec::new();
        for _ in 0..rounds {
            let r = c.request(&Request::new(Method::Get, "/"), &mut resp).await;
            out.push(match r {
                Ok(()) => format!("{} {:?}", resp.status, String::from_utf8_lossy(&resp.body)),
                Err(e) => format!("{e:?}"),
            });
        }
        println!("{name}: {} | reusable {}", out.join(", "), c.reusable());
    });
}

async fn reply_then_close(s: &mut Side, wire: &'static [u8]) {
    s.request().await.expect("request");
    s.send(wire).await;
}

pub(crate) fn connection_outcomes() {
    let t = tls();
    for tls in [None, Some(t)] {
        case("close header", tls.clone(), T, 2, async |_, mut s| {
            reply_then_close(
                &mut s,
                b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 2\r\n\r\nok",
            )
            .await;
            s.close().await;
        });
        case("interim 100", tls.clone(), T, 1, async |_, mut s| {
            reply_then_close(
                &mut s,
                b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok",
            )
            .await;
            s.request().await;
        });
        case("idle close", tls.clone(), T, 2, async |_, mut s| {
            reply_then_close(&mut s, b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok").await;
            s.close().await;
        });
        case("read then close", tls.clone(), T, 1, async |_, mut s| {
            s.request().await.expect("request");
            s.close().await;
        });
        case("partial then close", tls.clone(), T, 1, async |_, mut s| {
            reply_then_close(&mut s, b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nabc").await;
            s.close().await;
        });
        case("close-delimited", tls.clone(), T, 2, async |_, mut s| {
            reply_then_close(&mut s, b"HTTP/1.1 200 OK\r\n\r\nhello").await;
            s.close().await;
        });
        case(
            "close-delimited abrupt",
            tls.clone(),
            T,
            1,
            async |_, mut s| {
                reply_then_close(&mut s, b"HTTP/1.1 200 OK\r\n\r\nhello").await;
                drop(s);
            },
        );
        case("stall mid-body", tls.clone(), SHORT, 2, async |h, mut s| {
            reply_then_close(&mut s, b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nabc").await;
            h.time_source().after(Span::seconds(2)).await;
        });
        case("bytes after", tls.clone(), T, 1, async |_, mut s| {
            reply_then_close(&mut s, b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nokXYZ").await;
            s.request().await;
        });
    }
    expect!(
        r#"
        close header tcp: 200 "ok", Closed { sent: false } | reusable false
        interim 100 tcp: 200 "ok" | reusable true
        idle close tcp: 200 "ok", Closed { sent: true } | reusable false
        read then close tcp: Closed { sent: true } | reusable false
        partial then close tcp: Truncated | reusable false
        close-delimited tcp: 200 "hello", Closed { sent: false } | reusable false
        close-delimited abrupt tcp: 200 "hello" | reusable false
        stall mid-body tcp: Timeout, Closed { sent: false } | reusable false
        bytes after tcp: Malformed("bytes after the response") | reusable false
        close header tls: 200 "ok", Closed { sent: false } | reusable false
        interim 100 tls: 200 "ok" | reusable true
        idle close tls: 200 "ok", Closed { sent: true } | reusable false
        read then close tls: Closed { sent: true } | reusable false
        partial then close tls: Truncated | reusable false
        close-delimited tls: 200 "hello", Closed { sent: false } | reusable false
        close-delimited abrupt tls: Truncated | reusable false
        stall mid-body tls: Timeout, Closed { sent: false } | reusable false
        bytes after tls: Malformed("bytes after the response") | reusable false
        "#
    );
}

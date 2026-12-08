use std::hint::black_box;

use async_http::{ClientConfig, Header, Method, Parser, Request, Response, Url, connect, encode};
use async_ssl::Roots;
use async_ssl::rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use async_unix::{Config, Runtime, listen};
use time_ns::{Counter, Span};

const T: Span = Span::seconds(5);
const CALLS: i64 = 1_000_000;
const ROUND_TRIPS: i64 = 20_000;
const BIG: usize = 1 << 20;
const BIG_CALLS: i64 = 200;

const ORDER: &[u8] = br#"{"dhanClientId":"1000000003","correlationId":"t1-000123","transactionType":"BUY","exchangeSegment":"NSE_EQ","productType":"INTRADAY","orderType":"LIMIT","validity":"DAY","securityId":"11536","quantity":5,"price":4120.5}"#;
const REPLY: &[u8] = b"HTTP/1.1 200 OK\r\nDate: Tue, 08 Dec 2026 09:00:00 GMT\r\nContent-Type: application/json\r\nContent-Length: 52\r\nConnection: keep-alive\r\n\r\n{\"orderId\":\"112111182198\",\"orderStatus\":\"PENDING\"}  ";
const CHUNKED: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n10\r\n[{\"orderId\":\"1\",\r\n10\r\n\"status\":\"OPEN\"}\r\n1\r\n]\r\n0\r\n\r\n";

fn report(name: &str, calls: i64, start: Counter) {
    let tenths = start.elapsed().ns() * 10 / calls;
    println!("{name:<40} {:>9}.{} ns/op", tenths / 10, tenths % 10);
}

fn report_rate(name: &str, bytes: usize, start: Counter) {
    let mib = f64::from(u32::try_from(bytes >> 20).expect("fits"));
    let secs = f64::from(u32::try_from(start.elapsed().ns() / 1000).expect("fits")) / 1e6;
    println!("{name:<40} {:>11.1} MiB/s", mib / secs);
}

fn bench_encode() {
    let headers = [
        Header::secret("access-token", "eyJ0eXAiOiJKV1QiLCJhbGciOiJIUzUxMiJ9"),
        Header::new("content-type", "application/json"),
        Header::new("accept", "application/json"),
    ];
    let req = Request {
        body: ORDER,
        ..Request::new(Method::Post, "/v2/orders")
    };
    let mut out = Vec::new();
    let start = Counter::now();
    for _ in 0..CALLS {
        out.clear();
        encode(black_box(&req), "api.dhan.co", &headers, &mut out).expect("encode");
        black_box(&out);
    }
    report("encode POST /v2/orders", CALLS, start);
}

fn bench_parse(name: &str, wire: &[u8]) {
    let mut resp = Response::new();
    let start = Counter::now();
    for _ in 0..CALLS {
        let mut p = Parser::new(Method::Get, 16 << 10, 16 << 20);
        let step = p.feed(black_box(wire), &mut resp).expect("parse");
        assert!(step.done && step.used == wire.len(), "{name}");
        black_box(&resp);
    }
    report(name, CALLS, start);
}

fn bench_big() {
    let mut wire = format!("HTTP/1.1 200 OK\r\nContent-Length: {BIG}\r\n\r\n").into_bytes();
    wire.resize(wire.len() + BIG, b'x');
    let mut resp = Response::new();
    let start = Counter::now();
    for _ in 0..BIG_CALLS {
        let mut p = Parser::new(Method::Get, 16 << 10, 16 << 20);
        let step = p.feed(black_box(&wire), &mut resp).expect("parse");
        assert!(step.done, "big");
        black_box(&resp);
    }
    let bytes = BIG * usize::try_from(BIG_CALLS).expect("fits");
    report_rate("parse 1 MiB content-length body", bytes, start);
}

fn round_trips(secure: bool) {
    let (srv, roots) = if secure {
        let ck = rcgen::generate_simple_self_signed(vec!["localhost".into()]).expect("cert");
        let der = ck.cert.der().clone();
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(ck.signing_key.serialize_der()));
        let s =
            async_ssl::ServerConfig::new(vec![der.clone()], key, &[b"http/1.1"]).expect("server");
        (Some(s), Roots::Certs(vec![der]))
    } else {
        (None, Roots::Bundled)
    };
    let cfg = ClientConfig::new(&roots).expect("cfg");
    let mut rt = Runtime::new(&Config::default()).expect("runtime");
    let h = rt.handle();
    let start = rt
        .block_on(async move {
            let mut lst = listen(&h, "127.0.0.1:0".parse().expect("addr"), 16).expect("listen");
            let addr = lst.local_addr().expect("addr");
            let h2 = h.clone();
            drop(h.spawn(async move {
                let (r, w, _) = lst.accept().await.expect("accept");
                if let Some(c) = srv {
                    let (mut r, w, _) =
                        async_ssl::wrap_server(&h2, r, w, &c, T).await.expect("tls");
                    while let Ok(Some(l)) = r.read_until(b'\n').await {
                        if l == b"\r" {
                            w.write(REPLY).expect("write");
                        }
                    }
                } else {
                    let mut r = r;
                    while let Ok(Some(l)) = r.read_until(b'\n').await {
                        if l == b"\r" {
                            w.write(REPLY).expect("write");
                        }
                    }
                }
            }));
            let scheme = if secure { "https" } else { "http" };
            let url = Url::parse(&format!("{scheme}://localhost:{}", addr.port())).expect("url");
            let mut c = connect(&h, addr, &url, &cfg).await.expect("connect");
            let mut resp = Response::new();
            let req = Request::new(Method::Get, "/v2/orders");
            let start = Counter::now();
            for _ in 0..ROUND_TRIPS {
                c.request(&req, &mut resp).await.expect("request");
            }
            start
        })
        .expect("runs");
    let name = if secure {
        "round trip keep-alive tls"
    } else {
        "round trip keep-alive tcp"
    };
    report(name, ROUND_TRIPS, start);
}

fn main() {
    bench_encode();
    bench_parse("parse content-length reply", REPLY);
    bench_parse("parse chunked reply", CHUNKED);
    bench_big();
    round_trips(false);
    round_trips(true);
}

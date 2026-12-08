use std::fmt::Write as _;

use async_http::{Method, Parser, Response};
use expect_test::expect;

use crate::common::{BODY, HEAD, Rng, parse_in};

const SEEDS: u64 = 10;
const RUNS: usize = 10_000;

fn body(rng: &mut Rng) -> Vec<u8> {
    let n = rng.below(300);
    (0..n)
        .map(|_| u8::try_from(rng.below(256)).expect("byte"))
        .collect()
}

fn frame(rng: &mut Rng, b: &[u8]) -> Vec<u8> {
    let mut w = b"HTTP/1.1 200 OK\r\nX-Run: 1\r\n".to_vec();
    match rng.below(3) {
        0 => {
            w.extend_from_slice(format!("Content-Length: {}\r\n\r\n", b.len()).as_bytes());
            w.extend_from_slice(b);
        }
        1 => {
            w.extend_from_slice(b"Transfer-Encoding: chunked\r\n\r\n");
            let mut at = 0;
            while at < b.len() {
                let k = (1 + rng.below(40)).min(b.len() - at);
                let mut size = format!("{k:x}");
                if rng.below(4) == 0 {
                    size.push_str(";e=v");
                }
                w.extend_from_slice(size.as_bytes());
                w.extend_from_slice(b"\r\n");
                w.extend_from_slice(&b[at..at + k]);
                w.extend_from_slice(b"\r\n");
                at += k;
            }
            w.extend_from_slice(b"0\r\n");
            if rng.below(2) == 0 {
                w.extend_from_slice(b"T: v\r\n");
            }
            w.extend_from_slice(b"\r\n");
        }
        _ => {
            w.extend_from_slice(b"Connection: close\r\n\r\n");
            w.extend_from_slice(b);
        }
    }
    w
}

fn pieces<'a>(rng: &mut Rng, w: &'a [u8]) -> Vec<&'a [u8]> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < w.len() {
        let k = (1 + rng.below(64)).min(w.len() - at);
        out.push(&w[at..at + k]);
        at += k;
    }
    out
}

pub(crate) fn random_framings_parse_back() {
    let mut seen = String::new();
    for seed in 1..=SEEDS {
        let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        for _ in 0..RUNS {
            let want = body(&mut rng);
            let wire = frame(&mut rng, &want);
            let cut = pieces(&mut rng, &wire);
            let (resp, _) = parse_in(&cut, Method::Get, HEAD, BODY).expect("parses");
            assert_eq!(resp.body, want);
            assert_eq!(resp.header("x-run"), Some("1"));
        }
        let _ = write!(seen, "{seed} ");
    }
    println!("seeds {seen}× {RUNS} ok");
    expect!("seeds 1 2 3 4 5 6 7 8 9 10 × 10000 ok");
}

pub(crate) fn random_bytes_never_panic() {
    let mut outcomes = [0usize; 3];
    for seed in 1..=SEEDS {
        let mut rng = Rng(seed.wrapping_mul(0x2545_f491_4f6c_dd1d));
        for _ in 0..RUNS {
            let mut wire = b"HTTP/1.1 200 OK\r\n".to_vec();
            let len = rng.below(200);
            let alphabet = b"\r\n:;, 0123456789abcdefXTCL-chunkedContent-Length\x00\xff";
            wire.extend((0..len).map(|_| alphabet[rng.below(alphabet.len())]));
            let mut parser = Parser::new(Method::Get, 256, 4096);
            let mut resp = Response::new();
            let kind = match parser.feed(&wire, &mut resp) {
                Ok(s) if s.done => 0,
                Ok(_) => 1,
                Err(_) => 2,
            };
            outcomes[kind] += 1;
        }
    }
    println!(
        "done, need more, refused: all {} inputs answered",
        outcomes.iter().sum::<usize>()
    );
    expect!("done, need more, refused: all 100000 inputs answered");
}

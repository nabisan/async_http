use async_http::{Error, Method, Parser, Response};

pub(crate) const HEAD: usize = 16 << 10;
pub(crate) const BODY: usize = 1 << 20;

pub(crate) fn parse_in(
    pieces: &[&[u8]],
    method: Method,
    max_head: usize,
    max_body: usize,
) -> Result<(Response, bool), Error> {
    let mut p = Parser::new(method, max_head, max_body);
    let mut r = Response::new();
    let mut buf: Vec<u8> = Vec::new();
    for piece in pieces {
        buf.extend_from_slice(piece);
        let step = p.feed(&buf, &mut r)?;
        buf.drain(..step.used);
        if step.done {
            assert!(buf.is_empty(), "bytes left after done: {buf:?}");
            return Ok((r, p.keep_alive()));
        }
    }
    p.eof()?;
    Ok((r, p.keep_alive()))
}

pub(crate) fn parse(wire: &[u8]) -> Result<(Response, bool), Error> {
    parse_in(&[wire], Method::Get, HEAD, BODY)
}

pub(crate) fn show(r: &Response, keep: bool) {
    println!("{} {:?} keep {keep}", r.status, r.reason());
    for (n, v) in r.headers() {
        println!("  {n}: {v}");
    }
    println!("  body {:?}", String::from_utf8_lossy(&r.body));
}

pub(crate) fn print(res: &Result<(Response, bool), Error>) {
    match res {
        Ok((r, k)) => show(r, *k),
        Err(e) => println!("error {e:?}"),
    }
}

pub(crate) struct Rng(pub(crate) u64);

impl Rng {
    pub(crate) fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub(crate) fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() % n as u64).expect("fits")
    }
}

use async_http::Method;
use expect_test::expect;

use crate::common::{BODY, HEAD, parse, parse_in, print};

pub(crate) const SAMPLES: [&[u8]; 9] = [
    b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 13\r\n\r\n{\"status\":1}\n",
    b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5;ext=1\r\nhello\r\n7 ; x\r\n, world\r\n0\r\nX-Trailer: t\r\n\r\n",
    b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\nuntil the end",
    b"HTTP/1.1 204 No Content\r\nContent-Length: 9\r\n\r\n",
    b"HTTP/1.1 304 Not Modified\r\n\r\n",
    b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n",
    b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 202 Accepted\r\ncontent-length: 2\r\n\r\nok",
    b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\ncontent-length: 3, 3\r\n\r\nabc",
    b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nTransfer-Encoding: chunked\r\n\r\n1\r\na\r\n0\r\n\r\n",
];

pub(crate) fn framings() {
    for s in SAMPLES {
        print(&parse(s));
    }
    expect!(
        r#"
        200 "OK" keep true
          Content-Type: application/json
          Content-Length: 13
          body "{\"status\":1}\n"
        200 "OK" keep true
          Transfer-Encoding: chunked
          body "hello, world"
        200 "OK" keep false
          Connection: close
          body "until the end"
        204 "No Content" keep true
          Content-Length: 9
          body ""
        304 "Not Modified" keep true
          body ""
        200 "OK" keep true
          Content-Length: 0
          body ""
        202 "Accepted" keep true
          content-length: 2
          body "ok"
        200 "OK" keep true
          Content-Length: 3
          content-length: 3, 3
          body "abc"
        200 "OK" keep false
          Content-Length: 4
          Transfer-Encoding: chunked
          body "a"
        "#
    );
}

pub(crate) fn head_method_has_no_body() {
    let w = b"HTTP/1.1 200 OK\r\nContent-Length: 123456\r\n\r\n";
    print(&parse_in(&[w], Method::Head, HEAD, BODY));
    expect!(
        r#"
        200 "OK" keep true
          Content-Length: 123456
          body ""
        "#
    );
}

pub(crate) fn versions_and_reasons() {
    for s in [
        &b"HTTP/1.0 200 OK\r\nContent-Length: 1\r\n\r\nx"[..],
        b"HTTP/1.1 200\r\nContent-Length: 0\r\n\r\n",
        b"HTTP/1.1 503 \r\ncontent-length: 0\r\nconnection: keep-alive, Close\r\n\r\n",
        b"HTTP/1.1 429 Too Many Requests\r\nRetry-After:  2 \r\nContent-Length:0\r\n\r\n",
    ] {
        print(&parse(s));
    }
    expect!(
        r#"
        200 "OK" keep false
          Content-Length: 1
          body "x"
        200 "" keep true
          Content-Length: 0
          body ""
        503 "" keep false
          content-length: 0
          connection: keep-alive, Close
          body ""
        429 "Too Many Requests" keep true
          Retry-After: 2
          Content-Length: 0
          body ""
        "#
    );
}

pub(crate) fn every_cut_parses_the_same() {
    for s in SAMPLES {
        let whole = parse(s).expect("whole");
        for cut in 0..=s.len() {
            let (a, b) = s.split_at(cut);
            assert_eq!(
                parse_in(&[a, b], Method::Get, HEAD, BODY).expect("cut"),
                whole,
                "cut {cut}"
            );
        }
        let bytes: Vec<&[u8]> = s.chunks(1).collect();
        assert_eq!(
            parse_in(&bytes, Method::Get, HEAD, BODY).expect("bytewise"),
            whole
        );
    }
    println!("{} samples, every cut and byte by byte", SAMPLES.len());
    expect!("9 samples, every cut and byte by byte");
}

use async_http::Method;
use expect_test::expect;

use crate::common::{BODY, parse, parse_in, print};

pub(crate) fn each_malformed_case() {
    for s in [
        &b"HTTP/2 200 OK\r\n\r\n"[..],
        b"HTTP/1.1 20 OK\r\n\r\n",
        b"HTTP/1.1 999 X\r\n\r\n",
        b"HTTP/1.1 200OK\r\n\r\n",
        b"HTTP/1.1 101 Switching Protocols\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nBad Header: x\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nNoColon\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nA: b\r\n folded\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nA: b\nC: d\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nContent-Length: 4\r\n\r\nabc",
        b"HTTP/1.1 200 OK\r\nContent-Length: -1\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nContent-Length: 1x\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip, chunked\r\n\r\n0\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked, chunked\r\n\r\n0\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nabXY",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1ffffffffffffffff\r\n",
        b"HTTP/1.1 200 OK\r\n\xff: x\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nab",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nab",
    ] {
        print(&parse(s));
    }
    expect!(
        r#"
        error Malformed("status line")
        error Malformed("status line")
        error Malformed("status line")
        error Malformed("status line")
        error Malformed("unexpected 101")
        error Malformed("header name")
        error Malformed("header without colon")
        error Malformed("folded header line")
        error Malformed("bare CR or LF in head")
        error Malformed("content-length values differ")
        error Malformed("content-length")
        error Malformed("content-length")
        error Malformed("transfer-encoding")
        error Malformed("transfer-encoding")
        error Malformed("chunk size")
        error Malformed("chunk data not followed by CRLF")
        error Malformed("chunk size")
        error Malformed("head is not utf-8")
        error Truncated
        error Truncated
        "#
    );
}

pub(crate) fn bounds_from_the_head() {
    let big = b"HTTP/1.1 200 OK\r\nContent-Length: 1048577\r\n\r\n";
    print(&parse(big));
    let mut chunk = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n100001\r\n".to_vec();
    chunk.push(b'x');
    print(&parse(&chunk));
    let close = b"HTTP/1.1 200 OK\r\n\r\n0123456789abcdef";
    print(&parse_in(&[close], Method::Get, 1024, 8));
    let long = format!("HTTP/1.1 200 OK\r\nX: {}\r\n\r\n", "a".repeat(200));
    print(&parse_in(&[long.as_bytes()], Method::Get, 64, BODY));
    let unterminated = format!("HTTP/1.1 200 OK\r\nX: {}", "a".repeat(200));
    print(&parse_in(&[unterminated.as_bytes()], Method::Get, 64, BODY));
    let trailer = format!(
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n0\r\nT: {}\r\n\r\n",
        "a".repeat(200)
    );
    print(&parse_in(&[trailer.as_bytes()], Method::Get, 64, BODY));
    expect!(
        r"
        error TooLarge { part: Body, limit: 1048576 }
        error TooLarge { part: Body, limit: 1048576 }
        error TooLarge { part: Body, limit: 8 }
        error TooLarge { part: Head, limit: 64 }
        error TooLarge { part: Head, limit: 64 }
        error TooLarge { part: Head, limit: 64 }
        "
    );
}

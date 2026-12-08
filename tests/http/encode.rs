use async_http::{Error, Header, Method, Request, Url, encode};
use expect_test::expect;

fn wire(req: &Request<'_>, headers: &[Header]) -> Result<String, Error> {
    let mut out = Vec::new();
    encode(req, "api.dhan.co", headers, &mut out)?;
    Ok(String::from_utf8(out)
        .expect("ascii")
        .replace("\r\n", "|\n"))
}

pub(crate) fn get_and_post_bytes() {
    let h = [
        Header::secret("access-token", "eyJ.tok"),
        Header::new("Accept", "application/json"),
    ];
    print!(
        "{}",
        wire(&Request::new(Method::Get, "/v2/positions"), &h).expect("get")
    );
    let body = br#"{"x":1}"#;
    let req = Request {
        headers: &[("Content-Type", "application/json")],
        body,
        ..Request::new(Method::Post, "/v2/orders")
    };
    print!("{}", wire(&req, &h).expect("post"));
    print!(
        "{}",
        wire(&Request::new(Method::Put, "/v2/x?a=1"), &[]).expect("put")
    );
    print!(
        "{}",
        wire(&Request::new(Method::Delete, "/v2/orders/1"), &[]).expect("delete")
    );
    expect!(
        r#"
        GET /v2/positions HTTP/1.1|
        Host: api.dhan.co|
        access-token: eyJ.tok|
        Accept: application/json|
        |
        POST /v2/orders HTTP/1.1|
        Host: api.dhan.co|
        access-token: eyJ.tok|
        Accept: application/json|
        Content-Type: application/json|
        Content-Length: 7|
        |
        {"x":1}PUT /v2/x?a=1 HTTP/1.1|
        Host: api.dhan.co|
        Content-Length: 0|
        |
        DELETE /v2/orders/1 HTTP/1.1|
        Host: api.dhan.co|
        |
        "#
    );
}

pub(crate) fn refuses_before_writing() {
    let cases: [(&str, &[(&str, &str)]); 9] = [
        ("/ok", &[("X-A", "a\r\nInjected: 1")]),
        ("/ok", &[("X-A", "a\nb")]),
        ("/ok", &[("X A", "b")]),
        ("/ok", &[("", "b")]),
        ("/ok", &[("Host", "evil")]),
        ("/ok", &[("content-length", "3")]),
        ("/ok", &[("Transfer-Encoding", "chunked")]),
        ("no-slash", &[]),
        ("/a b", &[]),
    ];
    for (target, headers) in cases {
        let mut out = b"kept".to_vec();
        let req = Request {
            headers,
            ..Request::new(Method::Get, target)
        };
        let r = encode(&req, "h", &[], &mut out);
        println!("{r:?} out {:?}", String::from_utf8_lossy(&out));
    }
    let mut out = Vec::new();
    let r = encode(
        &Request::new(Method::Get, "/ok"),
        "h",
        &[Header::secret("t", "x\ry")],
        &mut out,
    );
    println!("{r:?}");
    expect!(
        r#"
        Err(Config("header X-A: control byte in value")) out "kept"
        Err(Config("header X-A: control byte in value")) out "kept"
        Err(Config("header name \"X A\"")) out "kept"
        Err(Config("header name \"\"")) out "kept"
        Err(Config("header Host is set by the client")) out "kept"
        Err(Config("header content-length is set by the client")) out "kept"
        Err(Config("header Transfer-Encoding is set by the client")) out "kept"
        Err(Config("target \"no-slash\"")) out "kept"
        Err(Config("target \"/a b\"")) out "kept"
        Err(Config("header t: control byte in value"))
        "#
    );
}

pub(crate) fn secret_never_in_debug() {
    let h = vec![
        Header::secret("access-token", "eyJ.SECRET.VALUE"),
        Header::new("a", "b"),
    ];
    let s = format!("{h:?}");
    println!("{s}");
    assert!(!s.contains("SECRET"));
    let cfg = async_http::ClientConfig {
        headers: h,
        ..async_http::ClientConfig::new(&async_ssl::Roots::Bundled).expect("config")
    };
    assert!(!format!("{cfg:?}").contains("SECRET"));
    expect!("[access-token: ***, a: b]");
}

pub(crate) fn url_forms() {
    for s in [
        "https://api.dhan.co/v2/orders",
        "https://api.dhan.co",
        "http://127.0.0.1:8080/x?y=1",
        "https://h?q=1#frag",
        "https://[::1]:8443/p",
        "ftp://h/",
        "https://user@h/",
        "https://:80/",
        "https://h:99999/",
    ] {
        match Url::parse(s) {
            Ok(u) => println!(
                "{s} -> tls {} host {} port {} target {} hosthdr {}",
                u.tls,
                u.host,
                u.port,
                u.target,
                u.host_header()
            ),
            Err(e) => println!("{s} -> {e}"),
        }
    }
    expect!(
        r"
        https://api.dhan.co/v2/orders -> tls true host api.dhan.co port 443 target /v2/orders hosthdr api.dhan.co
        https://api.dhan.co -> tls true host api.dhan.co port 443 target / hosthdr api.dhan.co
        http://127.0.0.1:8080/x?y=1 -> tls false host 127.0.0.1 port 8080 target /x?y=1 hosthdr 127.0.0.1:8080
        https://h?q=1#frag -> tls true host h port 443 target /?q=1 hosthdr h
        https://[::1]:8443/p -> tls true host [::1] port 8443 target /p hosthdr [::1]:8443
        ftp://h/ -> config: url: scheme is not http:// or https://
        https://user@h/ -> config: url: user info is not supported
        https://:80/ -> config: url: empty host
        https://h:99999/ -> config: url: bad port
        "
    );
}

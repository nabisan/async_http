## Unreleased

## Release v0.1.2

- Depend on async_unix v0.3.1 and async_ssl v0.1.1. async_unix v0.3.1 bounds
  an idle wait by the time left to the nearest alarm.

## Release v0.1.1

- `connect_any(h, addrs, url, cfg)` connects to the first of a host's
  addresses to answer (RFC 8305): families interleaved by `interleave`, a
  new attempt every `ATTEMPT_DELAY` (250 ms) or at once when one fails,
  the rest dropped. Returns the client and the address that won. `connect`
  is unchanged.
- `staggered(h, addrs, delay, attempt)`: the same race over any attempt
  future, for transports other than this client's.

## Release v0.1.0

- Initial release: request encoding and an incremental response parser,
  and a client over async_unix and async_ssl.
- Content-length, chunked and close-delimited bodies; 1xx skipped; HEAD,
  204 and 304 have no body.
- Head and body limits checked from the head; a timeout covers each
  request.
- Errors say whether a lost request was sent; no retries.
- Secret headers redacted in Debug output.

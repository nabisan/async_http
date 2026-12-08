## Unreleased

## Release v0.1.0

- Initial release: request encoding and an incremental response parser,
  and a client over async_unix and async_ssl.
- Content-length, chunked and close-delimited bodies; 1xx skipped; HEAD,
  204 and 304 have no body.
- Head and body limits checked from the head; a timeout covers each
  request.
- Errors say whether a lost request was sent; no retries.
- Secret headers redacted in Debug output.

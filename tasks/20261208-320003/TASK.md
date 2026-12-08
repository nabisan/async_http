# Address racing in async_unix

- STATUS: OPEN
- PRIORITY: 50
- TAGS: planned

staggered lives here because the stack pins async_unix v0.2.0. When the
stack moves to async_unix v0.3 and time_ns v0.3, move the race into
async_unix as a connect over many addresses, so async_websocket and the
venue connectors share it, and keep async_http's names as re-exports.

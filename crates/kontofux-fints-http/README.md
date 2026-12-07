# kontofux-fints-http

The default HTTPS transport for the [`kontofux-fints`](https://github.com/kontofux/kontofux-fints/tree/main/crates/kontofux-fints)
client library: one FinTS message out, one back, over TLS, **blocking**.

**Status: implemented**, tested against a local TLS server.
Not yet tried against a real bank.

```rust,ignore
let transport = HttpsTransport::builder("https://fints.beispielbank.invalid/pintan")
    .limits(setup.limits())                     // answers bounded like the engine's messages
    .build()?;
let access = kontofux_fints::blocking::Access::builder(setup, transport).build();
```

## What it promises

- **`https` only**, certificates always checked by the operating system's
  verifier and trust store, TLS 1.2 or 1.3, no early data. No API switches
  the check off. A private server is trusted by adding its root
  (`root_certificate`), or only the added roots (`without_platform_roots`,
  pinning).
- **One `POST` per message**, the message in Base64 without line breaks,
  exactly the header fields `Host`, `User-Agent` (neutral by default),
  `Content-Type: text/plain; charset=US-ASCII`, `Content-Length`,
  `Connection: close`. Answers in Base64 with or without line breaks, with a
  length, chunked or ended by closing.
- **No redirects** (a `3xx` is `Kind::Status`), no cookies, no compression,
  no proxy from the environment, no logging.
- **Bounded**: connect and total timeouts; the head of an answer, and its
  body by the access's `Limits::max_message_len`, while reading.
- **Honest delivery**: `Delivery::NotSent` only when no byte of the request
  can have reached the server (connect, handshake, certificate); everything
  later is `Delivery::Unknown`, so that the driver reports an order in
  doubt instead of sending it twice. The crate documentation has the table.
- **No secrets in `Debug`** or in errors: neither the request (it contains
  the PIN) nor the answer.

## Choices

**TLS: rustls with the platform verifier** (ARCHITECTURE.md §21 item 4). The provider is rustls' default, `aws-lc-rs`: rustls 0.23.48
deprecated its built-in `ring` provider for lacking post-quantum key
exchange, and `aws-lc-rs` offers the hybrid `X25519MLKEM768`, which protects
recorded traffic against later decryption. Its C library `aws-lc-sys` (since
0.4x) is under ISC, Apache-2.0, MIT and BSD-3-Clause terms, compatible with
the family's licence, GPL-3.0-or-later. Building it needs a C compiler (and on
some targets CMake). Logging of rustls is off.

**HTTP: no HTTP crate.** The exchange is one fixed request shape and one
answer, so the crate has its own small HTTP/1.1 client over
`rustls::StreamOwned`, instead of `ureq` 3 with rustls:

| | own client | `ureq` 3 (rustls, platform verifier) |
|---|---|---|
| crates on Linux besides the TLS stack | none | `ureq`, `ureq-proto`, `http`, `httparse`, `base64`, `percent-encoding`, `utf-8`, `log` (about 8) |
| knowing whether a byte of the request left (`NotSent` vs `Unknown`) | exact: the client writes the request itself | must be inferred from error variants that do not promise it |
| total deadline over handshake, send and receive | one deadline, applied to every read and write | global timeout available |
| answer bound before decoding | while reading, for every framing | body reader limit |
| redirects, cookies, proxy from the environment, compression | absent by construction | to be switched off one by one |
| erasing the encoded request (contains the PIN) | the client owns the only buffer | copies inside the library |
| audit surface | a few hundred lines, tested here | a general HTTP client |

The cost is that the crate's own HTTP parsing has to be right; it is small
(status line, header fields, `Content-Length`, chunked, close-delimited),
bounded, and its tests run every framing and failure against a real TLS
server.

**Blocking only.** The async driver takes any `client::Transport`; an async
application builds one on its runtime's HTTP client with the same convention
and the pure `kontofux_fints::transport::http` functions. A proxy (`CONNECT`)
is not supported yet.

## Dependencies

`kontofux-fints` (the transport trait, `Limits`, the Base64 filter),
`rustls` (features `aws_lc_rs`, `prefer-post-quantum`, `std`, `tls12`),
`rustls-platform-verifier`, `zeroize`. Tests: `rcgen`, for a certificate
authority made up in each test run.

Tests (`tests/transport/`) run a TLS server on 127.0.0.1 inside the test
process; nothing leaves the machine. Minimum supported Rust version: 1.85
(edition 2024). No `unsafe`.

## Status and licence

Part of the [kontofux-fints](https://github.com/kontofux/kontofux-fints)
crate family. Pre-release: nothing is published on crates.io yet, and the
library has not yet been used with a real bank. It belongs to the stable
tier of the family (`kontofux-fints` docs/API.md §2): from the first release
on, its public API follows semantic versioning.

Licensed under the GNU General Public License, version 3 or later
(`GPL-3.0-or-later`).

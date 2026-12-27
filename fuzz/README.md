# Fuzz targets

Coverage-guided fuzzing of every reader of untrusted bytes in the
`kontofux-fints` crate family (`crates/kontofux-fints/docs/ARCHITECTURE.md`
§17), with [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) and
libFuzzer. This crate is a workspace of its own, excluded from the family's
workspace: a normal `cargo build` or `cargo test` never sees it.

Invariants checked by every target: no panic (including arithmetic overflow:
cargo-fuzz builds with debug assertions), output within the `Limits` the
target sets, and values that load persist again into the same bytes. Memory
is bounded by libFuzzer's `-rss_limit_mb` and `-malloc_limit_mb`.

| Target | Reader | Input |
|---|---|---|
| `wire_parse` | `v3::wire::parse` [Formals H.1] | a message |
| `http_base64` | `transport::http::decode` and `encode` [PINTAN A], filter function MIM of the Formals data dictionary | an HTTP body |
| `segments` | every segment version of `v3::segment::registry`, tolerant and strict | a message |
| `segment_round_trip` | `registry::round_trip`: strict decode (held to the rules a table enforces only when writing), encode, decode, encode gives the same canonical bytes | a message |
| `writer_text` | `v3::wire::Writer` (`src/writer.rs`): arbitrary text and binary values at arbitrary positions parse back unchanged, without deviations | control byte + value, repeated |
| `pain_writer` | `kontofux_fints_formats::pain001::write`: arbitrary names, texts and amounts; the output is recognised as its schema | up to eight fields separated by `0xFF` |
| `message_read` | `v3::message::read_with` (both modes), `PinTan::open_envelope`, `Frame::contents`, `Incoming::feedback`, `render` | a message |
| `engine_receive` | `Transmit::receive` in 28 states of the golden exchanges (`src/engine/`: anonymous dialog, synchronisation, login with TAN and decoupled, TAN media, accounts, balance, statements and a next page, the list of pending transactions, the recipient accounts, the returnable debits, the trusted payees, the exemption orders, transfer and its TAN, instant, scheduled and batch transfers, standing order creation and list, Verification of Payee) | selector byte, then the answer |
| `rah_open` | `Transmit::receive` of RAH-10 answers (`src/rah.rs`): the encryption envelope and the bank's signature of a login answer from a bank that signs and from one that does not, and the clear-text answer to the first key request with the bank's keys; a transparent stand-in for the cryptography | selector byte, then the answer |
| `persisted` | `AccessState`, `Challenge<Login>`, `Challenge<CreditTransfer>`, `AnyChallenge` `from_bytes`, and the store record via `AccessBuilder::load` (`src/persisted.rs`) | selector byte, then the bytes |
| `matrix_code` | `sca::MatrixCode::decode` (photoTAN container) | the container |
| `mt940` | `kontofux_fints_formats::mt940::read` (MT940 and MT942) and `detect` | a document |
| `camt` | `kontofux_fints_formats::camt::read` (camt.052/053) and `detect` | a document |
| `pain002` | `kontofux_fints_formats::pain002::read` | a document |
| `mt5xx` | `kontofux_fints_formats::{mt535, mt536, mt502, mt513, mt515}::read` (securities) and `detect` | a document |
| `http_response` | the answer reader of `kontofux-fints-http` (status lines, header fields, `Content-Length`, chunked and close-delimited bodies, `MAX_HEAD_LEN`, the body bound) | bound byte, then the answer |
| `keyfile` | `kontofux_fints_keys::KeyFile::unlock` (header, Argon2id parameters, XChaCha20-Poly1305) and the decoder of the decrypted content with the medium it restores (`src/companions.rs`) | selector byte, then the file or content |
| `rah_crypto` | RAH-10 decryption of `kontofux-fints-keys` with a real RSA key: the session key (raw RSA, zero padding) and the message (AES-256-CBC, ZKA padding, which must re-encrypt to the same bytes) | selector byte, then the ciphertext |
| `store_record` | the record file of `kontofux-fints-store-fs`, which must write back into the same bytes | a record file |
| `prepared_order` | `kontofux_fints_banking::PreparedOrder::from_bytes` as every kind of order; an order that reads writes back into bytes that read as the same order (`src/prepared.rs`) | selector byte, then the bytes or a patch of a known-good transfer |

`engine_receive`, `rah_open`, `persisted`, `keyfile` and `rah_crypto` take a selector byte first (modulo the
number of states or kinds). With bit 7 clear the rest of the input is the
answer or the bytes themselves; with bit 7 set it is a patch of the
known-good value of that state (4-byte edits: operation, offset, value; see
`apply_patch` in `src/lib.rs`), which reaches deep states without seeds.
Before the fuzzed request, a target replays the golden exchanges with the
vectors' answers; if one of those fails, the target panics on purpose: the
harness is out of step with the vectors.

## Running

cargo-fuzz needs a nightly toolchain:

```sh
rustup toolchain install nightly --profile minimal
cargo install cargo-fuzz --locked

fuzz/seed.sh                       # corpora from the test vectors
cd fuzz
cargo +nightly fuzz list
cargo +nightly fuzz run engine_receive -- -max_total_time=600 -rss_limit_mb=2048
```

A crash is saved under `fuzz/artifacts/<target>/`; reproduce it with
`cargo +nightly fuzz run <target> fuzz/artifacts/<target>/<file>`, fix it,
and add a regression test next to the code (or to the robustness tests,
`tests/conformance/robustness.rs` of `kontofux-fints` and
`kontofux-fints-formats`, which run mutated vectors in every `cargo test`).

CI runs every target for 60 seconds after each push to `main`, and for 10 minutes each in a
weekly scheduled run (`.github/workflows/ci.yml`, job `fuzz`). The corpora
are kept between runs in the Actions cache, so that each run starts where
the last one ended; `seed.sh` adds the seeds to them every time.

The companion crates' private readers are reached through their hidden
`fuzzing` modules (`#[doc(hidden)]`, not part of their API), which are
compiled in every build so that the normal checks keep them building.

The harness itself is checked on stable:

```sh
cargo test --manifest-path fuzz/Cargo.toml --lib
```

## Corpora

`seed.sh` copies the test vectors of the crates into `fuzz/corpus/<target>/`
(git-ignored, like `fuzz/artifacts/`), so that the vectors are kept only once
in git: raw FinTS messages of `crates/kontofux-fints/tests/vectors` for the
wire, segment and message targets (Base64-encoded for `http_base64`), the
golden answer of every engine state with its selector byte, an empty patch
for every state and kind (of `engine_receive`, `rah_open`, `persisted`,
`keyfile` and `rah_crypto`), a few HTTP answers and a record file, and the
MT940/MT942, camt and pain.002 vectors of `kontofux-fints-formats` and
`kontofux-fints-banking`. Run it again after
vectors change; libFuzzer keeps what it found in the same directories.

Never add recorded bank traffic, real account data or credentials to a
corpus (CONTRIBUTING.md, "Rules").

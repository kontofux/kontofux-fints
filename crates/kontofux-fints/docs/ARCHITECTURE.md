# `kontofux-fints` architecture

This document states the design of the crate family and why it is so. It is not an API
reference: the rustdoc of each item is authoritative for its details, [API.md](API.md) is the
interface concept (stability tiers, the application API of `kontofux-fints-banking`, the
outcome and error model, the shared value types, the driver structure), and
[GUIDE.md](GUIDE.md) shows the tasks of an application with code from compiled examples. Sources
and the facts the design relies on are in [RESEARCH.md](RESEARCH.md); `[R n]` refers to its
numbered facts. What is implemented and released is said in one place: the root `README.md`
("Status") and the root `CHANGELOG.md`, which covers the whole family.

`kontofux-fints` (§16.2) is a Rust-native *client* library for the German online-banking
protocol family HBCI 2.2, FinTS 3.0 and FinTS 4.x. It is a protocol library and nothing else: it
turns typed requests into protocol messages, protocol messages into typed results, and runs the
dialog, security and authentication state machines in between. It owns no files, sockets, threads,
clocks or user interface. Around it sits a small family of crates (§16.1): shared value types,
payload formats, a bank directory, a file store, an HTTPS transport, key files, a test kit, and
the stable application API `kontofux-fints-banking`.

## 1. Position on the design requirements

The design adopts the requirements it was written against, refined where noted: protocol scope
only, payloads outside (§2, §9.3); layers with strict downward dependencies, the protocol layers
a semver-exempt tier (§3); a sans-IO core with one call machine for an async and a blocking driver
(§7, §12); no callbacks, serialisable continuations and application-owned state, with TAN choices
as decisions on the state and a record of orders the drivers always keep (§10, §11); segment and
protocol versions in parallel without a public syntax abstraction before FinTS 4 (§5, §13);
strict output and enumerated tolerance, split into deviations and quirks (§14); type-state and
`#[non_exhaustive]` errors with classification methods (§7, §15.2); security and testing as
requirements (§15, §17); usage sketches that are compiled, running examples (§18); a crate family
in one repository (§16); roadmap and open decisions (§19, §21).

## 2. Scope

In scope: the message syntax (FinTS 3.0 / HBCI 2.2 now, FinTS 4 XML as an extension point);
typed, versioned segments negotiated against the bank parameter data (BPD) and user parameter
data (UPD); the security mechanisms PIN/TAN and RAH-10 with a key file, behind one seam; dialogs;
strong customer authentication (two-step TAN, decoupled approval, TAN media, Verification of
Payee); the standardised business transactions as typed operations; a transport abstraction and
thin drivers; and *when* to persist, which is protocol knowledge, while *where* is the
application's (§11.1).

Out of scope of the core, permanently: persistence itself; user interface and rendering of
flicker codes or photoTAN images; a domain model beyond the protocol (that begins in
`kontofux-fints-banking`); bank directories (§16.7); parsing or producing payload formats (§9.3);
a product registration number, which the application supplies [R 22].

### 2.1 What a consumer has to know about FinTS

| Level | The consumer writes | The consumer has to know |
|---|---|---|
| `kontofux-fints-banking`: the stable application API (API.md §3) | `bank.login`, `bank.balance(&account)`, `bank.transactions(&account, period)`, `bank.prepare_transfer(..)` then `bank.submit(..)` | nothing about segments, versions or document formats; only the inherent points below |
| Operations and drivers of the core (`op`, `client`/`blocking`, `sca`, `state`, `outcome`): stable | `access.execute(&credentials, Balance::of(&account))` | that there is a dialog to open and end, and that statements and transfers are *documents* (camt, MT940, pain.001) the core carries but does not read or write |
| Engine (`dialog`), feature `unstable-protocol` | its own I/O loop around `Transmit` and `receive` | the lock-step exchange |
| Segments and wire (`v3`), feature `unstable-protocol` | segments, raw messages, `op::Custom` | FinTS itself |

What stays visible at every level, because it is inherent to FinTS banking: **setup data** (bank
code, login, the bank's endpoint, the application's product registration [R 22]); **a one-time
setup** per access (synchronise, then choose a TAN method and maybe a medium, §10.2; one-step
banks need neither); **challenges** from any call (§10.1); **state to store** (§11, §10.3,
§11.1); and **honest failure**: the bank's texts are for the user (§8.2), and "the order may or
may not have been executed" is an outcome no layer can turn into a yes or no (§15.2). Everything
else (segment versions, parameter data, message numbers, the envelope, TAN process steps, payee
check plumbing, touchdown points, bank quirks) is the library's.

## 3. Layers

```
 (f) drivers      client (async), blocking         Access over a Transport and a Store; one call machine (driver)
 (e) operations   op                               Balance, Statement, CreditTransfer, …: typed request/response
 (d) dialog       dialog*                          sans-IO engine: Dialog<P>, Transmit<F>, Progress<F>
                  sca, state, outcome, error       Step, Challenge<O>; AccessState; OrderOutcome, Intent; Error
 (c) security     security*, rah**                 the envelope; PIN/TAN and RAH-10 behind one seam
 (b) segments     v3::segment*, v3::message*       one struct per (segment id, version); Family, Catalog
 (a) wire         v3::wire*                        lossless, bounded parser; strict Writer
 neutral          types text* base64 limits payload env trace compat feedback transport setup store

 * public with feature `unstable-protocol`, ** with `unstable-rah`; crate-private without
```

- A layer uses its own layer, the layers below and the neutral modules, never a layer above;
  neutral modules use only each other. `tests/layering.rs` checks this on the source, and that no
  module but `env` reaches the operating system (§7). A crate per layer would let the compiler
  check it at the price of six crates to version; not worth it.
- **Tiers** (API.md §2). What default features make public is stable (semver). The protocol
  internals are public only with `unstable-protocol` (wire, segments, messages, the engine, the
  envelope, `op::Custom`), the RAH-10 medium and its cryptography traits only with
  `unstable-rah`: documented, marked "**Unstable:**", exempt from semver, used by the test kit,
  the key crate, the fuzz targets and tools. The gating keeps the paths, so moving a module between
  tiers is one line. `driver`, `journal`, `persist` and `sealed` are private.
- `rah` is a module of its own beside `security`, so that it has its own feature and can become
  stable after a real-bank run without touching PIN/TAN. `outcome` answers "what happened to my
  order" (§15.2) and holds the record's public types.
- Upward dependencies are inverted: the `Operation` trait belongs to the engine and is used through
  `op`; the operations implement it, and the engine reaches their encoding through a crate-private
  supertrait that also seals it.
- Layers (a) to (e) contain no I/O, clock, randomness, global or thread-local state or logging.
  `#![forbid(unsafe_code)]` holds for the whole family.
- Syntax-specific code lives under `v3` (the delimiter syntax of HBCI 2.2 and FinTS 3.0); what a
  consumer touches is syntax-neutral, with three named exceptions (§13).

## 4. Layer (a): wire syntax (`v3::wire`)

The syntax is small and fully specified [R 1–R 5]: `+` separates data elements, `:` group
elements, `'` ends a segment, `?` escapes, `@len@` introduces `len` raw bytes, text is ISO 8859-1.

- **Lossless.** Every segment keeps its exact bytes; one the typed layer cannot decode stays
  available raw and is persisted unchanged (§11).
- **Tolerant in, strict out.** The parser accepts truncated and untruncated optional elements
  [R 4] and the enumerated deviations of §14.1, reporting each. `Writer` emits one canonical form
  and checks every character against the FinTS character set: no silent replacement anywhere.
- **Zero-copy where it pays.** A parsed message borrows the response buffer (one token arena,
  binary payloads as slices); a payload is copied once, when it leaves the message.
- **Linear and bounded.** One pass, no recursion; every count and length checked against `Limits`
  *before* allocating; `@len@` validated against the remaining input, so a hostile length cannot
  reserve memory; every byte accounted for.
- **Bytes, not strings.** The wire layer never decodes text; the segment layer converts ISO 8859-1.

`Limits` (private fields, getters, `with_*` setters) bounds message length, segments, elements,
binary length, pages, deviations per message and order records (§11.1); its defaults suit real
banks.

## 5. Layer (b): typed segments (`v3::segment`)

### 5.1 One struct per segment version

A segment version is immutable in the standard, so it maps to an immutable type (`HksalV7`, field
by field as in the specification table). The implemented versions of one id form a
`#[non_exhaustive]` family enum with one variant per implemented version (trait `Family`). Both
directions are implemented for every segment: the symmetric codec makes the mock bank and
round-trip tests possible (§17). `Segment` is not sealed, so segments of a banking association can
be defined outside the crate and sent through `op::Custom`.

### 5.2 How segments are defined: a `macro_rules!` table

Each segment is a table, `field: Type [Status Markers*]`, with the specification's status column
(`M`, `C`, `O`) and markers: `secret`, `personal`, `public`, `compressible`, `skippable`,
`tolerated` (§14.1), `truncate`, `nonzero`, `range`. Redaction is the default by type. A const
check refuses a status that contradicts the type. The macro expands to the struct, the `Segment`
impl (one field walk drives both directions, so encode and decode cannot drift), the redacting
`Debug` and a test canary. Rejected: a proc-macro derive (a second crate and `syn`, errors in
generated code) and data files with `build.rs` as in AqBanking and hbci4java (stringly typed, a
build script). Irregular segments (HITANS, HIUPD, the security heads, the secret-carrying
HKPAE/HKTAU/HKTSY) are written by hand rather than growing the macro.

### 5.3 Negotiation

The bank's parameter segments form a `Catalog` (segment id → offered versions → raw parameters,
decoded on demand). An operation sends the highest version the bank offers, this library implements
and no quirk caps (`Catalog::best`); the bank answers in the request's version [R 11]. Older
versions that big banks still offer exclusively are implemented too (HBCI 2.2 and archived PIN/TAN
and CR0540 versions; GUIDE "Bank specifics" names the banks); where an old request has the
elements of a newer one, the operation builds the newer and converts. A version demanding more
than one signature is refused (`PlanCx::version`). UPD permissions are checked before sending.
`state::Capabilities` answers the same questions in banking terms, so a new segment version never
changes the stable API.

## 6. Layer (c): security (`security`, `rah`)

Every authenticated message is wrapped the same way: `HNVSK` (encryption head) and `HNVSD` (the
data: `HNSHK` signature head, the order segments, `HNSHA` signature tail). PIN/TAN uses the same
envelope with placeholder values and carries PIN and TAN in `HNSHA` [R 13].

**The seam, end to end.** One function, `security::select(credentials, method)`, maps the
credentials of a dialog to their mechanism; the engine uses it to seal every request and to open
every answer, so no second place knows PIN/TAN. Sending: the engine numbers the order segments and
the mechanism's `seal` writes head, envelope, signature and tail. Receiving: `v3::message` takes
only the **frame** apart, never the content of `HNVSD`; the engine opens the envelope with the
mechanism selected from the same credentials and only then parses the segments. A message without
envelope (Formals B.7.6) is judged by the mechanism (`ClearText`). Every call that builds a
message takes `&Credentials`, and so does `Transmit::receive`, so a mechanism that decrypts has
its key at hand.

The `Mechanism` trait is sealed: both mechanisms live in this crate; what is implemented outside
is cryptography (§6.1). `Credentials` is defined in `security` and used through `sca` (opaque:
from a PIN, or a key medium with `unstable-rah`). Only current profiles are implemented: PIN/TAN
(one-step `PIN:1`, two-step `PIN:2`) and RAH-10; the retired RDH profiles are not [R 14]. A new
syntax (FinTS 4) brings its own frame reader and keeps the mechanisms.

### 6.1 Credentials, key files (RAH-10), and where a signing device fits

**Profile: RAH-10 only** [HBCI B.1.2, B.1.5; R 14]: the security document allows RAH-7/9 with a
bank signature card (needs a reader, not in scope) and RAH-10 with a password-protected software
key; RDH profiles were withdrawn with their algorithms. The envelope and the rules of the profile
are documented in the module `rah`; RAH-10 is tier 2 (`unstable-rah`) until a run against a real
bank (§21 item 8).

**Cryptography lives in a separate crate.** The core holds the protocol (what is hashed, signed,
encrypted) and no cryptography: `rah` defines two object-safe traits with one method per operation
the specification names (`Cryptography`, `PrivateKey`), and `kontofux-fints-keys` implements them
with RustCrypto. `rsa` 0.10 because its arithmetic is constant-time (fixed for RUSTSEC-2023-0071,
which matters as RAH decrypts a session key on every answer) and it offers the raw operation
RAH-10's zero padding needs; `aws-lc-rs` encrypts only under OAEP or PKCS#1 v1.5 and would need
`unsafe` FFI for the raw one. Not a core feature: RustCrypto needs Rust 1.89, and a separate crate
keeps PIN/TAN builds free of RSA (`deny.toml` admits `rsa` only there). Only the PSS salt comes
from the caller's `Entropy`; key pairs, session keys, RSA blinding and the key file's salt and
nonces always come from the operating system.

**The security medium** (`rah::SecurityMedium`, HBCI B.2.3) is the user's side between messages:
the key pairs, the bank keys the user verified, the signature counter, a staged key change, the
lock, and a `revision()`. Its decisions:

- *Signature ids* belong to the medium. The bank refuses repeats, not gaps, so the copy the
  application writes keeps a reserve ahead of the counter: a crash causes a skip, never a reuse;
  an older copy causes refused double submissions, which `synchronize_signature_id` repairs.
- *Bank keys are trust anchors*: fetched keys become trusted only by the hash of the bank's INI
  letter; later keys only from an answer verified with the trusted signing key.
- *No downgrade*: once the medium knows a bank signing key, every bank message must be signed with
  it, and a message in clear text can end a dialog, never report success; an unauthenticated
  refusal of an order leaves it in doubt.
- *Key change*: new keys are staged and written to the key file **before** the change is sent;
  recovery after a lost answer follows HBCI B.6.2.1 inside `change_keys` only, because refused
  probes count towards the bank's lock.

**The key file** (`kontofux-fints-keys`, its crate documentation has the format) is the family's
own: Argon2id with bounded parameters, XChaCha20-Poly1305 over tagged sections with the header as
associated data, a wrong passphrase and a changed file the same error, secrets erased on drop. The
application owns the file as it owns the state; `kontofux-fints-store-fs::write_private_atomic`
writes it. Key management (`fetch_bank_keys`, `submit_keys`, `synchronize_signature_id`,
`change_keys`, `lock_keys`) runs in dialogs of its own, because the specification allows it only
in separate messages [HBCI B.6.2].

**A key on an external device** (a chip card, RAH-7/9; not planned) cannot be handed to the
engine, because talking to a device is I/O. It fits as a second phase of the request value: the
engine builds the message up to the signature, yields the data to sign, and finishes the message
when given the signature (a challenge's shape, one level down); the drivers would gain a `Signer`
twin beside `Transport` and `Store`. No call changes its parameters. Not modelled either, and
additive: orders that need several signatures (PINTAN B.4.1.2) and unsigned locks.

## 7. Layer (d): the dialog engine (`dialog`)

FinTS is strictly lock-step, and the engine models that with ownership: `Dialog<P>` (phases
`Anonymous`, `Authenticated`) builds a request, a `Transmit<F>` (flows `Open<P>`, `Exec<O>`,
`End<P>`), whose only way forward is `receive(response, keys, &mut state, env)`, yielding
`Progress::Done` or `Progress::Challenge`. `Env` carries timestamp and entropy; the engine has
neither a clock nor randomness of its own.

Guaranteed at compile time: no business order in an anonymous dialog, before opening or after the
end (`end` consumes the dialog); no second request while one is outstanding (`execute` consumes
the dialog, only `receive` gives it back); a challenge is answered only by its own continuation; a
flow that cannot need the user cannot produce a challenge (`Infallible`); a login or
synchronisation cannot be executed inside an open dialog. Checked at run time before sending: a
dialog remembers its access (`AccessId`) and refuses another's continuation or state
(`Error::WrongAccess`); opening checks the preconditions of §10.2.

On failure: an `Err` from `receive` means the dialog is gone or unknown; an error in an answer of
the open dialog comes back *with* the dialog (`Executed::outcome`), usable after a declined order or
TAN and to be ended with `HKEND` otherwise [Formals C.4]; a request refused before sending hands
the dialog back (`Refused`). Every completed flow carries a `Reply` with all return codes.

A `Transmit` is unchanged until `receive` or `transport_failed` consumes it; it may be sent again
only when nothing left the machine (the message number is no protection against double submission
[R 37]), and `unsent` takes back what it was built from. `Transmit::order` is the engine's whole
contribution to storage: it marks the requests whose arrival can execute an order (the order, which
a bank may execute at once with 3076; its TAN; the status request of a decoupled approval), so that
a caller records them before sending (§11.1).

The engine holds no long-lived data (state passed in, credentials borrowed per call). Sans-IO buys
sandboxed parsing of hostile data, deterministic replay of recorded dialogs, and any runtime
(tokio, smol, a glib main loop, threads, a C embedding, WASM) with only the loop of §12.2.

## 8. Neutral building blocks

### 8.1 Identifiers and values (`types`)

Validated newtypes: construction is the only fallible step. The values the formats and the bank
directory need too (`Decimal`, `Currency`, `Amount`, `Iban`, `Bic`, `BankCode`, `Date`, `Time`,
`Timestamp`) are defined once in `kontofux-fints-types` and re-exported (API.md §6): exact decimals,
never `f64`. The FinTS identifiers stay in the core (`UserId`, `CustomerId`, `SystemId`,
`AccountRef`, `TanMethodId`, `TanMediumName`, the application's `OrderRef`, the bank's `OrderId`
and `DocumentId`, `SegmentId`, `Protocol`, …), as do the secrets `Pin` and `Tan` (erased on drop,
no `Display`, `Clone` or public accessor). Personal data has a redacting `Debug`. No third-party
type appears in the public API (each would tie the family's major version to theirs); `serde` is
the one exception, behind a feature.

### 8.2 Return codes (`feedback`)

Every `HIRMG`/`HIRMS` entry is kept [R 9, R 10] (`ReturnCode` with `class()` and the typed
`known()` view, `Feedback`, `FeedbackSet` in wire order). The ranges 09xx, 39xx and 99xx still carry
bank-specific meanings [R 10]; the engine also considers the segment a code refers to, and the raw
code is always there. `Reply<T>` carries the value, every return code, accepted deviations (§14.1),
quirks in effect (§14.2), the touchdown of a cut response (§9.2), the bank's messages (`HIKIM`),
and `Diagnostic`s: what went wrong *beside* a valid result (dialog end failed, store behind, data
incomplete).

## 9. Layer (e): operations (`op`)

### 9.1 Shape

An operation is a plain value describing one business transaction; it implements the engine's
`Operation` trait (§7). The set covers reading (accounts, balances, statements, the bank's list of
pending transactions, electronic statements), payments (single, instant, internal, scheduled, batch, standing orders, SEPA direct debits CORE
and B2B, with their listings, changes and deletions; the payer's return of a debit), the user's trusted payees and exemption orders, the securities business [Messages C.4],
PIN and TAN-media management, and `Custom` (tier 2); `op`'s rustdoc is the list.

- Operations that name an account accept `&Account` (from the bank) or an `AccountRef`. A single
  order checks the facts its document's writer stated (one transaction; an execution date exactly
  where the segment has one).
- Order operations take an optional application reference (`with_reference(OrderRef)`), never
  sent; the engine attaches it to every request and challenge of the order (§11.1).
- `Operation` is sealed because a suspended operation must be restorable from bytes (§10.3). The
  open door is `Custom<Req: Segment>`: any segment through the full dialog, security and SCA
  machinery, always treated as an order, its persisted challenge naming the segment and version.
- One call is one order segment (plus the `HKTAN` and `HKVPP` the engine adds). Several orders in
  one message [R 37] are not planned: they complicate every error and SCA path, and most banks
  allow one order needing a TAN per message.
- A confirmation the bank asks for (securities, 3060) is a new order, not an engine step (§19.1).
- **A read nobody waits for must not reach the user's phone.** Only a request with `HKTAN` can make
  the bank ask for a TAN or an approval. `PendingTransactions::without_tan` (`Plan::unattended`), also
  on `RecipientAccounts`, `StandingOrders`, `ScheduledTransfers` and `InstantStatus`, is
  refused before sending where it would carry one (`NotOffered::AuthenticationRequired`), and not
  repeated with one after a 9075 against `HIPINS` (§14.2), so it never returns a challenge.

### 9.2 Pagination

A bank may cut a response and return a touchdown point with 3040; the client repeats the request
with it in the same dialog [R 7]. A page is an ordinary reply with a touchdown; a paged operation
knows how to continue (`Paged::continue_from`). The drivers' `Pages` wrap the loop (blocking: an
`Iterator`; async: an inherent `next()`, as `Stream` is not in `std`), bounded by
`Limits::max_pages`; an error is yielded once and ends the pages, and only the answer to a
challenge continues them. `op::PageCursor` serves callers that spread the pages over calls of
their own, as the facade does. MT940 fragments may be cut anywhere and are concatenated; camt
pages carry complete documents and must not be joined (`op::Booked`, `op::StatementCollector`). A
`Statement` names the camt versions the application reads; without them camt is not requested. The
pending transactions a bank lists on request only (`HKVMK`, `op::PendingTransactions`) are one
MT942, joined likewise; the request names one account, never "Alle Konten", because `HIVMK` does
not say whose items it holds.

### 9.3 Payload formats stay outside the core (`payload`)

Statements (MT940/MT942, camt.052/053/054), transfers (pain.001), debits (pain.008), payee reports
(pain.002) and securities (MT 5xx) are *transparent data* governed by their own standards [R 5]. A
`Payload` is bytes plus a `PayloadFormat`; a `SepaDocument` is a pain document with its descriptor
and the facts its writer states (sum, number of transactions, debit scheme), which the order
checks together with the descriptor against what the bank accepts. The core reads no XML.

`kontofux-fints-formats` reads and writes the documents and has **no dependency on the core** by
default; its feature `kontofux-fints` adds `bridge`, which reads a `Payload` by its tag, picks a
pain schema from the bank's descriptors and wraps a written document under the bank's spelling of
the schema. The dependency points from the formats to the protocol so that the core stays small,
the formats stay usable without FinTS, and feature unification cannot give every core user an XML
stack. A separate crate rather than a feature: other release cycles (ISO 20022, SWIFT), an XML
parser, a smaller attack surface for the protocol core. The control flow never needs the formats:
Verification of Payee is steered by return codes alone [R 20].

## 10. Strong customer authentication without callbacks (`sca`)

### 10.1 Steps and challenges

Any call that reaches the bank can end in a demand on the user. The library returns it as a value
and stops: `Step<D, O>` is `Done(D)` or `Challenge(Challenge<O>)`, and `Challenge` is `Tan`,
`Decoupled` or `Payee` (`#[non_exhaustive]`). The answer methods consume the challenge and return a
`Resume<O>`, so a TAN cannot be given to a decoupled challenge and a challenge cannot be answered
twice in one process. GUIDE "Challenges" shows how to present each kind. The protocol mapping
[R 15–R 21]:

- **TAN** (process variant 2): 0030 with `HITAN`; the answer is `HKTAN` process step 2.
- **Decoupled** (`HKTAN` 7): 3955, then `poll` sends process step S while 3956 says pending. Polls
  are counted against the bank's maximum (exceeding it may count as a wrong TAN [R 18]); the
  library reports wait times and never sleeps.
- **Verification of Payee**: order, `HKVPP` and `HKTAN` go out together. 3091 needs no decision;
  3945 voids the `HKTAN` and yields `Payee`, whose `confirm` resubmits the *identical* order with
  `HKVPA`; 3093 is `PayeeStatus::Pending`, with a result the bank names already in
  `PayeeCheck::interim`, which steers nothing. A batch may waive the check (`HKVOO`) where allowed
  [VOP C.10.7.2].
- **Exemption**: 3076; the step is `Done`.
- **Cancel** sends nothing (`Error::Cancelled`). A cancelled **decoupled** approval of an order
  only stops polling: the user may have approved, and whether a bank executes on that alone is not
  specified [PINTAN B.4.2.2], so the order is recorded as in doubt (§11.1), and the call returns
  `Error::InDoubt` (`ChallengeDropped`): the error and the record always agree.

### 10.2 Choosing a TAN method is a decision, not a continuation

The method is fixed for a whole dialog in its first message [R 16], so a "choose a method"
continuation could only close the dialog. The choice is data on the state, made between dialogs:
`AccessState` lists the methods, says whether a medium is required, and records the user's choice
(`select_tan_method`, `select_tan_medium`: validated, no I/O). Opening a dialog without a required
step fails before any I/O with `Error::Setup`. When exactly one two-step method is allowed,
synchronisation selects it.

- **One-step banks** run every dialog with security function 999, `PIN:1` and no `HKTAN`
  (`AccessState::uses_one_step()`); nothing is chosen.
- **No 3920**: banks that do not answer a personalised dialog with 999 list no allowed methods; the
  state offers the BPD's methods, unconfirmed (`TanMethod::is_confirmed`).
- The `HKTAN` version is the newest `HITANS` describing the chosen method within the quirk caps.
- **TAN media.** The list (`HKTAB`) seems to need the dialog that cannot be opened without a
  medium; the standard gives it a dialog of its own [R 35], and so does the library
  (`list_tan_media`). With a medium chosen it is an ordinary operation.

### 10.3 Continuations survive a restart

`to_bytes` captures what is needed to go on: the dialog (id, next message number, TAN method) and
its access, the order reference, the prompt, the poll count and, for Verification of Payee, the
original order segment, which must be resubmitted unchanged [R 19]. No PIN, no TAN; payment data,
so redacted in `Debug`. `Challenge::<O>::from_bytes` or `AnyChallenge::from_bytes` restores it;
another access's setup is `Error::WrongAccess`. The bytes are parsed as untrusted input but are not
authenticated: integrity at rest is the application's.

Stored bytes are a copy the type system cannot see: a stale copy answered again is sent again, and
only the bank's once-only order reference prevents a second execution. A driver's record closes
this gap: the stored challenge leaves the record in the same write that records its answer as
about to be sent (§11.1).

A continuation is only as durable as the bank makes it. If the dialog timed out, the answer
continues in a new dialog where `HITANS` permits it ("TAN Zeit- und Dialogbezug" 2 or 3 [R 17];
never for a login; `Dialog::continue_in`, done by the drivers' `resume`). Otherwise the result is
`Error::DialogGone` when the refused message carried the authorisation (nothing authorised), and
`Error::InDoubt` for a refused status request of a decoupled approval. A refused PIN is never
given again, and the answer for a PIN change or a lock is never given again in a new dialog: that
dialog would open with a PIN the bank may have replaced or locked with the first answer. Nor is
one for lifting a lock: only a dialog of its own admits the locked PIN [PINTAN C.2.3].

A PIN change or a lock whose refusal rests on a 9800 for the message alone is `Error::InDoubt`
(`AnswerOpen`, with the refusal as its cause), for the message with the order as for its TAN: 9800
says that the bank ended the dialog [Formals C.1, Codes B.4], not that it processed nothing, and an
application told "not executed" would use up attempts with a PIN that no longer holds. Any other
error, for the message, the order, its `HKTAN`, the TAN or the signature, refuses it for certain.

## 11. Long-lived state (`state`)

Everything the library learns and needs again is one value, `AccessState`: its access, BPD and UPD
with their age, the system id, the negotiated protocol, the TAN methods and the user's choices, and
learned behaviour (`ObservedBehaviour`, §14.2); `capabilities()` answers what the bank offers in
banking terms. The library never reads or writes a file: without a store the application compares
`revision()` (an in-memory counter) with what it last stored and persists `to_bytes()`; with a
store the driver does that (§11.1).

Encoding and stability contract (`persist`):

1. The encoding is the library's own, not a serde derive whose layout would change with a
   refactoring: magic `HBCI`, kind (state, challenge, record), format version, length, tagged
   length-prefixed sections, CRC-32. A value cut anywhere is refused as truncated, a changed byte
   as corrupt.
2. BPD and UPD sections hold the **original segment bytes** and are decoded on load, so a newer
   library understands segments an older one could only preserve, without contacting the bank.
3. A released format is frozen and covered by golden files; every release reads every format of
   an earlier release of the same major version. Unreleased, only the current format is read, and
   it is frozen with the first release.
4. State written by a newer release of the same format works (unknown sections are kept and written
   back); otherwise `StateError::TooNew`, never a silent partial load.
5. The state is a cache plus the system id; losing it is recoverable by synchronising again.
   Parameter data older than `Setup::max_parameter_age_days` are fetched again;
   `refresh_parameters` asks at once.
6. It holds no secrets; it does hold personal data, which the application encrypts at rest.
7. A state records its access (`AccessId`: bank code, user id, customer id); used with another
   access it is refused with `Error::WrongAccess` before any I/O, so one bank's system id and
   parameters are never sent to, or trusted for, another.
8. Loading is bounded: at most 64 MiB and 1 024 sections, lengths checked before copying.
9. Whatever an answer of the bank leaves in a state or a challenge loads again. A value the bank
   assigned and the client echoes (the system id, the dialog id, the name of the chosen TAN medium)
   is kept as the tolerant reading left it (§14.1), also padded, with a control character or longer
   than its format, and is read back under that rule, not under the stricter one of its
   constructor; parameter data are decoded under the limits they were accepted with.

With the `serde` feature, persisted values implement `Serialize`/`Deserialize` as these bytes.

### 11.1 Storage: the record of the drivers (`store`)

Handing out bytes leaves three things to the application that are easy to get wrong: saving the
state wherever it changed, saving a challenge *before* the user sees it, and remembering that a
payment was sent when the answer never came. The third cannot be done from outside, because only
the driver knows the moment between "built" and "sent". So a driver **always** keeps a record of
its access and persists it itself: in the store it is given, or in a `MemoryStore` for the life of
the process (API.md §4.1). The engine stores nothing.

A store is a compare-and-swap register of one opaque byte string per access (`load`, and
`replace(access, expected generation, record)`, which fails with `Kind::Conflict` if the store
holds another generation). The record holds together: the access; the state; at most one pending
challenge; one **intent** per request that may have executed an order and has no definite outcome
(kind, stage, dialog, message number, time, the application's `OrderRef`, the reason for doubt);
one entry per order the bank **accepted** and the application has not acknowledged. One value is
the answer to how they stay consistent: no write changes one without the others. An intent names
no payee and no amount; the application's `OrderRef`, which the engine puts on every request and
challenge of the order, ties it to the payment.

**Consistency rules.** A record or state of another access is refused at load (`WrongAccess`).
Every replacement names the generation it replaces, so a stale second writer fails with
`Conflict` instead of overwriting. Memory is always at least as new as the store: a failed write is
kept (`Access::unsaved`), noted on the reply (`Diagnostic::NotSaved`) and retried at every later
persistence point and by `Access::save`. No PIN, TAN or key is in a record.

**Persistence points**, in one exchange of the call machine (`driver::exchange`, §12.2):

1. *Before a request that may execute an order is handed to the transport* (`Transmit::order()`):
   the intent is added, the stored challenge it answers is removed, the record is written. **If that
   write fails, the request is not sent** (`Error::Store`; the dialog or challenge is handed back).
   One exception: the status request of a decoupled approval the record holds. Until its write is
   stored, the store still holds that approval (or the intent of the order it continues), and an
   approval given up unanswered becomes an order in doubt (row 13a); so the write is best effort,
   a failure is kept as in step 2 and the request is sent. A long approval therefore costs no
   durable write per poll.
2. *After every answer, before anything is returned:* one write with the new state, the new
   challenge if any, and without the intent if the outcome is definite (a result, a challenge, or
   an error whose `order_fate()` is `NotExecuted`); an **accepted** order (a code that says so)
   moves to the accepted orders in the same write. After any other error the intent **stays**.
3. *On `Delivery::NotSent`* the intent is removed and the challenge restored; on `Unknown` it
   stays, reason `NoAnswer`.
4. *Before a call returns*, whatever is still unwritten.

A failure in steps 2 to 4 never turns a bank answer into an error. A pending challenge leaves the
record by one function (`Journal::release`); every reason but an answer turns a decoupled approval
of an order into an order in doubt (`DoubtReason::ChallengeDropped`) in the same write. An accepted order stays in `Access::accepted_orders` until `Access::acknowledge`, because
clearing it at once would leave a gap before the application has stored the receipt.

**Capacity (§21 item 19).** The record never drops an order. Accepted orders and
orders in doubt together are bounded by `Limits::max_order_records` (default 32): at the limit a
new order is refused before anything is sent (`Error::OrdersUnsettled`, `Remedy::Settle`) until
the application acknowledges or resolves. Reads and answers to challenges are never refused.

At the start of a run, for each payment it had begun, an application looks the reference up:

| The reference is found in | Meaning | Do |
|---|---|---|
| `orders_in_doubt` | may or may not have been executed | the user checks the account; then `resolve` |
| `accepted_orders` | the bank accepted it | book it; then `acknowledge` |
| `pending_challenge().reference()` | waiting for the user | resume, or `discard_challenge` |
| none of them | not executed: never sent, declined, cancelled or expired | may be submitted again |

**Failure matrix.** One payment with a TAN, from `execute` to the receipt. "Store" is what the
record holds after the crash or failure; "restart" is what `load` shows a new process.

| # | What happens | Store | The caller sees now | After a restart |
|---|---|---|---|---|
| 1 | crash before the intent is written | old record | – | nothing pending; not sent |
| 2 | the intent cannot be written | old record | `Error::Store`, dialog open, nothing sent | as 1 |
| 3 | crash after the intent is written, before or while sending | intent | – | **order in doubt** (maybe a false alarm, on the safe side) |
| 4 | transport: `NotSent` | intent removed (if that write fails: as 3) | `Error::Transport`, retryable, dialog open | nothing pending |
| 5 | transport: `Unknown` | intent | `Error::InDoubt` | **order in doubt** |
| 6 | answer arrives, crash before the write | intent, old state | – | **order in doubt**; a challenge in the answer is lost, so the order is never authorised |
| 7 | answer is a challenge; written | challenge, new state, no intent | `Step::Challenge` | pending challenge |
| 8 | answer is a challenge; the write fails | intent, old state | `Step::Challenge`, `unsaved()` set | as 6 if the process ends before a later write succeeds |
| 9 | the user answers; the intent cannot be written | challenge | the same challenge, `not_sent()` is `Error::Store` | pending challenge |
| 9a | a status request of a recorded approval; its write fails | the approval (or the order's intent) | the request is sent; `unsaved()` set | as 7 or 3: **order in doubt** once the approval is given up |
| 10 | answer sent; crash, or transport `Unknown` | intent, no challenge | `Error::InDoubt` | **order in doubt**; the answered challenge is gone on purpose |
| 11 | bank: accepted; written | new state, accepted order | `Step::Done(receipt)` | **accepted order** until acknowledged |
| 11a | the application acknowledges; written | no accepted order | `Ok(true)` | nothing pending |
| 11b | the application acknowledges; the write fails | accepted order | `Error::Store` | accepted order, acknowledged again harmlessly |
| 12 | bank: accepted; the write fails | intent | `Step::Done` with `Diagnostic::NotSaved` | **order in doubt**, although executed |
| 13 | bank: declined, or a TAN or payee challenge cancelled | no intent, no challenge | `Error::Rejected` / `Error::Cancelled` | nothing pending |
| 13a | a decoupled approval is cancelled, discarded or replaced | intent (`ChallengeDropped`) | `Error::InDoubt` (cancelled) | **order in doubt** |
| 13b | the answer leaves the order open (9000, no accepting code, a refused status request) | intent | `Error::InDoubt` | **order in doubt** |
| 13c | the record is full | unchanged | `Error::OrdersUnsettled`, nothing sent | as before |
| 14 | the answer cannot be read | intent | `Error::InDoubt` (`UnreadableAnswer`) | **order in doubt** |
| 14a | the async future is dropped while the order is on its way | intent (`Interrupted`) | – | **order in doubt** |
| 15 | another writer replaced the record | the other's record | `Error::Store` (`Conflict`) before an order, `NotSaved` after an answer | the other's record, which contains this writer's intent |
| 16 | a write fails although the store applied it (directory flush after the rename; a dropped async write) | the new record | as rows 2, 8 or 12; later writes fail with `Conflict` until loaded again | at worst an intent for an order not sent |
| 17 | the record is damaged, or another access's | unchanged | `load` fails; nothing sent | the same until the application removes or restores it (its orders in doubt go with it: tell the user) |
| 17a | the record is intact, its pending challenge is not | unchanged until the next write | `load` succeeds; `damaged_challenge()` reports it | **order in doubt** if the challenge suspended an order |

Read as a whole, every failure leaves the store on the conservative side: an order may be reported
in doubt that was not sent (rows 3, 4, 16) or was completed (6, 12), and a challenge may be lost so
that its order is never authorised (6, 8). What cannot happen is an order that may have been
executed and of which the store knows nothing. The clock only stamps an intent for display. The
guarantee is as good as the store's `replace` (success before durability weakens row 3). Only
the writes this argument rests on must be durable at once, and each write says so
(`store::Durability::Required`: the write-ahead intent, rows 3 and 4, except before the status
request of a recorded approval, row 9a, and what the application asks for); losing any other write in a crash only moves the record further to the conservative
side, so a store may defer those. The
generation detects a second writer, not a record deleted and created again; without an application
store the record lives in memory, so a crash leaves no trace.

The reference file store is `kontofux-fints-store-fs` (§16.1); with a database the two methods are
a table and `UPDATE … WHERE generation = ?`.

## 12. Layer (f): transport and drivers

### 12.1 Transport

A transport moves one message to the bank and returns one, as raw FinTS bytes; the carrier
encoding (base64 over HTTPS POST [R 12]) is the transport's, with the pure `transport::http`
functions so that custom transports agree. `client::Transport` and `blocking::Transport` are twins;
their contract is in the rustdoc and checked by the test kit's `contract::transport_contract`.

- `async fn` in traits needs no runtime; the future has no `Send` bound (single-threaded executors
  and WASM work), and with a `Send` transport the driver's futures are `Send` (§12.3). For
  transports chosen at run time the blocking trait is dyn-compatible; the async side has
  `BoxTransport` and the hand-implemented `DynTransport` (boxed `Send` futures), because stable
  Rust cannot yet name a generic transport's future in a bound.
- One concrete error type (`transport::Error` with `Kind` and `Delivery`) keeps signatures free of
  an error parameter. After `Delivery::NotSent` nothing is lost (dialog as it was, message number
  unconsumed, the call can be made again); after `Unknown` an order becomes `Error::InDoubt`
  instead of a blind retry. A transport says `NotSent` only when it is certain.
- The transport owns timeouts and cancellation; it must not log the request (it holds the PIN).

### 12.2 Drivers

An `Access` owns its one dialog, and both drivers step one crate-private sans-IO **call machine**
(`driver::Machine`; API.md §7). Every call is a computation of the machine (`driver::calls`) that
returns `Next`: its result, or one effect (send this request, write this record) with the
continuation that takes the effect's result. `client::Access` and `blocking::Access` each perform
the effects in a loop of a dozen lines, the only code that differs between them. The decisions
(where the dialog goes, what a failed write means, what the record says about an order) are
written once and unit-tested with scripted effects (`driver::tests`); `tests/api/parity.rs` checks
that both drivers send the same messages and write the same records.

| Guarantee | How it holds |
|---|---|
| No second request while one is outstanding | every call takes `&mut Access`; the dialog is taken out of the slot during a request |
| A challenge is answered only by its continuation | the slot is Closed, Open, or Suspended by a challenge the application holds; `resume` admits that challenge's answer or, with no dialog open, a challenge loaded from bytes; anything else is `Error::Busy` before anything is sent |
| State and continuations only with their own access | `Error::WrongAccess` (§7, §11) |
| One open dialog per access | a call that opens one (`open`, `synchronize`, `list_tan_media`, `manage`, `fetch_bank_parameters`, the key calls) needs the slot closed |

- **Errors and the dialog.** After an order or TAN the bank declined and after every request not
  sent, the dialog is open as before; after anything else a dialog still open at the bank is ended
  (`HKEND`) and the slot closed (`Error::dialog()`).
- **A PIN the bank may not accept signs nothing.** After a PIN change, a lock or the lifting of a
  lock in doubt (a cancelled approval of one included), after a confirmed lock and after the
  cancelled TAN for lifting one, the slot is closed without `HKEND` and the bank times the dialog
  out: every message signed with that PIN could count towards the lock.
- **A request that never left** costs nothing (`Transmit::unsent`): `execute` keeps the dialog
  with its message number unconsumed; an answer to a challenge comes back as the same challenge
  with `Challenge::not_sent()` set.
- **Dialogs of their own** (`synchronize`, `list_tan_media`, `manage`, `fetch_bank_parameters`)
  always end their dialog, also after a challenge, after a PIN change with the new PIN (but see
  above). If only the end failed, the result stands with `Diagnostic::DialogEnd`.
- **Dropping a future** in flight drops the dialog; an order's intent stays as
  `DoubtReason::Interrupted`. There is no async `Drop`: an access dropped with an open dialog
  leaves it to time out.
- **One open dialog per access** is deliberate and liftable (§21 item 13): parallel dialogs of one
  system id are not verified, and a second dialog would make "the pending challenge" ambiguous.

`Setup` carries only non-secret configuration: bank code, user id, optional customer id (together
the `AccessId`), the application's mandatory `Product`, language, an optional pinned protocol,
parameter age, `Limits`, conformance mode and quirk table. `Clock` and `Entropy` default to the
system clock and OS entropy (feature `getrandom`); without it the builder cannot be finished
without `.entropy(..)` (a type parameter records it), so forgetting it is a compile error.
`Entropy` is a CSPRNG by contract; the test kit's deterministic source is named
`InsecureCountingEntropy`.

### 12.3 `Send` and `Sync`

| Type | `Send` | `Sync` |
|---|---|---|
| Engine values: `Dialog<P>`, `Transmit<F>`, `Progress<F>`, `Opened<P>`, `Executed<O>` | yes | yes |
| `AccessState`, `Setup`, `Challenge<O>`, `Resume<O>`, `AnyChallenge`, `Step<D, O>` (for such `D`) | yes | yes |
| `DialogState`, `Reply<T>` (for such `T`), `Error`, `Pin`, `Tan` | yes | yes |
| `Access<T, S>` | if `T` and `S` are | no: used through `&mut`, one call at a time |
| `Credentials`, `Intent`, `OrderRef`, `store::Record`, `store::Error` | yes | yes |
| Futures of `client::Access` | if `T`, `S` and the futures of their methods are | – |

Operation outputs must be `Send + Sync`, clocks `Send + Sync`, entropy sources and trace sinks
`Send`, so that every access is `Send` without a type parameter per component.
`tests/auto_traits.rs` asserts every "yes" and "if" of this table at compile time, including the
futures for a plain `Send` transport and for `Box<dyn DynTransport + Send>`.

## 13. Protocol versions in parallel

| Axis | Mechanism | Adding one is |
|---|---|---|
| Segment version | new struct, new family variant, mapping in the operation | a minor release; operations and `Capabilities` unchanged |
| Business transaction | new sealed `Operation` type; `Custom` until then | a minor release |
| Protocol version | `#[non_exhaustive] enum Protocol { Hbci220, FinTs300, FinTs410 }`, a syntax module per family | a minor release |

HBCI 2.2 and FinTS 3.0 share the delimiter syntax, so `v3` serves both; the engine picks the highest
version both sides implement from `HIBPA` [R 8], and `Setup` can pin one. FinTS 4.x replaces the
syntax with XML and keeps the concepts; it would get a sibling `v4` behind a feature (`fints4`).
Until then the engine dispatches on `Protocol` through a private trait with one implementation: an
abstraction drawn from one implementation is a guess, and FinTS 4 has no known deployments [R 24].
Three items are tied to `v3` on purpose and would get `v4` siblings: `op::Custom` with `RawReply`,
`BankParameters::catalog()` (both tier 2), and segment ids and element positions in diagnostics.

Semver policy (API.md §2): tier 1 follows semver (before 1.0 a minor release may break, with an
entry in the root `CHANGELOG.md`); tier 2 may change in any release, which is why the segment
structs, which mirror the standard and will need corrections after real traffic, are not stable. Enums that can grow are
`#[non_exhaustive]`; structs that can grow have private fields and accessors; closed traits are
sealed; the traits an application implements (`Transport`, `DynTransport`, `Store`, `DynStore`,
`Clock`, `Entropy`, `TraceSink`) only gain items with defaults. New codes, deviations, quirks,
segment versions, operations and protocols are minor releases; the persisted formats are versioned
apart from the API (§11); an MSRV increase is a minor release. CI keeps a `cargo public-api`
snapshot of each stable crate and runs `cargo semver-checks` against the previous release tag.

## 14. Standards first, tolerant by design (`compat`)

### 14.1 Deviations: tolerance when reading

A *deviation* is a named, documented way in which received data may differ from the standard and
still be understood: `DeviationKind` lists them (malformed sizes, numbering and references, length
and character errors, UTF-8 in text, trailing bytes, undecodable segments, unknown or padded code
values, unescaped characters, compressed repetitions, missing mandatory elements, violated rules,
unreadable entries, non-canonical numbers). A `Deviation` has a kind and an opaque `Location`; at
most `Limits::max_deviations` are collected per message. `Conformance::Tolerant` (the default)
accepts and reports each in `Reply::deviations` (and in the error, if the operation fails);
`Strict` refuses each and is for the test kit and the library's own output. Anything not on the
list is an error in both modes: tolerance is enumerated, never open-ended
(`tests/conformance/segments/tolerance.rs`, `tests/api/tolerance.rs`).

A return code without text or in a segment that does not decode still gives its code; a code
outside its list is the list's `Other(raw)` variant (a `closed` list has none); a data segment
without its reference is the answer of the request's one business transaction; values the client
echoes (touchdown, ids, the order reference) are read byte for byte and written back unchanged. A
repetition marked `skippable` leaves out an unreadable entry instead of failing the segment; one
marked `compressible` accepts fewer repetitions only where the value cannot be read as another
repetition. Data that is not all the bank holds is never returned as complete: entries left out
and a 3040 without continuation point give `Diagnostic::Incomplete`, which the facade turns into
`Error::Incomplete` carrying what was read.

### 14.2 Quirks: behaviour that must differ per bank

A *quirk* changes what the client sends or how a flow runs, so it is never switched on blindly.
Each kind has one decision point:

| Quirk | Decision point |
|---|---|
| `CapSegmentVersion { segment, max }` | the choice of a segment version (`Catalog::best`) and of the `HITANS` description that fixes the `HKTAN` version |
| `NoAnonymousDialog` | `fetch_bank_parameters` is refused before sending (`NotOffered::AnonymousDialog`) |
| `SkipPayeeCheck` | the plan of an order's payee check |
| `AuthoriseAlways { segment }` | where a message decides on `HKTAN`: a read the bank's `HIPINS` exempts carries `HKTAN` process 4 |

Rules (`QuirkRule`: a `Match`, the quirks, a note) are owned data in one `QuirkTable`, the built-in
ones plus any the application adds at run time; a bank code never appears in protocol code. Rules
have a text form (`bank:280:76030080`, `authorise-always:HKKAZ`), also their `serde` form. Rules
can match **observed behaviour** (`Match::Observed(Symptom)`): a read refused with 9075 without
`HKTAN` is recorded in `AccessState::observed`, sent once more with it (unless it must not need the
user, §9.1), and later reads carry it at once, for any bank that behaves so. A quirk only selects among standard-conforming alternatives;
applied quirks are reported in `Reply::quirks`.

The built-in rules (`compat::builtin`, each with its evidence):

| Bank | Rule | Evidence |
|---|---|---|
| Consorsbank (76030080) | `AuthoriseAlways` for `HKSAL`, `HKKAZ`, `HKCAZ`: these reads without `HKTAN` get 9075 although `HIPINS` exempts them | fints-client `docs/banks/consorsbank.md` (2026-11-16); GiroCrab `needs_hktan` |
| ING (50010517) | `NoAnonymousDialog`: the anonymous dialog gets 9800 and 9400 | phpFinTS issue 567 (2026-06-14) |

Most reported bank behaviour needs no rule, because a general, standard-conforming mechanism
covers it: one-step banks and banks without 3920 (§10.2), a system id refused with 9391 (forgotten;
`Remedy::Resynchronize`), a refused TAN medium (`Remedy::ChooseTanMethod`), stale parameter data
(refreshed by age, and after 9076 for a missing `HKVPP`), older segment versions (§5.3), national
account elements only where `HISPAS` allows them. GUIDE "Bank specifics" lists every reported
behaviour with bank, source and what the library or the application does.

## 15. Security and reliability

### 15.1 Threat model

| Adversary or fault | Defence |
|---|---|
| Malicious or buggy bank server | every decoder bounded by `Limits`; linear parsing, no recursion; no panic (`unwrap`, `expect`, indexing, `panic!`, `unreachable!` denied outside tests); checked arithmetic (`clippy::arithmetic_side_effects` denied); fuzzing (§17) |
| Network attacker | TLS with validation that cannot be disabled (§15.4); no redirects; answers bound to dialog id and message number |
| Hostile payloads (camt, MT940, PDF, images) | never interpreted in the core; bytes under a size limit; the formats crate's readers bounded and fuzzed |
| Replayed or misdirected answers | dialog id, message number and reference checks; a mismatch ends the dialog |
| Secrets in memory | `Pin`, `Tan`, keys and session keys erased on drop; credentials borrowed per call, never stored in dialogs, state, continuations or records; a `Transmit` erases its request bytes |
| Secrets in logs and traces | `Debug` never prints a secret, a personal identifier, a name, a challenge text or image, a document, a persisted section or raw message bytes; traces redacted by default (§15.3) |
| Tampered persisted state | parsed as untrusted input (bounded, checksummed, never half-read); the endpoint is not in it; integrity at rest is the application's |
| Resource exhaustion | limits on message size, segments, elements, deviations, pages, polls, order records and persisted values |
| Duplicate payments | `Delivery::Unknown` is `Error::InDoubt`; never an automatic resubmission; a challenge is consumed by its answer; intent and challenge leave the record together (§11.1) |
| Lost payments, silently | no order is sent unless its intent is stored; no bank answer is dropped because a store failed; accepted orders stay until acknowledged; a full record refuses instead of dropping (§11.1) |
| Mixed-up accesses, two writers | everything long-lived is bound to bank, user and customer (`WrongAccess`); compare-and-swap on the record's generation (`Conflict`) |
| Supply chain | the core depends on `kontofux-fints-types` and `zeroize` (optional `serde`, `getrandom`); no build script, no proc-macro; third-party crates only where a companion's job needs them (`quick-xml`, the TLS stack, RustCrypto); `cargo deny` |

Out of reach: a compromised host or application, and phishing of the user's TAN. The application
must show the bank's challenge text and the payee notice [R 21] unaltered. What each companion adds
to this table (TLS, key files, files on disk) is in its crate documentation.

### 15.2 Errors

`Error` is `#[non_exhaustive]` and every payload is typed (variants: `WrongPin`, `AccessLocked`,
`NewLoginData`, `WrongTan`, `Rejected`, `InDoubt`, `Transport`, `Protocol`, `Limit`, `Security`,
`NotOffered`, `Invalid`, `Setup`, `Choice`, `OrdersUnsettled`, `Store`, `Cancelled`, `DialogGone`,
`Busy`, `WrongAccess`, `State`). Consumers branch on the classification methods (API.md §4):
`order_fate()` (`NotExecuted` or `InDoubt`), `outcome::order_outcome` (accepted, awaiting the user,
not executed, in doubt), `remedy()` (what the user interface does), `dialog()` (`Alive`, `Closed`:
the drivers end it with `HKEND` [Formals C.4] where its PIN is still good, or `Unknown`), and the deliberately narrow
`is_retryable()` (nothing was sent and the cause is transient). Refusals of the credentials are
never retried, by nothing.

**No variant but `InDoubt` means "in doubt".** The engine settles every error of a request that
could execute an order in one place (`dialog::settle`): anything that does not prove the order
unexecuted (a lost or unreadable answer, a broken envelope, another message number, a hit limit,
every failure of a status request) becomes `InDoubt` with the error as its cause and a
`DoubtReason`. What a readable answer means is one decision table (`dialog::decision`, documented
row by row with citations): hard refusals first, then the payee check, then a demand on the user,
then 3945, and only then the strict order verdict: an order sent with `HKTAN` or with a payee check
is executed only on a code that accepts it or its `HKTAN`, or 3076; one the bank has no entry for
(3010, a deletion of something gone) only on a success code of its own. An order without `HKTAN` that
the bank holds for its payee check (3090, no code for the order) is confirmed like one whose `HKTAN`
is void. **Acceptance is never the fall-through.**

### 15.3 Tracing (`trace`)

No logging facade, no global logger; diagnostics are data in replies and errors. A driver accepts
an optional passive `TraceSink`, which observes and cannot influence the protocol.
`TraceLevel::Redacted`, the highest by default, renders messages through the segment schema:
`secret` fields removed, `personal` replaced, free text and identifiers as their length unless
`public`; the signature tail by structure only, so PIN and TAN are never decoded for a trace.
The application's registration number (`ProductId`, in `HKVVB`) is not public either: it shows as
`ProductId(<redacted>)` there, as in every `Debug` of the types that hold it, and errors never
repeat it. Texts the bank writes (return codes) are shown as sent.
`Full` exists only with the feature `unredacted-trace`, for a developer's own account.

### 15.4 The default HTTPS transport (`kontofux-fints-http`)

Decided (§21 item 4): **blocking only, rustls with the platform verifier.** TLS 1.2 or 1.3 with the
operating system's verifier and trust store; provider `aws-lc-rs` with the post-quantum hybrid
`X25519MLKEM768` preferred (rustls deprecated its `ring` provider for lacking it; the cost is a C
compiler). No API disables certificate or host-name validation; tests add a root made up per run,
and pinning is `without_platform_roots` plus pinned roots. `https` only; redirects are errors; a
connect timeout and a total deadline; head and body bounded while reading; no cookies,
compression, environment proxy, kept connections or logging; a neutral `User-Agent` the
application can set. Its own small HTTP/1.1 client over `rustls::StreamOwned` instead of an HTTP
crate: one request shape, fewer crates, and exact knowledge of whether a byte left the machine,
which `Delivery::NotSent` promises. No async transport in the family: an async application builds
one on its runtime's HTTP client with the pure `transport::http` functions. No proxy (`CONNECT`).

## 16. Packaging

### 16.1 Crates

Nine crates in one repository (the root `README.md` has the table for applications, API.md §2.3
the tier of each):

| Crate | Content | Depends on | Features | Why separate |
|---|---|---|---|---|
| `kontofux-fints-types` | `Decimal`, `Currency`, `Amount`, `Iban`, `Bic`, `BankCode`, `Date`, `Time`, `Timestamp` | nothing | – | one definition for core, formats and directory |
| `kontofux-fints` | layers (a) to (f), drivers, transport and store traits | `-types`, `zeroize`; optional `getrandom`, `serde` | `getrandom` (default), `serde`, `unredacted-trace`, `unstable-protocol`, `unstable-rah` | the library itself |
| `kontofux-fints-formats` | MT940/MT942, camt.052/053/054, pain.001, pain.008, pain.002, MT 535/536/502/513/515; statement model, character sets and conversion, schema choice, detection | `-types`; `quick-xml` (feature `xml`); the core (feature `kontofux-fints`) | `xml` (default), `kontofux-fints` (the `bridge`) | other standards and cycles, an XML parser, useful without FinTS (§9.3) |
| `kontofux-fints-banks` | bank directory (§16.7) | `-types` | – | data with its own rhythm and terms |
| `kontofux-fints-banking` | the stable application API (below) | the core, `-formats` with the bridge; `-banks` (feature `directory`) | `directory` | domain model and policy |
| `kontofux-fints-store-fs` | reference file store (§11.1), `write_private_atomic` | the core | – | file-system code out of the protocol crate; MSRV 1.89 |
| `kontofux-fints-http` | the HTTPS transport (§15.4) | the core, `rustls`, `rustls-platform-verifier`, `zeroize` | – | a TLS stack with its own advisory cadence |
| `kontofux-fints-keys` | RAH-10 cryptography, software keys, the key file (§6.1) | the core (`unstable-rah`), RustCrypto, `subtle`, `zeroize` | – | RSA out of PIN/TAN builds; MSRV 1.89 |
| `kontofux-fints-testkit` | mock bank, scripted transport, faulty memory store, fixed clock, counting entropy, recorder and replay, transport and store contracts | the core (`unstable-protocol`, `unstable-rah`); optional `rustls` | `transport-contract` | test-only code out of production builds |

One crate with feature flags was rejected: features unify across a build, so one consumer enabling
a TLS stack would give it to every user. Splitting the core further is not planned (§3). The file
store is a crate, not a feature, because it would put platform-dependent file code into the crate
that owns no files, tie the core's MSRV to file locks, and be switched on for all by unification;
it replaces atomically (temporary file, `fsync`, rename, `fsync` of the directory), compares and
swaps under an advisory lock that fails fast (`Kind::Busy`), uses mode `0600` in a `0700`
directory, and does not encrypt.

**The formats crate** has one model for statements of both families with the two levels of camt
(§21 item 21): a `Statement` of `Entry`s (what the bank booked as one line), each made of
`TransactionDetails` (one per transaction of an itemised batch, always one for MT940), with the
flat view `Statement::transactions`. What few banks fill (charges one by one, exchange rates,
structured remittance, card data, addresses) is boxed, so that it costs nothing where it is absent.
The elements for card data are masked (the number) or not read (what authorises a card payment, the
account of a prepaid card), also in the text of an unreadable entry (`Unreadable::content`); what a
bank writes into a free text stays in it. Readers tolerate and report (`Read { value, diagnostics }`,
bounded; a statement says whether it is complete); writers are strict and canonical and never
replace a character on their own (`charset::convert` is an explicit call returning every
replacement).

**The convenience crate.** Most applications want "the transactions of this account since that
day", not "HKCAZ pages of camt.052 fragments". `kontofux-fints-banking` answers that on top of the
two crates below it, adds no protocol knowledge, and is the stable application API (API.md §3; its
rustdoc documents every call with a runnable example):

- **One plan, two drivers**: every facade call is a sans-IO plan (`plan::Steps`) that yields the
  next call on the access or its result; `blocking::Bank` and `client::Bank` each run it in one
  short loop, and a test checks that both offer the same methods.
- **The dialog is explicit, and the facade owns it**: `login`, calls, `logout`; while a call waits
  in a challenge every other call is `Error::Busy`; `resume` continues whatever returned the
  challenge; `execute` runs any core operation in the same dialog; a login refused for the system
  id (9391) synchronises once and logs in again.
- **Reading** follows touchdown points, joins and reads the documents, and is complete or
  `Error::Incomplete` carrying what was read. `transactions_with_pending` is two requests in one
  plan: the statement, then the bank's own list of pending transactions where the statement named
  none (also in a pending document of its own). Once the statement is read, no way out of the plan loses it: what became of the list is a
  value beside the transactions (`PendingList`), so that an application never takes "could not ask"
  for "none there" and drops what it kept.
- **Orders in two steps** (§21 item 22): `prepare_*` checks everything that needs
  no I/O (capability, permission, capacity, names in the DK set, lead days, unique end-to-end ids)
  and converts the purpose to the EPC basic set by default; the `PreparedOrder` shows summary and
  every conversion *before* submission; the conversion can be switched off; `submit` re-checks only
  its binding (`Error::Stale`) and the capacity.
- **An internal transfer goes only where the bank says it may** [Messages C.10.2.8.2]: `submit` sends
  `HKCUM` only if `HICUB` named the payee in the same dialog (read by the application or by the plan
  itself, before the order and without a TAN). A failure of that list is a failure of a read: the
  order was never sent and is not in doubt.
- **Nothing acknowledged is dropped**: electronic statements are handed over before
  `acknowledge_documents`; accepted orders stay until `acknowledge(reply.intent())`.
- It returns the core's `Step` and `Challenge`, re-exported, and one flat `Error` that keeps the
  core's payloads and classification and adds its own cases (`NotLoggedIn`, `Stale`, `Field`,
  `DateOutOfRange`, `Incomplete`, …).

Not in the core, because a typed transaction entry is a *domain model* and "which format, when to
open a dialog, how to build a payment" is *policy*; both differ between applications, change on
other occasions than the protocol, and need the XML stack. An application that disagrees drops
down one level and loses nothing.

### 16.2 Name

The family is **`kontofux-fints`** (library `kontofux_fints`), its companions `kontofux-fints-*`.
The prefix names the maintaining project, not a dependency: the crates refer to nothing of the
Kontofux application (checked by every crate's `tests/independence.rs`, §16.5). Where the standard
keeps the older name HBCI, the code does too (`Protocol::Hbci220`). Existing Rust crates are named
`fints*`, one with the library name `fints`; `kontofux_fints` collides with none.

### 16.3 Licence

Every crate of the family is licensed under **GPL-3.0-or-later** (`COPYING`), decided on
2026-12-07. An application that distributes a build containing the library must itself be
distributable under terms compatible with GPL-3.0-or-later. The licence of each file is declared
through REUSE (`REUSE.toml` and `LICENSES/` at the root of the repository), not by a header in
every source file.

Code and data are written from the public specifications: nothing is copied from AqBanking,
hbci4java, python-fints or other implementations, or from their bank lists (§20). This keeps the
provenance of every line clear, whatever those projects' licences.

### 16.4 MSRV

Rust 1.85, edition 2024 (provisional, §21 item 3; policy in API.md §1): the compiler of the current
Debian stable, with `async fn` in traits. `kontofux-fints-store-fs` (file locks) and
`kontofux-fints-keys` (RustCrypto) need 1.89. Each crate declares its `rust-version`, and CI builds
each with exactly that toolchain.

### 16.5 A repository of its own

- The crates are members of a virtual workspace that only groups them for building, testing and one
  lock file. Each crate inherits **nothing**: its `Cargo.toml` spells out version, edition, licence,
  MSRV, dependencies and lints, with its own `rustfmt.toml`, `clippy.toml` and README, so it builds
  the same as a git dependency.
- Each crate's `tests/independence.rs` fails on a `workspace = true` key, a dependency outside its
  allowed list, a `path` dependency that is not a sibling with a version, a git dependency, a build
  script, or any reference to the Kontofux application (its name is accepted only as the start of
  `kontofux-fints…`/`kontofux_fints…`).
- CI (`.github/workflows/ci.yml`) runs formatting, Clippy (all features, default features, per crate
  without default features, the stable crates without the unstable features), the tests (all
  features, per crate without default features; the platform code also on macOS and Windows),
  every example, the documentation with warnings as errors, the fuzz harness, a short fuzz run of
  every target after each push to `main` (a longer one weekly), the MSRV of each crate, `cargo public-api` snapshots (a
  difference to a committed `public-api.txt` fails), `cargo semver-checks` against the previous
  release tag (skipped while there is none), `cargo deny` (advisories daily, not required) and
  `reuse lint`; one aggregate job, `CI OK`, reports the result. A tag `v*` runs the checks again and creates
  a draft GitHub release with the source archive.
- `deny.toml` admits rustls only through `kontofux-fints-http` and `rsa` only through
  `kontofux-fints-keys`, and bans every other TLS stack (§15.4).

### 16.6 Distribution

The repository is `https://github.com/kontofux/kontofux-fints` (default branch `main`). An
application depends on the crates by `git` with a release tag or a commit; every release tag
`vX.Y.Z` is never moved, and its GitHub release carries the source archive of the tag as an
asset. All crates are released under one tag and depend on each other by `path` plus `version`,
so two crates from different revisions never mix in one build (their types would not unify).

crates.io is not used yet; every manifest says `publish = false` so that nothing is uploaded by
accident. The manifests carry the metadata crates.io needs, and publishing later means removing
`publish = false`. Git-only distribution has its limits, which crates.io would lift: no version
ranges, crates on crates.io cannot depend on a git crate, docs.rs does not build it, and RustSec
advisories name crates.io releases.

### 16.7 The bank directory and its data (`kontofux-fints-banks`)

The directory answers: given a Bankleitzahl, a BIC or a name, which bank is it and where is its
FinTS access? It is optional; `Setup` and the transports take explicit values, and the directory
helps to fill them in (feature `directory` of `kontofux-fints-banking`).

- **Lookup** by bank code (binary search), by BIC (`XXX` equals the eight-character form; an unknown
  branch falls back to the primary office), and `search` by words, case-insensitive, `ä` = `ae`.
- **Data format**: text, one bank per line, a header naming format version, kind (`official`,
  `sample`), date and sources (`docs/DATA.md` in the crate), so an update is a reviewable diff;
  reading is tolerant per line, strict for the file, bounded. Embedded data is replaceable at run
  time (`from_bytes`, `overlay`, `insert`); `Directory::info` says how old it is.
- **Hostile data**: only `https` addresses without user information are accepted; a result is a
  suggestion the user confirms; data files come only from the application's own channel, because
  the address is where the PIN goes.
- **The import tool** (`tools/kontofux-fints-banks-import`, `docs/DATA.md`) is an ordinary binary
  run by hand, **never a build script**, from the institute list of Die Deutsche Kreditwirtschaft
  (only for registered products [R 23, R 40]), with deterministic output that names its input and
  its SHA-256 sum. It knows one layout and refuses any other, and stops when rows of one bank code
  name different addresses. The Bundesbank's Bankleitzahlendatei [R 39] is not needed: the list
  carries BIC, name and town itself.
- **What ships**: `Directory::embedded()`, the banks of the institute list in derived form (the
  list itself is not in the repository; the data is not under the project's licence, §21 item 14),
  and `Directory::sample()`, six banks that do not exist (bank codes starting with `0`, BICs with
  country `XX`, hosts under `.invalid`) for examples and tests. The crate is not published on
  crates.io.

## 17. Testing

- **Specification vectors** (`tests/vectors`, `tests/conformance`), cited by chapter: generated
  from this library's reading of the specification, so they guard against regressions but are no
  independent evidence. The specification's own example messages are checked too where a developer
  keeps them locally; they are copyrighted and not part of the repository (CONTRIBUTING.md,
  "Local-only specification vectors"). Independent evidence
  comes from the manual interoperability run against a server written separately from the
  specification (CONTRIBUTING.md, "Evidence beyond the mock bank").
- **Round trips**: for every segment `decode(encode(x)) == x` and `encode(decode(b)) == b` for
  canonical bytes; tolerant wire parsing accounts for every byte.
- **Fuzzing** (`fuzz/`, nightly, `fuzz/README.md`): the wire parser and writer, base64 and HTTP
  answers, every segment decoder, the message reader, `Transmit::receive` in the harness's engine
  states, every persisted value, `MatrixCode`, RAH-10 opening and cryptography, the key file, and
  the formats' readers and writers. No panic, nothing beyond `Limits`, values that load persist
  into the same bytes. On stable, robustness tests run every reader over mutated vectors.
- **Mock bank** (`kontofux-fints-testkit`): an in-process bank on the same codecs, implementing both
  transport traits, scripted per scenario (TAN, decoupled, each payee outcome, paging, one-step
  banks, older versions, timeouts, rejections, RAH-10) with general knobs for real banks' answer
  shapes (`Scenario::reshape`, faults at a given exchange).
- **Contracts**: the testkit's `transport_contract` and `store_contract` are run by
  `kontofux-fints-http`, `kontofux-fints-store-fs` and the memory store.
- **Record and replay** in memory; a file format, redaction and replay modulo volatile fields are
  future work for real recordings.
- **Deviations and quirks**: each is accepted where it applies and refused in `Strict` mode; the
  library's own output is parsed strictly.
- **Structure**: `tests/layering.rs` (§3, §7), `tests/independence.rs` (§16.5),
  `tests/auto_traits.rs` (§12.3), `tests/tiers.rs` (API.md §2), `tests/guide.rs` (every code block of
  GUIDE.md occurs contiguously in an example), and the examples of §18.
- **Storage**: the record and its persistence points without I/O in the call machine, every row of
  §11.1 against the mock bank and a faulty memory store, the file store on temporary directories.
- **Never**: real banks, real credentials, real data directories, the network.

## 18. Usage sketches

The application supplies storage, user interface and transport. Every sketch is a compiled example
that runs its whole flow offline against the mock bank (in CI too); a real application passes the
HTTPS transport of `kontofux-fints-http` where the examples pass the mock bank. GUIDE.md walks
through the same ground with the examples' code, and `tests/api/guide` makes the same calls in the
same order and checks the results. The core's examples are in `crates/kontofux-fints/examples/`
(`setup`, `statement`, `transfer`, `resume`, `store`, plus `challenges`, `securities`, `services`);
the stable application API has `banking-setup`, `banking-read`, `banking-transfer`,
`banking-scheduled`, `banking-internal`, `banking-returned`, `banking-trusted`, `banking-exemption` and `banking-services`, and `kontofux-fints-keys` has `keyfile`. An application
starts with the banking examples.

### 18.1 First-time setup (async)

`examples/setup.rs`: `fetch_bank_parameters` (optional; many banks refuse the anonymous dialog) →
`synchronize` (system id, parameters, allowed TAN methods; answer any challenge; where it fails
with `Remedy::ChooseTanMethod`, choose first and synchronise again) → `select_tan_method` unless
one-step → if a medium is required, `list_tan_media` (no system id needed) and `select_tan_medium`
→ store the state → `open` (answer a login challenge) → … → `end`.

### 18.2 Balance and transactions with pagination (blocking)

`examples/statement.rs`: `open` → `Accounts::all()` → `Balance::of(&account)` → `pages(Statement)`
with the camt versions the application reads, collected by `StatementCollector`, a challenge for
older transactions answered with `Pages::resume` → `end`; the formats crate reads the documents.

### 18.3 SEPA transfer with SCA, decoupled approval and Verification of Payee (async)

`examples/transfer.rs`: a pain.001 for a schema the bank accepts →
`CreditTransfer::new(&account, document).with_reference(order_ref)` → `execute` → a loop: a payee
challenge shown with the bank's notice unaltered and confirmed or cancelled; a decoupled challenge
stored, shown, waited for with the application's timer and polled; a TAN challenge answered → the
receipt. `Error::Cancelled` for a cancelled order, `Error::InDoubt` for one that may have been
executed (the user checks the account), the same challenge again for an answer that never left.

### 18.4 Resuming after a restart

`examples/resume.rs`: a new process with stored bytes and the PIN: `AccessState::from_bytes`,
`Challenge::<CreditTransfer>::from_bytes` → `resume(poll)` → done (clear the stored challenge),
still waiting (store the new one), or `Error::InDoubt` (the bank forgot the dialog; the user may
have approved).

### 18.5 With a store: restart, pending challenge, order in doubt (blocking)

`examples/store.rs`: `Access::builder(..).store(store).load()` → `orders_in_doubt` (the user checks,
then `resolve`; never resend on this alone) → `accepted_orders` (book, then `acknowledge`) →
`pending_challenge` (resume or `discard_challenge`) → after any call, `unsaved()`.

## 19. Roadmap

The state of the crates is in the root README ("Status") and the changelog. The design of this
document is implemented for FinTS 3.0 with PIN/TAN and with RAH-10 (tier 2). Open:

- **A real bank.** The library has run only against the specification's examples and the mock
  bank; it has never talked to a real bank or an independent test server. A maintainer contacts a real
  bank by hand with a product registration (§21 items 5, 9), never CI or a test; until then the
  evidence of other implementations is built in (GUIDE "Bank specifics"). RAH-10 becomes stable
  after such a run.
- **The first release**: the tag
  `v0.1.0` by a maintainer (§16.6), from which on semver checks compare with the previous tag;
  before it a `wasm32` check of the core and a build of each crate outside the workspace.
- **Bank data**: the import tool and real data once the terms are clear (§16.7).
- **Recordings**: file format, redaction, replay modulo volatile fields (§17).
- **Later, on demand**: signing devices (§6.1), FinTS 4 (§13), parallel dialogs (§12.2).

### 19.1 What is built

FinTS 3.0 / HBCI 2.2 syntax, segments and envelope; anonymous and authenticated dialogs,
synchronisation, one-step and two-step procedures, parameter refresh; SCA by TAN, decoupled
approval and TAN media, with Verification of Payee for every order the bank lists in `HIVPPS`;
persisted state, challenges and the record of orders with both drivers; the operations of §9.1;
RAH-10; the companions of §16.1; fuzzing and CI. Two decisions that look like omissions:

- **A securities confirmation is a new order.** When the bank holds a securities order back (3060,
  new "Wichtige Informationen" [Messages C.4 "Angemessenheit"]),
  `SecuritiesOrderReceipt::confirmation_required` is true, and the application submits the order
  again (`SecuritiesOrder::confirming`, `acknowledging` the notices the user saw). The payee-check
  resubmission (the *identical* order with `HKVPA` in the same authorisation) was deliberately not
  reused: a confirmation is a different request that needs the user's decision and a new
  authorisation, and as an order of its own it has its own record entry and its own "in doubt".
  The library never confirms on the user's behalf.
- **A PIN change hands no credentials back from the core.** Its challenge holds no PIN; the
  application keeps the new PIN and ends the dialog with it. The facade keeps it while the change
  waits for its TAN and erases it on failure, cancellation and logout.

## 20. What this design deliberately does not copy

From AqBanking [R 26]: global state in a mandatory configuration directory (here one value per
access, owned by the application); GUI callbacks from deep inside the protocol, with a decoupled
approval blocking a call for minutes (here the library returns); blocking I/O and TLS baked in;
job queues and an outbox (application policy); a banking framework around the protocol (here
separate, optional crates); protocol definitions in XML interpreted at run time (here static
types); bank workarounds spread through the code (here one table of rules, general mechanisms
first); return codes turned into log lines (here every code preserved and returned); C idioms.

From other prior art [R 27–R 29]: python-fints restores state from a blob that "MUST NOT be from
an untrusted source" (ours is safe to parse); hbci4java drives the user through callbacks and
passport files; `fints-rs` shows that a type-state dialog works in Rust but ties its API to one
runtime, keeps bank-specific code paths, a registry, a CLI and a server in the library, and covers
FinTS 3.0 PIN/TAN only.

## 21. Open decisions

Decided items keep their number, so that references stay valid.

1. **Name (decided: `kontofux-fints`, `kontofux-fints-*`).** Open: reserving the names on crates.io
   once it is used (item 11).
2. **Licence (decided: `GPL-3.0-or-later`, 2026-12-07, §16.3).**
3. **MSRV and edition (provisional: 1.85 / 2024; 1.89 for `-store-fs`, `-keys`)**, to be confirmed
   for the first release (§16.4).
4. **TLS (decided: rustls with the platform verifier, blocking only, §15.4).** Open: whether a proxy
   (`CONNECT`) and an async transport are wanted in the family.
5. **Product registration (open).** A real-bank run needs a registered product; every application
   supplies its own registration, the library has none.
6. **Payload formats (decided).** Own readers and writers in `kontofux-fints-formats`; unlisted camt
   versions are refused.
7. **HBCI 2.2 and FinTS 4.x (decided for segment versions).** The older versions big banks offer
   today are implemented (§5.3); FinTS 4 stays an extension point.
8. **Key-based security (decided for the API; RAH-10 implemented, tier 2).** Open: stable after a
   real-bank run; hardware is not a focus (§6.1).
9. **Reference banks (open).** Which banks define "works" for the first real runs.
10. **Existing crate (settled in practice).** Built independently; differences in §20.
11. **Distribution (decided for now: git and GitHub releases, §16.6).** Open: crates.io later.
12. **Convenience crate (decided).** `kontofux-fints-banking` is the stable application API, with an
    explicit dialog (API.md §3).
13. **Parallel dialogs (open).** One dialog per access (§12.2); liftable once banks are known to
    accept parallel dialogs of one system id and the record can hold several challenges.
14. **Bank data (partly decided).** Decided (2026-12-09): the repository includes the data derived
    from the institute list, marked as Die Deutsche Kreditwirtschaft's and not under the project's
    licence; the list itself is not in the repository; a maintainer runs the import
    (`docs/DATA.md` in `kontofux-fints-banks`). Open: publication of the crate on crates.io, and
    whether an update channel for data files is wanted (§16.7).
15. **Names of new crates (partly decided).** `kontofux-fints-types` approved (2026-12-06);
    `kontofux-fints-banks` and `kontofux-fints-store-fs` are proposals.
16. **Async file store (open).** The async driver uses the blocking file store through
    `client::BlockingStore`; whether a runtime-specific async store belongs in the family.
17. **What an order in doubt can show (open).** An intent carries kind, stage, dialog, time and the
    optional `OrderRef`, not the payment; whether the reference should be mandatory.
18. **A failed store write before a challenge is shown (open).** The challenge is handed out with
    `unsaved()` set (§11.1, row 8); the stricter alternative is to cancel.
19. **Accepted orders beyond the record's capacity (decided: strict).** Nothing is dropped; at
    `Limits::max_order_records` a new order is refused with `Error::OrdersUnsettled` until the
    application acknowledges or resolves (§11.1).
20. **Waiting for the file lock (open).** `kontofux-fints-store-fs` reports `Kind::Busy` at once;
    whether it should wait a bounded time.
21. **Statement model for batches (decided: two levels).** An `Entry` (camt `Ntry`) with reference,
    amount, booking data and `Batch` contains its `TransactionDetails` (camt `TxDtls`), following
    DFÜ agreement appendix 3, 7.4 and 7.5; `Statement::transactions` is the flat view; MT940 gives
    one transaction per entry.
22. **SEPA character set and purpose conversion (decided, as built).** Names stay in the DK set
    (the EPC basic set plus ä ö ü Ä Ö Ü ß & * $ %), untouched, because the payee check matches them.
    The purpose is converted to the EPC basic set by default with one documented table
    (`kontofux_fints_formats::charset::convert`: umlauts and ß spelled out, accented Latin letters to
    their base letter, a few symbols spelled out); a character without a sensible mapping is an
    error naming field, character and position, never a silent `.`; the conversion is part of the
    `PreparedOrder` the application sees before submission and can be switched off. The pain
    writers never replace a character.
23. **MT940 reversals (decided).** `RC` is booked as a debit, `RD` as a credit (the SWIFT reading);
    a bank that writes them the other way round would be a quirk of that bank.
24. **photoTAN (decided).** "Challenge HHD_UC" is handed over unaltered; `sca::MatrixCode::decode`
    reads the de-facto container (RESEARCH R 43), to be confirmed with a real bank.
25. **API tiers (decided, API.md §2).** Stable: `kontofux-fints-banking` and the core's operation
    level; unstable: the protocol layers and RAH-10 behind `unstable-*` features; the rest private.
26. **Shared value types (decided, API.md §6).** One crate, `kontofux-fints-types`.

Open: 3, 5, 9, 13, 14, 15 (partly), 16, 17, 18, 20, and the parts of 1, 4, 8 and 11 named.


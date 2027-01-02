# `kontofux-fints` family: the public interface

Status: describes the interface as built, 2026-12-07, before the first release. It states the
stability tiers and the reasons behind the public surface; the rustdoc of each item is
authoritative for its details. Where `ARCHITECTURE.md` and this document overlap, this document
wins for the public surface, ARCHITECTURE for the inner design.

Goal: an application builds on `kontofux-fints-banking`, which is kept as stable as possible;
the core's operation level is stable where possible; protocol internals are not part of the
stable API. Small FinTS changes (a new segment version, a new return code, a bank deviation)
are absorbed inside the library without breaking an application.

## 1. Research summary

**Rust API Guidelines** (rust-lang.github.io/api-guidelines), the items that decide stability:

| Guideline | Rule | Consequence here |
|---|---|---|
| C-STRUCT-PRIVATE | public structs have private fields | every stable struct gets accessors; `pub` fields only on plain, frozen records |
| C-SEALED | traits not meant to be implemented downstream are sealed | adding methods to a sealed trait is not breaking: `Operation`, `Request`, `Mechanism` stay sealed |
| C-NEWTYPE, C-NEWTYPE-HIDE | newtypes give static distinctions and hide representation | `OrderId`, `DocumentId`, `IntentId` instead of `&str`; opaque `Credentials` |
| C-BUILDER | complex values through builders | `Setup`, `Limits`, `Bank`, `Transfer`; adding a builder method is minor |
| C-CUSTOM-TYPE | arguments convey meaning by type, not `bool`/`Option` | `Speed::{Standard, Instant}`, `Effective::{Now, From(Date)}` rather than flags |
| C-STABLE | a stable crate's public dependencies are stable | no third-party type in a stable signature; the family's own value types live in one small stable crate (§6) |
| C-GOOD-ERR, C-FAILURE | errors are typed, `std::error::Error + Send + Sync`; document errors and panics | §4, §9 |
| `#[non_exhaustive]` | outside crates cannot construct or match exhaustively | on every enum and struct that grows with the protocol; **not** on enums that are complete by definition (`Delivery`, `OrderFate`, `Step`), because it would force useless wildcard arms |

**SemVer for Rust** (Cargo book "SemVer compatibility"; `cargo-semver-checks` lint names).
Breaking: removing/renaming an item, module or feature (`function_missing`, `enum_missing`,
`feature_missing`); a variant on an exhaustive enum (`enum_variant_added`); a field on a
literal-constructible struct (`constructible_struct_adds_field`); parameter count or generic
bounds (`function_parameter_count_changed`, `function_requires_different_generic_type_params`);
a required method or supertrait on an unsealed trait; losing `Send`/`Sync`
(`auto_trait_impl_removed`) or a derive (`derive_trait_impl_removed`); marking something
`#[non_exhaustive]` or `#[doc(hidden)]` later (`enum_marked_non_exhaustive`,
`function_now_doc_hidden`). Minor: new items, methods, defaulted trait methods, variants of
`#[non_exhaustive]` enums, optional features. MSRV raises go into a minor release by convention.

**How established crates separate stable from unstable surface:**

- **tokio**: unstable APIs only with `--cfg tokio_unstable` (a dependency cannot switch a `cfg`
  on, so nobody is exposed by accident); less stable utilities in `tokio-util` 0.x.
- **hyper 1.x**: minimal stable core; convenience moved to `hyper-util` 0.x; experiments behind
  `--cfg hyper_unstable_ffi`/`hyper_unstable_tracing`; shared vocabulary in `http`/`http-body` 1.x.
- **rustls**: shared value types in the tiny stable `rustls-pki-types` (the model for §6);
  parsing internals for tests and fuzzing documented as not stable API; extension by traits.
- **aws-sdk-\***: every struct `#[non_exhaustive]` with builders; server enums carry `Unknown(..)`
  so a new server value never breaks a client; `BehaviorVersion` pins default behaviour.
- **reqwest**: hides hyper; opaque `Error` with predicates (`is_timeout`, `status()`).
- **sqlx**: `sqlx-core` is an implementation crate; applications depend on the facade `sqlx`.
- **gix**: plumbing `gix-*` crates versioned separately; a crate exposed through `gix` must be
  stable first; experiments behind an `unstable` marker; `rust-version` per crate, CI-tested.
- **serde**: macro support in `#[doc(hidden)] pub mod __private`, documented as not API.

**Public dependencies.** A type of crate X in my signature ties my major version to X's.
Allowed here: `std`, the family's own stable crates, `serde` 1.x behind the `serde` feature.
Not allowed in stable signatures: `zeroize::Zeroizing` (it appears in tier-2 protocol
signatures only), `rustls`, `quick-xml`, `getrandom`.
Cargo's `public = true` dependency marker (RFC 3516, unstable) is adopted once stable.

**MSRV policy.** Rust 1.85 (rustc of Debian stable, edition 2024, `async fn` in traits) for
every crate except `-store-fs` and `-keys` (1.89, file locks and RustCrypto). Each crate
declares `rust-version`; edition 2024 uses resolver 3, which prefers dependency versions
compatible with it. Raising the MSRV: only in a minor release, noted in the root
`CHANGELOG.md`, never beyond the rustc of Debian stable. The CI job `msrv` builds and tests each
crate with exactly the toolchain it declares (`--locked`).

## 2. Tiers

### 2.1 Rules

| Tier | Promise | Mechanism | Checked by |
|---|---|---|---|
| **1 Stable** | semver: breaks only in a breaking release (0.x: the minor), with CHANGELOG entry | default features; normal paths | `cargo semver-checks` with `--only-explicit-features --features serde,getrandom` against the previous release tag; `cargo public-api` snapshot (`public-api.txt` per crate, diffed in CI so every surface change is reviewed) |
| **2 Unstable** | public, documented, **exempt from semver**: may change in any release | Cargo features named `unstable-*`; every item's doc starts with "**Unstable:** not covered by semver (API.md §2)" | excluded from semver checks and snapshots |
| **3 Private** | none | `pub(crate)`; macro helpers `#[doc(hidden)] pub mod __private` | `unreachable_pub` lint |

Feature, not `cfg`: the companions `-testkit` and `-keys` and the fuzz crate must be able to
switch it on from their manifest, which a `--cfg` (tokio style) cannot. Features unify, so
another crate in a build can expose tier 2 to an application; the `unstable-` name and the
doc banner make using it a visible decision. A separate `-proto` crate (gix/sqlx style) was
considered and rejected for now: the engine, the sealed `Operation` (whose encoding hook is
crate-private) and the operations would have to cross a crate boundary, which makes more
surface public, not less, and ARCHITECTURE §3 already rejected a crate per layer. If tier 2
ever needs its own release rhythm, the feature-gated modules move into a crate without
changing tier 1.

Two unstable features in the core:

- `unstable-protocol`: wire, segments, messages, the sans-IO engine, the security envelope,
  `op::Custom`, raw parameter catalogues.
- `unstable-rah`: the RAH-10 medium and the `Cryptography`/`PrivateKey` extension traits that
  `-keys` implements (not verified against a bank yet; becomes tier 1 after a real-bank run).

Gating pattern (keeps the paths, so moving an item between tiers is a one-line change):

```rust
#[cfg(feature = "unstable-protocol")] pub mod v3;
#[cfg(not(feature = "unstable-protocol"))] pub(crate) mod v3;
```

`#[macro_export]` macros (`segment!`, `group!`) are exported only with `unstable-protocol`
(§2.5).

### 2.2 The core, module by module

| Module | Tier | Content |
|---|---|---|
| `client`, `blocking` | 1 | `Access`, `AccessBuilder`, `Pages`, `Transport`, `Store`, `BoxTransport`, `DynTransport`, `BoxStore`, `DynStore`, `BlockingStore`. The access owns its one dialog (§7) |
| `cancel` | 1 | `CancelToken` (§7) |
| `op` | 1 | every operation and its output; `Operation`, `Paged`, `Login`, `Synchronize`, `TanMedia`, `TanMedium`, `SyncSummary`, `PageCursor` are documented here. `Custom`, `RawReply`: tier 2 |
| `sca` | 1 | `Step`, `Challenge` and its three kinds, `Resume`, prompts, `MatrixCode`, `PayeeCheck`, `PayeeStatus`, `AnyChallenge`; `Credentials`, an opaque struct (`Credentials::pin`, `Credentials::key` only with `unstable-rah`, `method()`) |
| `state` | 1 | `AccessState` (bytes, accessors, `select_*`), `Account`, `TanMethod`, `TanPresentation`, `BankParameters`, `UserParameters`, `StateError`, `SetupError`, `Capabilities` (§5). `BankParameters::catalog()`: tier 2 |
| `outcome` | 1 | `OrderFate`, `OrderOutcome`, `InDoubt`, `DoubtReason`, `Intent`, `IntentId`, `AcceptedOrder`, `OrderKind`, `OrderStage`, `DamagedChallenge`, `Unsettled` (§4) |
| `error` | 1 | `Error` (§4); its payload types opaque with accessors |
| `feedback` | 1 | `ReturnCode`, `Class`, `Known`, `Feedback`, `FeedbackSet`, `Scope`, `Reply` (accessors, no `pub` fields), `Rejection`, `Diagnostic`, `EndFailure`, `BankMessage` (`HIKIM`). `Verdict`: tier 2 |
| `types` | 1 | re-exports the family value types (§6); the FinTS identifiers: `BankCode`, `UserId`, `CustomerId`, `SystemId`, `AccountRef`, `TanMethodId`, `TanMediumName`, `OrderRef`, `OrderId`, `DocumentId`, `SegmentId`, `ElementRef`, `Protocol`, `Language`, `Pin`, `Tan`, `VirtualDate` |
| `setup` | 1 | `Setup`, `SetupBuilder`, `Product`, `AccessId` |
| `store` | 1 | `Record`, `Generation`, `Error`, `Kind`, `Durability`, `MemoryStore` (the default store); contract text (§8) |
| `transport` | 1 | `Error`, `Kind`, `Delivery`, `http::{encode, decode}`; contract text (§8) |
| `limits` | 1 | `Limits` with private fields, builder setters and getters, among them `max_order_records`, `max_deviations` |
| `env` | 1 | `Clock`, `Entropy` (CSPRNG contract), `EntropyError`, `SystemClock`, `OsEntropy` (feature `getrandom`), the builder markers `Unset`, `Set`, `EntropyChoice` (§8). `Env`: tier 2 |
| `payload` | 1 | `Payload`, `PayloadFormat`, `SepaDocument`, `Collector`, `CollectError`, `DebitScheme` |
| `compat` | 1 / 2 | stable: `Conformance`, `Quirk`, `QuirkRule`, `Match`, `Symptom`, `QuirkTable`, `ObservedBehaviour`, `Deviation`, `DeviationKind`, `Location`. Tier 2: `Profile`, `Deviations` (the engine's collector) |
| `trace` | 1 | `TraceSink`, `TraceLevel`, `TraceEvent` (opaque), `Direction` |
| `text` | 2 | Latin-1 conversion is protocol plumbing |
| `v3::wire`, `v3::segment`, `v3::message` | 2 | everything, incl. the segment structs and the table macros |
| `dialog` | 2 | the engine (`Dialog<P>`, `Transmit`, `Progress`, `Flow`, phases, keys flows) |
| `security` | 2 | `Mechanism`, `PinTan`, envelope parts |
| `rah` | 2 (`unstable-rah`) | the RAH-10 key medium |
| `journal`, `driver`, `persist`, `sealed` | 3 | private; their public types live in `outcome` |

The size of the stable surface is in §2.5; the `public-api.txt` snapshots make it visible in
every pull request.

### 2.3 Companion crates

| Crate | Tier | Notes |
|---|---|---|
| `kontofux-fints-types` (§6) | 1, first to reach 1.0 | leaf crate, no dependencies; `serde` feature |
| `kontofux-fints-banking` | 1, the reference API (§3) | re-exports a curated list of core types, never whole crates |
| `kontofux-fints-formats` | 1: readers and their model, writers, `charset` (conversion table, §3.5), `detect`, `bridge`; 3: `xml`, `swift` tokenizer, `iso20022` internals | depends on `-types`, not on the core (except through the feature `kontofux-fints`, for `bridge`) |
| `kontofux-fints-banks` | 1 | `BankCode`, `Bic` from `-types` |
| `kontofux-fints-http` | 1 | `HttpsTransport` and its options; no rustls type in its API |
| `kontofux-fints-store-fs` | 1 | `FileStore` |
| `kontofux-fints-keys` | 2 until RAH met a bank | needs the core's `unstable-rah`; says so in its crate docs |
| `kontofux-fints-testkit` | 2, except `contract` (§8): tier 1 | needs `unstable-protocol` and `unstable-rah` |
| `fuzz` | not published | enables both unstable features |

Banking and core release together. A breaking change of a core type that banking re-exports
is a breaking change of banking; the short re-export list (§3.6) keeps that set small.

### 2.4 How tests, testkit and fuzz keep access

- Unit tests inside a crate see everything.
- `kontofux-fints-testkit` depends on the core with `features = ["unstable-protocol",
  "unstable-rah"]`. The core's own integration tests get the features through that
  dev-dependency (resolver 2/3 unify dev-dependency features for test targets), also under
  `--no-default-features`. `tests/conformance/main.rs` starts with
  `#[cfg(not(feature = "unstable-protocol"))] compile_error!(…)` so a set-up without them fails
  loudly instead of compiling an empty binary.
- Stable-only code must not lean on tier 2: `tests/tiers.rs` (a text check) rejects the tier-2
  modules (`v3`, `dialog`, `security`, `rah`, `text`, the table macros) and the tier-2 items of
  stable modules (`op::Custom`, …) in `tests/api`, `examples`, and in `src` of `-banking`,
  `-http`, `-store-fs`, `-banks`, `-formats`.
- CI runs `cargo clippy --lib --locked` for `-banking`, `-http`, `-store-fs`, `-banks`,
  `-formats`, `-types` and for the core without its unstable features: library-only builds do
  not unify dev-dependency features, so this proves they need no unstable feature.

### 2.5 Implementation notes

- Gating: tier-2 modules are declared as a `#[cfg(feature)] pub mod` /
  `#[cfg(not(feature))] pub(crate) mod` pair in `lib.rs`; single items of
  stable modules through a gated `pub use` of a private submodule, single
  methods through the crate-private macro `protocol_fn!`. `segment!` and
  `group!` (with their `__segment_*` helpers, `#[doc(hidden)]`) are
  `#[macro_export]` only with `unstable-protocol`; without it the crate
  reaches them by `pub(crate) use` at the same paths. A `__private` module
  is not used: an exported `macro_rules!` always lives at the crate root.
- Placement, each because a stable signature needs the item:
  `op::PageCursor` and `types::VirtualDate` are tier 1 (the facade pages
  with the cursor; `StandingOrderSchedule` takes and returns virtual
  dates). `Credentials` and `SecurityMethod` are defined in `security` and
  re-exported (`#[doc(inline)]`) at `sca`; the operation traits likewise
  are defined in `dialog` and documented at `op`: moving them would
  make the engine (layer d) depend on `op` (layer e). The payloads of
  `Error` that the protocol tier defines (`SecurityError`, `EncodeError`,
  `MessageError`, `SegmentError`, `ElementError`, `WireError`,
  `MediumError`, `CryptoError`) are re-exported at `error` instead of being
  made opaque; `Verdict`, `Profile`, `Deviations` and `Env` are tier 2,
  not 3, because tier-2 signatures (catalogue, decoding, sealing) use them.
- Size, counted from rustdoc JSON (types: structs, enums, traits, aliases;
  items: every public path, method, field, variant, constant, trait item,
  plus one per non-blanket trait impl): with every module public (the state
  before the tiers) 905 types, 9 638 items (4 858 without impl lines); the stable tier 241
  types, 2 955 items (1 625 without impl lines). The operation catalogue
  dominates: `op` alone is 95 types and 630 items, every one an operation,
  its output or its parameters. A smaller surface would mean opaque output
  records (fewer accessors) or fewer operations, a design question, not a
  tier question.

## 3. The stable application API: `kontofux-fints-banking`

### 3.1 Principles

1. An application needs only this crate in its manifest for normal work, plus
   `kontofux-fints-http` (or its own transport) and optionally `-store-fs`. All types it names
   are defined or re-exported here.
2. Banking vocabulary only: no segment ids, versions, BPD, touchdown points or pain schemas.
3. Every money-moving call is two-step: **prepare** (no I/O, every local check, returns what
   will be sent) then **submit** (§3.5).
4. One `Error` with typed cases (§4.4); the bank's raw codes always reachable.
5. The facade owns the dialog completely and offers every operation an application needs, plus
   a pass-through for the rest (§3.4).
6. Challenges are the core's `Step`/`Challenge`, re-exported: identical at both levels.

### 3.2 Construction and state

```rust
let mut bank = Bank::builder(setup, HttpsTransport::new(url)?)   // Setup, Product: re-exported
    .state(&saved_bytes)?            // or .store(FileStore::open(dir)?) then .load()?
    .build();                        // blocking::Bank; client::Bank is the same with .await
bank.synchronize(&credentials)?;     // one-time; Step on challenge
bank.tan_methods(); bank.select_tan_method(id)?; bank.tan_media(&credentials)?; bank.select_tan_medium(name)?;
bank.state_bytes();                  // when no store; `state_changed()` tells when to save
```

The facade does not hand out the core's `Access`; the escape hatch is `execute` (§3.4).
Without the feature `getrandom`, the builder requires `.entropy(..)` before `build` (§8).

### 3.3 The calls

| Need | Facade call |
|---|---|
| accounts | `accounts()` (HKSPA); `known_accounts()` from the UPD without I/O |
| balances | `balance`; result in `Amount` of `-types` |
| transactions booked/pending, paging | `transactions(account, Period)`, pages hidden; an incomplete result is `Err(Error::Incomplete(..))` with what was read inside (§3.7); `Period` clamped to the bank's retention period |
| pending transactions a bank lists on request only | `transactions_with_pending(account, Period)`: as `transactions`, then the list (HKVMK) where the answer named none; never a TAN for it, never an error because of it (`Transactions::pending_list`, `pending_is_complete`, §3.7); `pending_transactions(account)`: the list alone, with its challenge |
| statement overview | `statement_overview(account)` (HKKAU) |
| electronic statements + acknowledgement | `statement_documents(account) -> Documents`; then `acknowledge_documents(&documents)` after the application stored them. Unacknowledged documents are delivered again by the bank: safe |
| single / instant transfer | `prepare_transfer(account, &transfer, speed)` → `submit` |
| transfer between the user's own accounts | `recipient_accounts(account)` (HKCUB), `prepare_internal_transfer(account, &transfer)` → `submit` (HKCUM), which sends it only to an account the bank listed in the same dialog (§3.7); `Service::InternalTransfer` |
| scheduled transfer | `prepare_scheduled_transfer(account, &transfer, date)` checked against lead days; `scheduled_transfers(account)` (each a `Listed` with what it pays), `scheduled_transfers_without_tan(account)` (never a challenge, §3.7), `prepare_change_scheduled`, `prepare_delete_scheduled(&order, reference)` → `submit` (HKCSE, HKCSB, HKCSA, HKCSL) |
| batch transfer | `prepare_batch(account, &[Transfer], BatchOptions)` → `submit` |
| VoP | `submit` may return `Step::Challenge(Payee)`; the mandatory notice text is on the challenge |
| instant payment status | `instant_status(account, &order_id)` (HKIPS), `instant_status_without_tan(account, &order_id)` (never a challenge, §3.7); `OrderReceipt::status()` says final or pending |
| standing orders | `standing_orders(account)` (each a `Listed`), `standing_orders_without_tan(account)` (never a challenge, §3.7), `prepare_standing_order(account, &transfer, Schedule)`, `prepare_change_standing_order(&standing, &transfer, schedule, Effective)`, `prepare_suspend_standing_order`, `prepare_delete_standing_order(&standing, Effective, reference)` → `submit` |
| direct debits | `prepare_debit`, `prepare_debits`; `scheduled_debits(account, Period)`, `debit_batches(account, Period)` (date filter), `cancel_debit(&debit)`, `cancel_debit_batch(&batch)` |
| returning a debit as its payer | `returnable_debits(account, Period)` (HKDSB), `prepare_debit_return(&debit, reason, reference)` → `submit` (HKDSW); `Capabilities::debit_returns() -> DebitReturns { order_data_required, price, period_allowed, retention_days }`; `Service::ReturnableDebits`, `Service::DebitReturn` |
| trusted payees ("PSD2 Whitelist") | `trusted_payees(account)` (HKPWB), `prepare_add_trusted_payee(account, &details, reference)`, `prepare_change_trusted_payee(account, &entry, &details, reference)`, `prepare_remove_trusted_payee(account, &entry, reference)` → `submit` (HKPWE, HKPWA, HKPWL); `Capabilities::trusted_payee_changes() -> TrustedPayeeChanges { entry_name, name, account }`; `Service::{TrustedPayees, AddTrustedPayee, ChangeTrustedPayee, RemoveTrustedPayee}` |
| exemption orders ("Freistellungsaufträge") | `exemption_orders(&[year])` (HKFRD), `prepare_exemption_order(account, &details, reference)`, `prepare_change_exemption_order(account, &order, &details, reference)`, `prepare_delete_exemption_order(account, &order, partner_consent, reference)` → `submit` (HKFRA, HKFRN, HKFRL); `Service::{ExemptionOrders, CreateExemptionOrder, ChangeExemptionOrder, DeleteExemptionOrder}` |
| securities | `depots`, `holdings`, `depot_transactions`, `securities_orders`; placing, changing and cancelling orders through `execute` (tier-1 core operations) |
| TAN methods / media | `tan_methods`, `select_tan_method`, `tan_media`, `select_tan_medium`; media management (activate, remove) through `execute` |
| PIN change, lock, lifting a lock | `change_pin`, `lock_pin`, `unlock_pin` |
| bank directory | feature `directory` |
| persisted state | builder `.state`/`.store`, `state_bytes`, `state_changed`, `save` |
| orders in doubt, accepted orders | `orders_in_doubt()`, `resolve(id)`, `accepted_orders()`, `acknowledge(id)` (§3.5) |
| bank messages | `Reply::bank_messages()` (HIKIM) |
| capabilities | `capabilities()`, per service and optionally per account (§5) |
| anything else | `execute(op)` / `resume_execute` in the facade's dialog |

### 3.4 Dialog ownership

`Bank` holds one slot: `LoggedOut | Open | Suspended(call)`. `login` opens, `logout` ends (also
after errors: `logout` on a closed dialog is `Ok` with nothing sent). Every call runs in the
open dialog; a call that does not need one (`synchronize`, `tan_media` when logged out) opens
and ends its own. While a call is suspended on a challenge, any other call fails with
`Error::Busy` before anything is sent; `resume` continues the suspended call, whatever it was
(login included). The pass-through

```rust
pub fn execute<O: Operation>(&mut self, c: &Credentials, op: O) -> Result<Step<Reply<O::Output>, O>, Error>;
pub fn resume_execute<O: Operation>(&mut self, c: &Credentials, r: Resume<O>) -> Result<Step<Reply<O::Output>, O>, Error>;
```

runs any tier-1 core operation in the facade's dialog, with journal and store as usual. Two
resume functions are unavoidable (a facade call's result is `Request::Value`, a raw
operation's `O::Output`); each challenge says which one applies by the call that returned it,
and a wrong one is `Error::Busy`, nothing sent.

### 3.5 Prepared orders and acknowledgement

```rust
let transfer = Transfer::new("Jürgen Müller", Iban::parse("DE89 3704 0044 0532 0130 00")?, Amount::eur("12.50")?)
    .purpose("Rechnung 42 – Café")
    .ordering_name("Rene Beispiel");            // optional override of the UPD holder
let order = bank.prepare_transfer(&account, &transfer, Speed::Instant)?;  // no I/O
ui.confirm(order.summary())?;                   // debtor, payee, amount, date, kind
for c in order.conversions() {                  // one per converted field and transaction
    ui.show(c.original(), c.sent(), c.replacements());   // "ü"→"ue" at 15, "–"→"-" at 11, "é"→"e" at 20
}
match bank.submit(&credentials, order)? { Step::Done(r) => …, Step::Challenge(c) => … }
```

- `prepare_*` does every check that needs no I/O and fails with nothing sent: capability and
  account permission (`Error::NotOffered`), date against lead days (`Error::DateOutOfRange {
  earliest, latest }`), schema the bank accepts (`NotOffered`), the record's capacity
  (`OrdersUnsettled`), names in the DK set and the purpose conversion
  (`Error::Field(FieldError { field, character, position })` for a character without a mapping;
  never a silent `.`), single-order facts (one transaction, scheme, execution date).
- `PreparedOrder<O>` holds the written document and the core operation; it is bound to the
  `AccessId` and the parameter revision it was prepared under. `submit` re-checks only that
  binding (`Error::Stale`, prepare again) and the capacity; it cannot change what was shown.
  `Debug` redacts names, IBANs and purposes.
- The conversion table (EPC basic set; umlauts and ß spelled out, accented Latin letters to
  their base letter, a few symbols spelled out) is `kontofux_fints_formats::charset`, documented
  as a table, deterministic, tier 1; changing a mapping is a breaking change of `-formats`.
  Opt-out: `Transfer::keep_purpose()` sends the purpose unchanged and fails at `prepare` on a
  character outside the DK set.
- There is no direct transfer call: one path, so the conversion cannot be skipped.

**The summary.** `OrderSummary` is everything
the order sends: `kind`, `instant`, `message_id` (`MsgId`/`PmtInfId`), `account`,
`ordering_name`, `payments`, `total`, `execution_date`, `schedule` (standing orders and their
changes), `held_order_id` (changes), `single_bookings`, `without_payee_verification` (batches),
`collection` (`CollectionSummary::{creditor_id, scheme, sequence}`). `Payment::{name, iban, bic,
amount, purpose, end_to_end_id, mandate}` (`DebitMandate::{id, signed}`); `end_to_end_id` is
`None` only where `NOTPROVIDED` is sent. The writers take the summary (`orders::document`), and the
operation is made from it, so summary and document have one source. A batch (of transfers or of
debits) gives a transaction without an end-to-end id a generated one: the document's random bits
and the transaction's number (`0123456789ABCDEF-2`), the same whenever the kept order is written
again.

**Acknowledgement** (the strict alternative): the journal keeps every **accepted** order until
the application acknowledges it and every **in-doubt** order until it resolves it; it never
drops one. `Limits::max_order_records` (default 32) bounds both together. At the limit,
`prepare_*` and `submit` fail with `Error::OrdersUnsettled { accepted, in_doubt }` before
anything is sent.

```rust
for order in bank.accepted_orders() { app.store_receipt(order)?; bank.acknowledge(order.id())?; }
for order in bank.orders_in_doubt() { ui.ask_user_to_check(order); /* later */ bank.resolve(order.id())?; }
```

**Kept prepared orders and held orders by id.** `PreparedOrder::to_bytes` /
`PreparedOrder::<O>::from_bytes(&[u8]) -> Result<PreparedOrder<O>, Error>`: the order's *recipe*
(the application's fields, account, holder's name, schema as the bank spells it, document id,
binding) in a versioned envelope (`KFPO`, CRC-32, bounded to 16 MiB, strict tags);
reading it writes the document again without the access, so summary, conversions and document are
those that were shown and cannot disagree whatever the bytes say. Errors: `Error::State`
(`NotRecognised`, `TooNew`, `Truncated`, `Corrupt`, `Limit`, `WrongKind` for another `O`), and the
field checks of `prepare_*`. Checks that need the access are not repeated (submit's binding check
stays). Held orders: `PendingTransfer::from_order_id(AccountRef, OrderId)`,
`StandingOrder::from_order_id(AccountRef, OrderId, StandingOrderSchedule)`; `document()` is
`Option`. Changes work as for listed orders (schema of the new document); deletions only where
`HICSLS`/`HICDLS` say "Senden der Auftragsdaten erforderlich" `N`, suspensions never (refused before
sending, `NotOffered`). A prepared change names its held order by id, also when it came from a
listing.

**Held orders through prepare and submit.**
`standing_orders` and `scheduled_transfers` return `Vec<Listed<StandingOrder>>` and
`Vec<Listed<PendingTransfer>>`: `Listed::{order, into_order, payment, execution_date,
ordering_name, diagnostics, problem, to_transfer}`; the document is read with
`kontofux_fints_formats::pain001::read` (bounded to 1 MiB), `payment()` is a `Payment` like the
summary's. A document that is not exactly one readable transfer leaves the order in the list with
`problem()` (`DocumentProblem::{Missing, Unreadable(ReadError), Transfers { read, left_out }}`),
never an error and never dropped. Deletions and suspensions are prepared orders:
`prepare_delete_scheduled(&PendingTransfer, Option<OrderRef>)`,
`prepare_delete_standing_order(&StandingOrder, Effective, Option<OrderRef>)`,
`prepare_suspend_standing_order(&StandingOrder, Suspension, Option<OrderRef>)` →
`PreparedOrder<DeleteScheduledTransfer | DeleteStandingOrder | SuspendStandingOrder>` → `submit`;
`OrderKind::{DeleteScheduledTransfer, DeleteStandingOrder, SuspendStandingOrder}`, the summary
shows the held order (`held_order_id`, `schedule`, what it pays as listed, `execution_date`),
`effective_date` and `suspension`, an empty `message_id` (no document is written). The direct
calls `delete_scheduled`, `delete_standing_order`, `suspend_standing_order` are gone. Dated
changes and deletions of standing orders: `Effective::{Now, From(Date)}` on
`prepare_change_standing_order` and `prepare_delete_standing_order`, checked against the lead days
of `HICDNS`/`HICDLS` (`StandingOrderChanges::{min_lead_days, max_lead_days}`,
`Capabilities::standing_order_deletion() -> StandingOrderDeletion { dated, min_lead_days,
max_lead_days, order_data_required }`). Scheduled transfers have no dated change or deletion in
[Messages] (`HKCSA` carries the new execution date in the document, `HKCSL` has no date). Every
`prepare_*` plans the order as `submit` would (`kontofux_fints::op::preflight`), so what the BPD
forbid (a rhythm or day of a standing order, a dated change, a deletion without the data the bank
asks for, a suspension `HICDUS` rules out) is refused before review. The core adds
`StandingOrder::{with_document, with_execution_time, execution_time}` and
`PendingTransfer::with_document`, so an order known by its id can carry the document it was listed
with. The persistent form of a prepared order is format 3; older formats are refused (no
migration before 1.0, §5.6).

`AcceptedOrder` carries the application's `OrderRef`, kind, time, `OrderId` and the receipt's
status; a successful `submit`'s `Reply` names its `IntentId` so the app can acknowledge right
after saving. Acknowledging is a state change written to the store (no I/O to the bank).

### 3.6 What it re-exports

From the core (tier 1, one definition): `Step`, `Challenge` (+ kinds, prompts, `MatrixCode`,
`PayeeCheck`, `PayeeStatus`), `Resume`, `AnyChallenge`, `Credentials`, `Pin`, `Tan`, `Reply`,
`FeedbackSet`, `Feedback`, `ReturnCode`, `Rejection`, `BankMessage`, the outcome types (§4),
`Setup`, `SetupBuilder`, `Product`, `AccessId`, `BankCode`, `UserId`, `CustomerId`, `Account`,
`AccountRef`, `TanMethod`, `TanMethodId`, `TanMedium`, `TanMediumName`, `Capabilities`,
`Service`, `Availability`, `OrderRef`, `OrderId`, `Limits`, the operation types that appear as
`Step`'s second parameter (in a module `ops`), `client::{Transport, Store}`,
`blocking::{Transport, Store}`, `transport::Error`, `store::{Record, Generation, Error, Kind}`.
From `-types`: `Decimal`, `Currency`, `Amount`, `Iban`, `Bic`, `Date`, `Time`, `Timestamp`.
From `-formats`: the statement model (`Statement`, `Entry`, `Transaction`, …), securities model,
`Conversion`, `Replacement`. `Request`'s helper methods are a crate-private supertrait (no
`#[doc(hidden)]` items on a public trait).

**Version and reach.** `VERSION` (and the core's `kontofux_fints::VERSION`). An
application never needs the core crate: every type that the facade's rustdoc links into another
crate of the family from a signature, a public field or a required trait method is re-exported,
checked by scanning the facade's rustdoc for links into other crates of the family, and kept by
`tests/api/reach.rs`, which names each through the facade.
Main types stay at the root (`EmbeddedChallenge`, `SecurityMethod`, `OrderStage`, `SetupIncomplete`,
`Permission`, `SepaOrder`, `StatementFormat`, `TanPresentation`, `DialogId`, `SegmentId`,
`ElementRef`, `Language`, `Protocol`, `SepaDescriptor`, `Touchdown`, `InvalidReason`, `Weekday`);
details go into modules: `store::Durability`; `env::{Direction, OsEntropy}`; `client::{BlockingStore,
BoxStore, BoxTransport, DynStore, DynTransport}`; `compat` (`Conformance`, `QuirkTable`, `QuirkRule`,
`Match`, `Symptom`, `Quirk`, `Deviation`, `DeviationKind`, `Location`); `feedback` (`Class`, `Known`,
`Scope`, `EndFailure`, `Incomplete`, which would clash with the facade's `Incomplete` at the root);
`protocol` (the core's `Error` that `InDoubt::cause` and `Challenge::not_sent` return, and its
details `SecurityError`, `MessageError`, `EncodeError`, `SegmentError`, `ElementError`, `WireError`,
`CryptoError`, `MediumError`); the outputs and parameters of `execute`'s operations in `ops`
(`OperationKind`, `Paged`, the `*Page` types, `RequestedExecution`, …); the remaining types of the
statement model and of the bank directory in `statement` and `directory`. Left out on purpose: types
that only appear in a `From` implementation of an error (`payload::CollectError`,
`charset::Unconvertible`).

### 3.7 Decisions of the implementation

The facade follows §3.1–§3.6 with these decisions:

- `prepare_transfer(account, transfer, Speed)` and `prepare_scheduled_transfer(account, transfer,
  date)` instead of one call with `When::On`: the two return different operations
  (`PreparedOrder<CreditTransfer>`, `PreparedOrder<ScheduledTransfer>`), so one signature cannot
  return both. A batch's ordering name is `BatchOptions::ordering_name`.
- The account holder's name from the user parameter data is converted to the basic SEPA set
  where it is outside the DK set, and the conversion is listed with the others: it is the user's
  own name, which the bank replaces anyway, and refusing it would block every payment of such a
  user. An ordering name the application gives is checked strictly.
- `Error::DateOutOfRange { earliest, latest: Option<Date> }`: without the bank's figures there is
  no upper bound. `Error` has, beside §4.4, `Cancelled`, `DialogGone`, `Setup`, `Choice`, `State`,
  `Store` (all reachable by an application); `Other` keeps the core's classification.
- Electronic statements: `statement_documents` follows touchdown points only while no
  acknowledgement is required; the first answer that needs one ends the call, because the
  acknowledgement must be the very next message [Messages C.9.4]. `acknowledge_documents` is then
  the next call (else `Error::Stale`, nothing sent); `Documents::has_more` says to fetch again.
- `Incomplete` carries what was read as the call's value type (`partial::<V>()`). `Read::suppressed`
  is counted (`Transactions::suppressed_diagnostics`), not an error: entries that could not be read
  are recorded in the statement itself (`Statement::unreadable`), independent of the cap on
  diagnostics, and they are what makes a result incomplete. The record keeps the bank's text of
  the entry (`Unreadable::content`, bounded by `Limits::max_text_len`, not in `Debug`).
- `transactions_with_pending` is a call of its own, not an option of `transactions`: an application
  that does not use it sends and gets what it did. Its result is the same `Transactions`, its
  challenge type the same `Statement`: what `transactions` returns and continues, with the list
  added. What became of the list is `Transactions::pending_list() -> &PendingList`
  (`#[non_exhaustive]`: `NotRequested`, `InStatement`, `Listed`, `Incomplete { gaps }`, `NotOffered`,
  `NotPermitted`, `TanRequired`, `Failed(PendingFailure)`), also for `transactions`. Whether they are
  all is `Transactions::pending_is_complete()`, not a method of the enum, because it depends on the
  period too: never for one that ends in the past. `PendingFailure` keeps the classification of the error (`dialog()`, `remedy()`,
  its text) and not the error, so that `Transactions` stays `Clone`, `Eq` and `UnwindSafe`; the
  codes are `Transactions::pending_feedback()`. The statement's pending transactions win over the
  list, because no field tells two items of the two sources to be the same. A pending document
  without any does not suppress the list: a bank may send it always and name them in its list only.
  Its "none" stands (`InStatement`) where the list is not offered, not permitted, needs a TAN
  or is refused (9xxx, dialog open, no code about the login): such a bank answers so every time, and
  an application would keep what is gone for ever. A list that was lost, cannot be read or broke off
  after a page is `Failed`, and so is a refusal that ended the dialog, is about the login (also 9030,
  9040) or is for maintenance (9997) or technical reasons (9999).
- **Standing orders and scheduled transfers in a segment version the library does not know** are
  counted as `Incomplete::EntriesLeftOut` (`Gap::EntriesLeftOut`), with those it can read inside: an
  application that keeps the list must be able to tell "none" from "not understood". An answer
  without any order is an empty list with 3010 and also with a success code alone (0020, or 0010 for
  the message where the bank has no code for the request). With only a warning, such as an approval
  that is open (3955) or more that there is (3080), it is `Error::Rejected` and the dialog stays open.
  Orders sent with a warning that they are not all (3000, 3080, no 3040) are
  `Gap::CutWithoutContinuation`.
- **Requests the user did not ask for** (`standing_orders_without_tan`, `scheduled_transfers_without_tan`,
  `instant_status_without_tan`) are calls of their own that return `Result<Reply<_>, Error>`, not a `Step`: there is no
  challenge to handle, and today's calls stay as they are. A list the bank gives only with a TAN is
  `NotOffered::AuthenticationRequired` both ways, refused before sending (`HIPINS`, or learned) and
  after a 9075 although `HIPINS` exempts it, so that an application has one case to handle. A 9075 that
  ended the dialog stays `Error::Rejected`, because the application has to log in again. In the
  protocol library the switch is `without_tan()` on `StandingOrders`, `ScheduledTransfers` and `InstantStatus`, as on
  `PendingTransactions` and `RecipientAccounts`.
- **Internal transfers** ("SEPA-Übertrag" [Messages C.10.2.8.2]) take the same `Transfer` as every other
  transfer (`Transfer::to_recipient` fills it from the bank's list) and a call of their own, because
  the bank decides the kind, not the application: `prepare_transfer` never turns into one, nor back.
  The rule that the recipients are fetched before a transfer is kept by `submit`, not by the
  application: the facade remembers the lists read in the open dialog (forgotten when it closes);
  without one it sends `HKCUB` first, without the possibility of a TAN, because the challenge type of
  `submit` is the order's. An IBAN (or BIC) the list does not have is `Error::Field` (`NotListed`)
  before the transfer is sent. The payee's name comes from the bank and is converted to the DK set
  where it is outside it, listed like every conversion. Prepared orders of the kind are kept in
  format 3 as well: an older version refuses them (`StateError::Corrupt`), it never misreads them.
- **A returned debit** is a value of its own (`ReturnableDebit`), not a transaction of a statement: the
  bank lists it, or the application puts it together from a statement where the bank identifies debits
  by their data. What is missing for that is `Error::Field` when the return is prepared
  (`Field::{CreditorName, CreditorIban, CreditorBic, DebitId}`). The summary shows it with the reason
  and the bank's price (`OrderSummary::debit_return`), and its payment is what comes back. A debit the
  bank lists as returned is refused.
- **Trusted payees** belong to the user, not to an account. Their services are offered if the user
  parameter data permit them for any account or in an `HIUPD` without one (Formals E.3), and the
  account a call takes is named only to a bank that asks for it. A change sends exactly the elements
  the bank lets be changed; one that would change another is `Error::NotOffered`, never sent in part.
  Removing the whole list at once ("Alle Einträge") is not offered, because the segment demands the id
  of one entry with it. An entry counts for the login that listed it; where the list was read in the
  dialog, submitting an order on an entry the last one does not have unchanged is refused
  (`Field::TrustedPayee`), and an order takes its entry out of that list.
  `OrderSummary::trusted_payee` shows the entry and what it becomes; the documentation of the calls
  says that payments may then need no TAN.
- **Exemption orders** belong to the user, too. An entry counts for the login that listed it and is
  checked at `submit` as for trusted payees (`Field::ExemptionOrder`), so the list read last should
  have the years the order is valid in. A list the bank cut in a version of the request that cannot
  continue it is `Error::Incomplete` with what was read (`Gap::CutWithoutContinuation`). Certificates
  of the tax office are listed (`ExemptionKind::Certificate`), but neither changed nor deleted; nor is
  an order that may be held at another institution the bank answers for
  (`ExemptionOrder::bank_is_unclear`). A change replaces everything the user declares; a deletion
  repeats what the bank listed, because the bank compares it. A joint order without the partner's
  agreement is refused (`Field::PartnerConsent`), and one that is none never mentions a partner, so
  the summary shows exactly what is sent. Legal limits are not checked: they change, and the allowance
  counts for all banks together. All of it is tax data and in no `Debug` output, trace or error.
- The less common fields of the statement model are getters that return `Option` or an empty
  slice, and the values behind them are boxed: a statement without them stays as small as before.
- The login synchronises again only for the bank's 9391, not for an access that was never
  synchronised (whose first synchronisation is followed by the user's choice of a TAN method).
- After a PIN change or a lock in doubt, and after a confirmed lock, nothing more is sent with the
  PIN that signed it: no dialog end, no repeated answer in a new dialog (ARCHITECTURE §12). 9800
  alone leaves them in doubt (ARCHITECTURE §10.3). The same where the lifting of a lock is in doubt
  or cancelled.
- After a restart, `resume` continues a challenge of an order, a login, a PIN change or lock; a
  reading call that spanned pages is `Busy` (its pages are gone): discard the challenge, read again.
- Payment documents carry `xsi:schemaLocation`: every DK example has it and the widely used
  implementations send it; a batch's explicit end-to-end ids must be unique.
- The facade does not open an anonymous dialog, so `NotOffered::AnonymousDialog` does not arise in
  it; `synchronize` brings the bank parameter data.

## 4. Outcome and error model (both layers)

### 4.1 The question "what happened to my order"

Answered by one rule and one function, independent of the dialog's fate:

| Result of an order call | `OrderOutcome` | Meaning |
|---|---|---|
| `Ok(Step::Done(reply))` | `Accepted` | the bank accepted it; `OrderReceipt::status()` says executed, scheduled, or (instant) pending |
| `Ok(Step::Challenge(_))` | `AwaitingUser` | not executed; nothing is lost while the challenge is kept |
| `Err(e)`, `e.order_fate() == NotExecuted` | `NotExecuted` | declined or never sent; safe to change and submit again |
| `Err(Error::InDoubt(d))` | `InDoubt` | may or may not have been executed; never resubmit automatically |

```rust
pub enum OrderFate { NotExecuted, InDoubt, Executed }            // complete by definition; Executed only for the facade's PinChanged
pub enum OrderOutcome { Accepted, AwaitingUser, NotExecuted, InDoubt }   // complete by definition
pub fn order_outcome<D, O: Operation>(result: &Result<Step<D, O>, Error>) -> OrderOutcome;
```

Invariants, enforced in the one place that settles a request (§7) and tested per row of its
decision table:

1. An `Err` never hides an accepted order. Anything that fails after acceptance (ending the
   dialog, writing the store) is a `Diagnostic` on the successful `Reply`.
2. Every error after an order may have left the machine that does not settle it definitely is
   `Error::InDoubt`, with the cause inside. No other variant means "in doubt".
3. Dropping a pending order challenge on any path makes the order in doubt.
4. A rejected later attempt never clears an earlier doubt; only an acceptance replaces it.
5. The journal always exists, in memory without a store, so `orders_in_doubt()` is right for
   the life of the process; the store adds durability only.

### 4.2 Core `Error`

```rust
#[non_exhaustive]
pub enum Error {
    // the user's credentials: never retried by the library, nothing executed
    WrongPin(Refusal),          // 9340, 9942 at any scope: do not reuse this PIN
    AccessLocked(Refusal),      // 9930, 9931; 3938 (temporary) ends the login
    NewLoginData(Refusal),      // 3072: the bank changed user/customer id; new ids if sent
    WrongTan(TanRefusal),       // problem(): TanProblem { Wrong, AlreadyUsed, TimedOut, ApprovalRefused }
    // the order
    Rejected(Rejection),        // declined, not executed; dialog_ended()
    InDoubt(InDoubt),           // reason(): DoubtReason, intent(), reference(), feedback(), source(), credentials_refusal()
    // reaching the bank, nothing in doubt
    Transport(transport::Error),
    Protocol(ProtocolError),    // unreadable or rule-breaking answer; UnreadInitialisation: a login answer never read
    Limit(LimitExceeded),
    Security(SecurityError),
    // refused before sending
    NotOffered(NotOffered),     // bank, UPD or capability says no
    Invalid(EncodeError),       // the request cannot be encoded
    Setup(SetupRequired),
    Choice(SetupError),
    OrdersUnsettled(Unsettled), // the order record is full (§3.5)
    Store(store::Error),
    // the dialog and continuations
    Cancelled,                  // a TAN or payee challenge; a decoupled order approval is InDoubt
    DialogGone(DialogGone),     // the bank forgot the dialog, nothing was authorised: answer again safely
                                // (a PIN change or lock: InDoubt)
    Busy,                       // another call holds the dialog
    WrongAccess,
    State(StateError),
}
#[non_exhaustive] pub enum DoubtReason { NoAnswer, UnreadableAnswer, AnswerOpen, StatusUnknown, ChallengeDropped, Interrupted }
impl Error {
    pub fn order_fate(&self) -> OrderFate;          // InDoubt only for Error::InDoubt; check it before remedy()
    pub fn dialog(&self) -> DialogFate;             // Alive | Closed | Unknown; says nothing about the order
    pub fn feedback(&self) -> Option<&FeedbackSet>; // every return code, for every variant from an answer
    pub fn deviations(&self) -> &[Deviation];
    pub fn is_retryable(&self) -> bool;             // nothing sent, transient
    pub fn remedy(&self) -> Remedy;                 // #[non_exhaustive]: RetryLater, RetryWithUser, AskForPin, AskForTan, CheckAccount, Resynchronize, ChooseTanMethod, UpdateLoginData, ContactBank, FixRequest, Settle
}
impl Remedy { pub fn of_refusal(feedback: &FeedbackSet, aborted: bool) -> Option<Remedy>; } // the codes' rule both error types share
```

- **The error and the record agree**: `order_fate()` is `InDoubt`
  exactly when the record holds the order in doubt; a cancelled decoupled approval of an order is
  `InDoubt` (`ChallengeDropped`), never `Cancelled`. A refused PIN always surfaces as a PIN
  problem: an order in doubt whose answer (or the login of the new dialog of a repeated status
  request) refused the credentials keeps `order_fate() == InDoubt`, names the refusal in
  `InDoubt::credentials_refusal`, and its `remedy()` is the refusal's (`AskForPin`).

- `Refusal`, `TanRefusal`, `Rejection`, `InDoubt`, `DialogGone`, `NotOffered`: opaque, with
  `feedback()` (all codes, texts, parameters) and `codes()` (those that decided). Raw bank
  codes are never lost and never the only information.
- `#[non_exhaustive]`: `Error`, `DoubtReason`, `TanProblem`, `Remedy`, every payload's inner
  kind enum, `Known`, `Class`. Exhaustive: `OrderFate`, `OrderOutcome`, `DialogFate`,
  `Delivery`, `Step`.
- A request that is not an order maps every "answer open" case to `Protocol`, never to
  `Rejected`.
- `remedy()` is the one thing a UI must match on; variants may grow without breaking it.

### 4.3 Bank answers that are not errors

`Reply` (accessors `value()`, `into_value()`, `feedback()`, `deviations()`, `quirks()`,
`diagnostics()`, `bank_messages()`): warnings, bank messages and accepted deviations ride on a
success. `Diagnostic` (`#[non_exhaustive]`: `DialogEnd`, `NotSaved`, `Incomplete`) reports what
did not go fully right; the facade turns `Incomplete` into `Error::Incomplete`.

### 4.4 Facade `Error`

Flat, own enum: the core's cases with the **same payload types** (re-exported) plus the
facade's own; no `Bank(kontofux_fints::Error)` wrapper:

```rust
#[non_exhaustive]
pub enum Error {
    WrongPin(Refusal), AccessLocked(Refusal), NewLoginData(Refusal), WrongTan(TanRefusal),
    Rejected(Rejection), InDoubt(InDoubt), Transport(TransportError), Protocol(ProtocolError), Limit(LimitExceeded),
    NotOffered(NotOffered), OrdersUnsettled(Unsettled), Setup(SetupRequired), Choice(SetupError), State(StateError),
    Store(store::Error), Cancelled, DialogGone(DialogGone), Busy, NotLoggedIn, Stale,
    Field(FieldError), DateOutOfRange { earliest: Date, latest: Option<Date> }, Incomplete(Incomplete), // Gap::{EntriesLeftOut, CutWithoutContinuation, UnreadableEntries, Inconsistent}; never for an order's receipt
    Statement(ReadError), Document(WriteError),
    PinChanged(Box<Reply<()>>), // order_fate() Executed, remedy() UpdateLoginData: store the new PIN
    Other(OtherError),          // opaque: every other core error (misuse a facade user does not reach); source() is the core error
}
```

`order_fate()`, `dialog()`, `feedback()`, `remedy()` as in the core. `From<kontofux_fints::Error>`
maps variant to variant; a unit test per core variant guards the mapping.

## 5. Absorbing FinTS change without breaking applications

1. **Neutral request/response types.** Operations hold banking fields (account, amount, dates,
   document), outputs are banking values (`Balances`, `OrderReceipt`, pages of documents),
   never segment structs. Which segment version encodes them is decided at send time from the
   BPD, internally. A new version is an internal mapping; a field that only a new version
   carries is a new accessor returning `Option` (minor).
2. **Version negotiation is internal.** No version number in a tier-1 signature except
   `Quirk::CapSegmentVersion` (data, `SegmentId` + `u16`). `Setup` may pin the protocol only.
3. **Capability queries instead of version knowledge**:

```rust
impl AccessState { pub fn capabilities(&self) -> Capabilities<'_>; }
impl Capabilities<'_> {
    pub fn service(&self, s: Service, account: Option<&Account>) -> Availability; // Offered{tan: TanNeed} | NotOffered | BankDecides
    pub fn statement_formats(&self) -> Vec<StatementFormat>;        // camt, MT940
    pub fn camt_versions(&self) -> Vec<SepaDescriptor>;
    pub fn statement_retention_days(&self, f: StatementFormat) -> Option<u16>;
    pub fn lead_days(&self, s: Service) -> Option<RangeInclusive<u16>>;   // scheduled transfer, standing orders
    pub fn max_batch_transactions(&self, s: Service) -> Option<u32>;
    pub fn single_bookings_allowed(&self, s: Service) -> Option<bool>;  // None: the parameters do not say
    pub fn max_checked_transactions(&self) -> Option<u32>;          // payee check of a batch; None: no limit or no check
    pub fn pin_length(&self) -> PinLength;                          // { min, max }, each None if not stated
    pub fn sepa_schemas(&self, o: SepaOrder) -> Vec<SepaDescriptor>;    // own list of the transaction, else HISPAS
    pub fn standing_order_changes(&self) -> Option<StandingOrderChanges>;
    pub fn payee_verification(&self) -> Availability;
    pub fn segment_tan_need(&self, segment: SegmentId) -> TanNeed;  // one business transaction, whatever the UPD say
    pub fn parameters_age(&self) -> ParametersAge;                  // for BPD/UPD refresh
}
#[non_exhaustive] pub enum Service { Balance, Statement, PendingTransactions, Transfer, InternalTransfer, InstantTransfer, InstantStatus, ScheduledTransfer, BatchTransfer, StandingOrders, DirectDebitCore, DirectDebitB2b, ReturnableDebits, DebitReturn, TrustedPayees, AddTrustedPayee, ChangeTrustedPayee, RemoveTrustedPayee, ExemptionOrders, CreateExemptionOrder, ChangeExemptionOrder, DeleteExemptionOrder, ElectronicStatements, Securities, SecuritiesTransactions, TanMedia, PinChange, AccessLock, PinUnlock, /* … */ }
```

   `Account::limit` and `Account::transaction_limit` give the limits the UPD state (Formals E.3).
   `BankDecides` covers "UPD-Verwendung" = 1: the library sends and lets the bank
   answer instead of refusing locally.
4. **Unknown values preserved.** `ReturnCode` holds any `u16`; `Known` is
   `#[non_exhaustive]`; every enum decoded from bank data has an `Other(raw)` variant (aws-sdk
   pattern) instead of failing the segment; unknown parameter segments stay in the state raw;
   deviations are reported, bounded (`Limits::max_deviations`).
5. **Quirks extensible at run time.** `QuirkTable::builtin().with(QuirkRule::new(Match::…,
   [Quirk::…], note))` in `Setup`; with `serde`, rules load from the application's
   configuration. New built-in rules and new `Quirk` variants are minor releases.
6. **Persisted state versioned.** `AccessState`, challenges and store records carry a format
   version; a reader refuses a newer one (`StateError::TooNew`), never half-reads. Before
   1.0 an older one is refused too (the format version is bumped, without a migration). From 1.0 every older
   format is read, tested with stored vectors, and order records (journal) are never dropped.
   BPD/UPD are persisted as the bank's segments and decoded on load, so a decoder fix or a
   newly supported version applies to stored parameters without re-synchronising.

## 6. Shared value types: `kontofux-fints-types`

One leaf crate, no dependencies (`serde` optional), owns `Decimal`, `Currency`, `Amount`,
`Iban`, `Bic`, `BankCode`, `Date`, `Time`, `Timestamp`, `InvalidValue`. Core, formats and
banks depend on it and re-export it; formats still does not depend on the core, so there is no
cycle (rustls-pki-types / `http` pattern), and no crate converts these values through strings.

| Type | Semantics |
|---|---|
| `Decimal` | `i64` mantissa, scale `0..=18` (FinTS 15 digits, camt 18 digits). **Numeric** `Eq`, `Ord`, `Hash` (`12.5 == 12.50`); `mantissa()`, `scale()` for the exact form; `normalized()`, `checked_add/sub`, `negated()`, `rescale(scale) -> Option` (exact only), `to_minor_units(scale) -> Option<i64>`, `from_minor_units`. No float conversions, no `Mul`/`Div`. `parse`/`FromStr`: ISO only: optional `-`, digits, optionally one `.` and digits; no `+`, no comma, no `.5`, no `3.`, no grouping. The FinTS and SWIFT readers check their own comma syntax and translate it before calling `parse`; there is no public comma parser. `Display`: ISO |
| `Currency` | three ASCII upper-case letters |
| `Amount` | `Decimal` + `Currency`; `checked_add` fails on a currency mismatch; `Amount::eur(&str)` |
| `Iban` | `parse` accepts the electronic form and the print form (groups of four, single spaces), letters in either case (normalised to upper case), nothing else; country length table (ISO 13616 registry, all SEPA countries), mod-97. `as_str()` electronic; `Debug` prints country only (`Iban(DE…)`); no `Display` |
| `Bic` | 8 or 11 characters, structure checked; `Debug` and `Display` allowed |
| `BankCode` | country + national code (`BankCode::germany("12345678")`) |
| `Date`, `Time`, `Timestamp` | validated Gregorian, years 1..=9999; `Ord`; ISO `parse`/`Display`; `checked_add_days`, `days_until`, `weekday`; no clock |
| `InvalidValue` | `kind()` (which type), `reason()` (`#[non_exhaustive]`) |

Not here: `Pin`, `Tan`, `AccountRef`, `OrderRef`, `SegmentId` (FinTS-specific, core). Fields
are private; every constructor validates; there is no unchecked constructor.

Details of the implementation: `Amount` keeps its two public fields (each valid on its
own, every pair a valid amount; `Amount::new` exists); `Decimal::new(units, scale)` is the
`from_minor_units`; `Iban::parse`, `Bic::parse`, `Currency::new`, `BankCode::{germany, new}`, and
`FromStr` for all text forms; `InvalidValue::new(kind, reason)` is public so that the family's
other crates describe their own values (`kind()` is a `&'static str`), with the reasons of the
core's former `InvalidReason` plus `Malformed`; `Weekday` is part of the crate; no `serde`
feature (nothing persists these types through serde).

## 7. Driver structure

Decision: **one sans-IO call machine that both drivers step**; no macros, no twin copies.

Alternatives weighed: (a) a generic executor writing the logic once as `async fn` over an I/O
trait whose blocking form returns ready futures, polled with `Waker::noop()` (stable since
1.85): least code and no runtime, but the logic hides in compiler-generated state machines,
cannot be unit-tested without an executor, and a pending future in the blocking driver becomes
a run-time error; (b) `maybe-async`-style proc macros: a dependency and a proc macro, against
the project's rule; (c) `macro_rules!`: rustfmt and the size metric cannot see it.
The machine fits the engine's own `Transmit`/`receive` style and makes the state that crosses
calls (an order in doubt, an order superseded by a new attempt) explicit.

The machine is the crate-private `driver::Machine` (setup, state, journal, slot, clock, entropy,
trace). A call is a plain function returning `driver::Next<'a, T>`:

```rust
// crate-private: driver::next
pub(crate) enum Next<'a, T> {
    Ready(T),
    Send(Outbound, OnSent<'a, T>),       // Box<dyn FnOnce(&mut Machine, Outbound, Result<Vec<u8>, transport::Error>) -> Next<'a, T>>
    Persist(Write, OnPersisted<'a, T>),  // Box<dyn FnOnce(&mut Machine, Write, Result<(), store::Error>) -> Next<'a, T>>
}
```

Each driver flavour performs the effects in one small loop (the only duplicated lines). A
continuation takes exactly the result of its own effect, so a call can never be fed the wrong
input or stepped after it finished (no state the no-panic rule would have to treat as
impossible), and the sequencing reads top to bottom (`next.then(m, |m, value| …)`).

- `Write` names its moment (`When::BeforeOrder | BeforeStatusRequest | AfterAnswer | BeforeReturn | Requested`)
  instead of separate flush functions; the machine decides what a failed write means.
- The store is never optional inside: without one the access uses a `MemoryStore` value, so
  the journal always exists (§4.1 rule 5).
- Cancellation: the slot (`Idle | Open | Suspended | InFlight`) is set to `InFlight` before a
  request is sent; a dropped future leaves it there, and the next call sees it, closes the
  dialog and keeps the intent as in doubt (`DoubtReason::Interrupted`).
  **Cancel token:** `cancel::CancelToken` (`new`, `cancel`, `is_cancelled`;
  clones share it) on the access (`AccessBuilder::cancel_token`, `Access::set_cancel_token`,
  `Access::cancel_token`) and the facade (`BankBuilder::cancel_token`, `Bank::set_cancel_token`,
  `Bank::cancel_token`). Both drivers check it before every request (cancelled: `transport::Error`
  `Kind::Cancelled`, `Delivery::NotSent`, nothing sent); the blocking driver passes it to
  `blocking::Transport::round_trip_cancellable(&mut self, &[u8], &CancelToken)` (provided: refuses
  to start when cancelled, else `round_trip`), which `-http` overrides (resolving, connecting,
  handshake, writing, waiting, polled every 50 ms). An order request cancelled with
  `Delivery::Unknown` is `InDoubt(DoubtReason::Interrupted)`, recorded before it left.
- **The access owns its one dialog** (the slot): `open`, `execute`, `resume` (one function,
  one result type, finds the suspended call itself, also after a restart), `pages`, `end`.
  Dialogs of their own (`synchronize`, `tan_media`) are always ended by the machine, also after
  a resumed challenge: whether a call has a dialog of its own is persisted in its challenge
  (ARCHITECTURE.md §10). A challenge holds a token of the access, so a dropped challenge closes
  the dialog.

Facade: the same pattern one level up. A facade call is a sans-IO plan that yields a core call
(execute or resume on the access) or its finished result and is fed the core's result;
`client::Bank` and `blocking::Bank` each have a short loop and one-line methods. Full rustdoc
sits on `blocking::Bank`; the async twin's docs are one line plus a link. A text test
(`tests/api/parity.rs`) checks that both have the same method names and parameters.

## 8. Contracts for implementors

**Transport** (`transport` module docs, one reason per rule):

1. Send each request **at most once**: no automatic retry, no replay on a reset pooled
   connection, no HTTP/2 or 0-RTT retry. The journal cannot see a duplicate below it.
2. Follow **no redirect**; a 3xx is `Kind::Status(code)` with `Delivery::Unknown`. A redirect
   would re-post the PIN and the order to another host.
3. `https` only, certificate validation always on, no proxy taken from the environment (only
   one the application configures explicitly).
4. `Delivery::NotSent` only when certain that no byte of the request was written to the
   connection; anything else is `Unknown`.
5. Timeouts and a response size bound; do not log the request (it holds the PIN); erase copies.

`kontofux-fints-testkit::contract::transport_contract(make)` (feature `transport-contract`,
which adds `rustls` to the testkit only, with a fixed test CA checked into the repository): a
local TLS server counts requests and checks (a) a normal round trip, (b) connection closed
after the request was read → `Unknown`, exactly one request, (c) 307 → error, no request to the
target, (d) 500 → `Status`, one request, (e) oversized body → `TooLarge`, (f) slow server →
`Timeout`, (g) closed port → `NotSent`. Returns `Result<(), Violation>` naming the rule.
`-http` runs it in its own tests.

**Store**: atomic replacement, durable as `store::Durability` asks (`Required` for the write-ahead intent and the application's `save`/`acknowledge`/`resolve`/discard,
`BestEffort` for the rest, whose loss leaves the record on the safe side; a store may treat every
write as `Required`); `replace(access, expected, record, durability)`; compare-and-swap on the generation (`Conflict`,
nothing changed, on a stale or unexpected-`None` write); the generation changes with every
successful replace; records isolated per `AccessId`; bounded reads; no silent failure.
`contract::store_contract(open)` / `store_contract_async(open)`, where each `open()` reaches
the same backing storage: empty load, create, conflict on stale and on `None` over an existing
record, unchanged after conflict, survives reopen, isolation, size limit. `-store-fs` and the
testkit's memory store run it.

**Entropy**: the trait doc is a contract: "a cryptographically secure generator". Long-term RSA keys (`KeyFile::create`, `begin_key_change`,
`SoftwareKey::generate`) take OS randomness unconditionally; the session key comes from
`Cryptography::new_session_key()`; `Entropy` keeps only the PSS salt and protocol references.
Without the `getrandom` feature the builder has no default: `AccessBuilder<T, S, E =
Unset>`; `.entropy(e)` sets it; `build`/`load` exist for `Set`, and for `Unset` only with
`getrandom` (an added impl, so the feature stays additive). The testkit's deterministic source
is `InsecureCountingEntropy`, with "never outside tests" in its docs.

**Clock**: UTC, need not be monotonic; used for record times and date checks only.

**Details.** `env::{Unset, Set, EntropyChoice}` (sealed); `BankBuilder<T, S, E>`
follows. The contract checks also exist as `transport_contract_async`/`store_contract_async`
(awaited in the implementor's runtime); a transport is built for a `contract::Endpoint` (URL, test
root, 1 s timeout, 64 KiB bound) and additionally checked for (h) no replay of a request whose
kept-alive connection the server closed after reading it. Not checkable from a test, so only
documented: no proxy from the environment, `https` only, no logging. The store contract checks a
1 MiB record (kept whole or refused with `TooLarge`, nothing changed). The test PKI lives in
`crates/kontofux-fints-testkit/src/contract/transport/pki/` (root key not kept).

## 9. Documenting the stable API

Every tier-1 item follows these rules:

- rustdoc with a one-line summary, then what it does in banking terms; `# Errors` listing each
  error case and what the application should do; `# Panics` only if it can (it should not);
  `# Examples` as a compiled doctest, offline and testkit-based (set-up lines hidden with `#`),
  for **every entry point of `kontofux-fints-banking`** and of the core's operation level
  (`Access` methods, each operation's constructor). Intra-doc links instead of plain names.
- Crate-level `//!` docs: a quick start and a map of the crate; the README is included with
  `#![doc = include_str!("../README.md")]` so its code is doctested.
- Feature-gated items: `#![cfg_attr(docsrs, feature(doc_cfg))]` plus
  `#[cfg_attr(docsrs, doc(cfg(feature = "…")))]`, and `[package.metadata.docs.rs]
  all-features = true, rustdoc-args = ["--cfg", "docsrs"]`; tier-2 items carry the
  "**Unstable:**" banner (§2.1).
- Lints for the stable crates: `missing_docs` (warn, `-D warnings` in CI), `clippy::missing_errors_doc`,
  `clippy::missing_panics_doc`, `rustdoc::broken_intra_doc_links` as errors.
- `GUIDE.md` is the narrative tutorial and links into rustdoc instead of repeating
  signatures; runnable `examples/` per crate.

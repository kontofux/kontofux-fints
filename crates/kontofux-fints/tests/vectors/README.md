# Conformance vectors

Raw FinTS 3.0 messages, byte for byte (ISO 8859-1 text, binary data in
`@len@` elements). They are loaded by `tests/conformance` with `vector!` and
seed the fuzz corpora. All data are synthetic: no real bank, user,
credential or product registration.

The files were written for this project: once with small generator
scripts that are not part of the repository, then checked by hand against
the segment tables of the specification. The files are authoritative;
change them directly and keep the tables below in step. The exception are
the local-only examples of the specification (`pintan/`, `formals/`, last
section), which are not part of the repository.

## `dialogs/`: golden exchanges

One directory per scenario, one file per message in dialog order:
`NN-<step>.request.fints` is what the engine must send (compared byte for
byte), `NN-<step>.response.fints` is the bank's answer fed to `receive`.

The world of every exchange (`tests/conformance/support/fixture.rs`):

| | |
|---|---|
| Bank | `280:12345678`, BPD version 12 (13 in `login_exempt`), default language 1 (HIKOM) |
| User / customer | `testuser`, PIN `12345`, TAN `123456` |
| Product | `EXAMPLEPRODUCT`, version `1.0`; language and protocol left to the defaults |
| Clock | 4 December 2026, 12:00:00 (`20261204`, `120000`) |
| Entropy | bytes 0, 1, 2, … (wrapping), a fresh sequence per dialog |
| System id | `SYSID0001` (assigned in `sync`) |
| TAN methods | 912 "Smart-TAN optic" (HHD 1.4), 913 "App-Freigabe" (Decoupled, 5 polls, 2 s) |

The PIN/TAN envelope follows the rules documented in
`src/security.rs` ("The PIN/TAN envelope", [PINTAN B.9]): fillers `1:999:1`,
`6:10:16`, `2:2:13:@8@<8 zero bytes>:5:1`, key number and version `0`,
signature id `1`, and the control reference `1 + u32::from_be_bytes` of four
entropy bytes per signed message (66052, 67438088, 134810124, 202182160).

| Scenario | Messages | Source |
|---|---|---|
| `anonymous` | init (HKIDN 9999999999, HKVVB 0/0/0, HKTAN #6 process 4) → BPD; end | [Formals C.5], [PINTAN B.4.3.1] |
| `sync` | signed init with HKSYN mode 0, system id 0, function 999 → HISYN, 3920; signed end | [Formals C.8], [PINTAN B.8.2] |
| `login_tan` | init with HKTAN #7 process 4 (HKIDN), function 912 → 0030 + HITAN challenge; HKTAN process 2 with TAN → UPD; end | [PINTAN B.4.3.3] |
| `login_exempt` | init → 3076, HITAN `noref`/`nochallenge`, new BPD (13) and UPD (4) | [PINTAN B.4.3.3] (A), [Formals C.3.2.2, C.3.2.3] |
| `decoupled` | init with 913 → 3955; HKTAN process S → 3956; HKTAN process S → approved, UPD; end | [PINTAN B.4.3.4] |
| `login_rejected` | the init of `login_tan` → HIRMG 9050 + 9800, HIRMS 9942 for the PIN (HNSHA, element 4,1) | [Formals B.7.5.2, B.7.6], [Codes B.4] |
| `versions` | after `login_tan`: the next init sends UPD version 3 (`01-reinit.request`); answered with HIUPA version 0 (`02-upd0.response`), after which the next init sends 0 again (the request of `login_tan`) | [Formals C.3.1.3, E.2] |

Bank answers carry HISHV [Formals D.4] and HITABS [PINTAN C.3.1.1 c)], typed as
`HishvV3` and `HitabsV5` (tested in `segments/parameters.rs` and `segments/media.rs`).

## `business/`: golden exchanges of business transactions

See `business/README.md`.

## `services/`: golden exchanges of the account services

Electronic statements, statement overview, PIN change, mobile phone and TAN
generator management. See `services/README.md`.

## `messages/`: single messages

| File | Content | Source |
|---|---|---|
| `messages/abort.response.fints` | the abort message after a failed initialisation: dialog id `unbekannt`, HIRMG 9800 + 9050, neither signed nor encrypted | [Formals B.7.6] |

## `pintan/`, `formals/`: local-only examples of the specification

The examples printed in the specification are copyrighted by Die Deutsche
Kreditwirtschaft and are not part of the repository. A developer who has the
documents can transcribe them into these paths (CONTRIBUTING.md,
"Local-only specification vectors"); `tests/conformance` then also checks the
library against them (`support::spec`), and skips those checks with a message
where a file is absent. The synthetic vectors above cover the same code.

| File | Source | Change against the document |
|---|---|---|
| `pintan/F.2.2-dialog-init.request.fints` | [PINTAN F.2.2 a)] | `<Daten>` replaced by the segments shown, HKVVB in version 3, size computed |
| `pintan/F.2.5-dialog-end.response.fints` | [PINTAN F.2.5 b)] | `<Daten>` replaced by the segments shown, size computed |
| `formals/B.7.6-abort.response.fints` | [Formals B.7.6] | the abort message's fixed structure with codes 9800 and 9185 |

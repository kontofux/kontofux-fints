# Business transaction vectors

Golden exchanges of whole business transactions, used by
`tests/conformance/business/exchanges/`. Same conventions and the same
world as `../README.md` (bank `280:12345678`, user `testuser`, PIN `12345`,
TAN `123456`, 4 December 2026 12:00:00, a fresh entropy sequence per
dialog, system id `SYSID0001`, method 912). All data are synthetic.

None of them is an example of the specification: the business chapters of
[Messages] and [VOP] contain no complete messages (VOP E.8 has only
diagrams). They are built strictly from the segment tables, with the
canonical segment examples of the conformance modules under
`tests/conformance/business/`.

## The banks

| Directory | Content | Source |
|---|---|---|
| `bank/` | `01-bpd.response`: answer to the anonymous initialisation of `../dialogs/anonymous` with BPD 20: HIBPA, HIKOM, HISHV, HIPINS (TAN needed for HKSAL, HKKAZ, HKCAZ, HKCCS, HKIPZ, HKCSE, HKCCM, HKCDE, HKCDL; not for HKSPA, HKCDB), HITANS 6/7, HITABS, HISPAS 3 (pain.001.001.09, pain.008.001.08), HISALS 8, HIKAZS 7, HICAZS 1 (camt.052.001.08 only), HICCSS 1, HIIPZS 2, HICSES 1, HICCMS 1, HICDES/HICDBS/HICDLS 1. `02-sync.request`: the synchronisation of `../dialogs/sync` with BPD version 20 (its answer and end are reused). `03-login.*`: the login with HKTAN #7 process 4 (HKIDN), answered with 3076, the UPD (version 3, account `1234567890`, all transactions allowed) and the filler HITAN | [Formals C.3, C.5, C.8, D, E], [PINTAN B.4.3.3 (A)] |
| `vop-bank/` | the same with BPD 21, which adds HIVPPS (pain.002.001.10; HKCCS, HKCSE, HKCCM, HKIPZ, HKIPM, HKCDE need a check) and HIVPAS, and HKVPP/HKVPA (no TAN) to HIPINS; the login answer of `bank/` is reused | [VOP C.10.7.1] |
| `internal-bank/` | the BPD of `bank/` as version 22 with HICUBS 1 (`N`) and HICUMS 1 (purpose codes, pain.001.001.09), HKCUB and HKCUM (no TAN) in HIPINS; the login answer's UPD also permits both | [Messages C.10.2.8.2, D] |
| `return-bank/` | the BPD of `bank/` as version 22 with HIDSBS 1 (`N:J:56`) and HIDSWS 1 (`N`, 3,50 EUR), HKDSB (no TAN) and HKDSW (TAN) in HIPINS; the login answer's UPD also permits both | [Messages C.10.2.5.2, C.10.2.5.3, D] |
| `trust-bank/` | the BPD of `bank/` as version 22 with HIPWES 2 (`N`), HIPWAS 2 (`N:J:J:N`), HIPWBS 2 (`N:N`) and HIPWLS 1 (`N:N:N`), HKPWB (no TAN), HKPWE, HKPWA and HKPWL (TAN) in HIPINS; the login answer's UPD also permits the four | [Messages C.11.4, D] |
| `exempt-bank/` | the BPD of `bank/` as version 22 with HIFRDS 4 (`N:N:N`), HIFRAS, HIFRNS and HIFRLS 1, HKFRD (no TAN), HKFRA, HKFRN and HKFRL (TAN) in HIPINS; the login answer's UPD also permits the four | [Messages C.9.1, D] |
| `pending-bank/` | the BPD of `bank/` as version 22 with HIVMKS 1 (`J:N`) and HKVMK (no TAN) in HIPINS; the login answer's UPD also permits HKVMK | [Messages C.2.1.1.5, D] |

Only one camt and one pain.002 format is offered, so that the request is
determined by the BPD and not by a choice of the engine.

## Scenarios (dialog `DIALOGB001`, message 1 is the login)

| Directory | Messages | Source |
|---|---|---|
| `accounts` | HKSPA (all accounts) → HISPA with one `ktz` | [Messages C.10.1.3] |
| `balance` | HKSAL 8 + HKTAN process 4 → 3076, HISAL, filler HITAN | [Messages C.2.1.2], [PINTAN B.4.2.1.1 2b (A)] |
| `statement-mt940` | HKKAZ 7 + HKTAN → 3040 with touchdown `0054-11-18-13.16.27.302113` (the value of Messages E.7.2), first MT940 fragment; HKKAZ with the touchdown + HKTAN → rest | [Messages C.2.1.1.1], [Formals B.6.3] |
| `statement-camt` | HKCAZ 1 + HKTAN → 3040 `CAMT-PAGE-2`, one booked camt.052; repeated with touchdown → one booked and one pending document | [Messages C.2.3.1.1], [Formals B.6.3] |
| `pending` | HKVMK 1 (account as `ktv`, no HKTAN: HIPINS exempts it) → 3040 with touchdown `VMK-PAGE-2`, MT942 cut inside `:86:`; HKVMK with the touchdown → rest | [Messages C.2.1.1.5], [Formals B.6.3] |
| `internal-list` | HKCUB 1 → 3040 with touchdown `CUB-PAGE-2`, HICUB with one account (Name 1, Kontoart, product); HKCUB with the touchdown → HICUB with one account of two names | [Messages C.10.2.8.2.1], [Formals B.6.3] |
| `internal-transfer` | HKCUM 1 (no HKTAN: HIPINS exempts it) → 0010 and 3070 with the processing reference, no data segment | [Messages C.10.2.8.2.2] |
| `return-list` | HKDSB 1 for November (no TAN) → HIDSB 1: the debit `DSB-0001` of 49,90 EUR, not returned | [Messages C.10.2.5.3] |
| `return-debit` | HKDSW 1 with all data, `MD06` and the id + HKTAN → challenge; TAN → 0020, no data segment | [Messages C.10.2.5.2], [PINTAN B.4.2.1.1] |
| `trust-list` | HKPWB 2 without an account (no TAN) → HIPWB 2: the entry `PWB-0001` | [Messages C.11.4.3.2] |
| `trust-add`, `trust-change`, `trust-remove` | in the same dialog, each + HKTAN → challenge; TAN → 0020: HKPWE 2 with HIPWE `PWB-0002`; HKPWA 2 of `PWB-0001` with the two names the bank lets be changed; HKPWL 1 of `PWB-0001` by its id | [Messages C.11.4.1.2, C.11.4.2.2, C.11.4.4], [PINTAN B.4.2.1.1] |
| `exempt-list` | HKFRD 4 for 2026 and 2027 (no TAN) → HIFRD 4: the order `FSA-0001` until revoked with one account it does not apply to, and a certificate of the tax office | [Messages C.9.1.1.3] |
| `exempt-create`, `exempt-change`, `exempt-delete` | in the same dialog, each + HKTAN → challenge; TAN → 0020: HKFRA 1 of a joint order with the partner's consent and HIFRA `FSA-0002`; HKFRN 1 and HKFRL 1 of `FSA-0001` | [Messages C.9.1.2, C.9.1.3, C.9.1.4], [PINTAN B.4.2.1.1] |
| `transfer`, `instant`, `scheduled`, `batch` | order (HKCCS 1, HKIPZ 2, HKCSE 1, HKCCM 1 with control sum) + HKTAN process 4 → 0030, HITAN challenge; HKTAN process 2 with TAN → 0020, HITAN process 2 and the order's answer (HIIPZ, HICSE) referring to that HKTAN | [Messages C.10.2.1, C.10.2.9.1, C.10.2.2.1, C.10.3.1.1], [PINTAN B.4.2.1.1] |
| `standing-create` | HKCDE + HKTAN → challenge; TAN → HICDE `STO-0001` | [Messages C.10.2.3.1] |
| `standing-delete` | HKCDB (no TAN) → HICDB; HKCDL of the listed order + HKTAN → challenge; TAN → 0020 | [Messages C.10.2.3.4, C.10.2.3.6] |
| `vop-match` | HKVPP + HKCCS + HKTAN → 0025, 3091, HIVPP RCVC, 0030 and HITAN; TAN → 0020 | [VOP E.8.1.1.1] |
| `vop-close-match`, `vop-no-match`, `vop-not-applicable` | HKVPP + HKCCS + HKTAN → 3090 (HKVPP), 3945 (HKTAN), HIVPP RVMC with name / RVNM / RVNA with reason, notice; HKVPA + HKCCS + HKTAN → 0030, HITAN; TAN → 0020 | [VOP C.10.7.1, E.8.1.1.2] |
| `vop-batch` | as above with HKCCM and a pain.002 report in HIVPP | [VOP C.10.7.1.1] |
| `tan-media` | in the world of `../dialogs` (BPD 12): initialisation with HKTAN process 4 (HKTAB) and HKTAB `0+A` → 3076, HITAB with a generator and a phone; signed end | [PINTAN B.4.3.1.3, C.3.1.1] |

Decisions the vectors fix for the engine: HKTAN follows the
order segment, HKVPP precedes it [VOP E.8.1]; the answer to HKTAN process 2
refers to that HKTAN (segment 3) also for the order's codes and response
segments; HKIPZ sends "Umwandlung nach SEPA-Überweisung zulässig" as N
(mandatory because HIIPZS allows the conversion [Messages C.10.2.9.1.2];
the caller did not ask for one); HKCCM leaves "Einzelbuchung gewünscht" out when single bookings are not
wanted; the dialog end of each scenario is not repeated (see
`../dialogs`).

## Direct debits

Built like the others; dialog `DIALOGB001`.

| Directory | Messages | Source |
|---|---|---|
| `debit-bank/` | BPD 22: the BPD of `bank/` plus HIDSES 2 (CORE lead times `0;1;2;120000;0;2;5;120000`, at most `0;0;90`, pain.008.001.08), HIBSES 2 (`0;1;120000`, `0;90`), HIDMES 2 (`0;0;2;120000`, `0;0;90`, 1000 debits, sum required, no single bookings), HIDBSS 2 (no limit, no period, pain.008.001.08), HIDSLS 1 (no order data); HIPINS with HKDSE, HKBSE, HKDME, HKDSL (TAN) and HKDBS (no TAN). The synchronisation and login as in `bank/`; the login answer's UPD also permits HKDSE, HKBSE, HKDME, HKDBS, HKDSL | [Messages C.10.2.5.4.2, C.10.2.5.4.6, C.10.2.5.4.7, C.10.2.6.2.2, C.10.3.2.2.2, D] |
| `debit` | HKDSE 2 (pain.008, 96-byte synthetic document) + HKTAN process 4 → 0030, HITAN; TAN → 0020, HIDSE 2 `DEBIT-2026-0001` | [Messages C.10.2.5.4.2], [PINTAN B.4.2.1.1] |
| `debit-b2b` | HKBSE 2 + HKTAN → challenge; TAN → HIBSE 2 `B2B-2026-0001` | [Messages C.10.2.6.2.2] |
| `debit-batch` | HKDME 2 with the sum `72,:EUR` (required), "Einzelbuchung gewünscht" left out + HKTAN → challenge; TAN → HIDME 2 `BATCH-2026-0001` | [Messages C.10.3.2.2.2] |
| `debit-list` | HKDBS 2 naming pain.008.001.08 (no TAN) → HIDBS 2: the debit `DEBIT-2026-0001`, C-code 3 (Delete), changeable, state 1 | [Messages C.10.2.5.4.6] |
| `debit-cancel` | the list of `debit-list`; HKDSL 1 without order data (HIDSLS says N) + HKTAN → challenge; TAN → 0020 | [Messages C.10.2.5.4.7] |

Decisions the vectors fix for the engine: a direct debit goes out with no
Verification of Payee; the highest version the bank offers is used (2 for
HKDSE, HKBSE, HKDME, HKDBS); the list request names the schemas of the
transaction's parameters (HIDBSS 2), and the cancellation leaves
descriptor and document out where the bank does not require them.

## The securities bank ([Messages C.4])

In the same world as the other scenarios.

| Directory | Messages | Source |
|---|---|---|
| `securities-bank` | `01-bpd.response` with BPD 22: HIPINS (TAN for HKWPO, HKWOA, HKWPS; none for HKWPD, HKWDU, HKWSO), HIWPDS 6 (`J:J:J`), HIWDUS 5 (90 days), HIWPOS 5, HIWSOS 5 (no order copies), HIWOAS 4, HIWPSS 3 (depot required); `02-sync.request` with BPD version 22; `03-login.*` answered with 3076 and the UPD with the giro account and the depot `9900000001` (Kontoart 50, no IBAN, the securities transactions allowed) | [Messages C.4], [Formals E.3] |
| `securities-depot` | HKWPD 6 → 3040 `WPD-PAGE-2`, MT 535 cut inside `:35B:`; HKWPD with the touchdown → 0020, the rest | [Messages C.4.3.1], [Formals B.6.3] |
| `securities-turnovers` | HKWDU 5 for November → HIWDU with an MT 536 without movements | [Messages C.4.3.2] |
| `securities-order` | HKWPO 5 with an MT 502 + HKTAN process 4 → 0030, challenge; TAN → 0010, HIWPO `WPO-0001`/`4711`, status 1 | [Messages C.4.1.2.3], [PINTAN B.4.2.1.1] |
| `securities-confirm` | the order of `securities-order` held back after the TAN: HIRMG/HIRMS 3060, HIWPO "Erneutes Senden erforderlich" `J`, `WPO-0001`, the reason as "Auftragsbezogene Informationen"; the confirmation HKWPO with `WPO-0001` and the unchanged MT 502 (no "Referenz auf wichtige Informationen": BPD 22 has "Wichtige Informationen verpflichtend" `N`) + HKTAN process 4 → challenge `ORDER-WPO-2`; TAN → 0010, HIWPO `WPO-0001`/`4711`, status 1 | [Messages C.4 "Angemessenheit", C.4.1.2.3], [Codes] 3060 |
| `securities-status` | HKWSO 5 ("Orderauskunft gewünscht" empty) → two HIWSO, one known by its Ordernummer only | [Messages C.4.2.2.3] |
| `securities-cancel` | HKWPS 3 + HKTAN → challenge; TAN → 0020, HIWPS status 5 | [Messages C.4.1.4] |

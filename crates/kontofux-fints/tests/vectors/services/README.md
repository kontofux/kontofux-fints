# Account services vectors

Golden exchanges of the account services, used by
`tests/conformance/business/exchanges/services.rs`. Same conventions and the
same world as `../business/README.md` (bank `280:12345678`, user `testuser`,
PIN `12345`, TAN `123456`, 4 December 2026 12:00:00, a fresh entropy
sequence per dialog, system id `SYSID0001`, method 912, dialog
`DIALOGB001` whose message 1 is the login). All data are synthetic; none of
the messages is an example of the specification, they are built from the
segment tables.

| Directory | Messages | Source |
|---|---|---|
| `bank/` | BPD 22: the BPD 20 of `../business/bank` plus HIEKPS 2 (number allowed, receipt required, no entry count, not base64), HIKAUS 3, HIQTGS 1, HIPAES 1, HIMTRS 3 (no SMS account, contact consent supported), HIMTFS 3, HITSYS 1 (neither card number nor sequence); HIPINS adds HKEKP:J, HKKAU:N, HKQTG:N, HKPAE:J, HKMTR:J, HKMTF:N, HKTSY:N. Synchronisation and login as in `../business/bank` with BPD version 22; the UPD also permit HKEKP, HKKAU, HKQTG | [Formals C.3, C.5, C.8, D], [Messages C.2.5.2, C.2.1.1.4.3, C.9.4], [PINTAN C.1.1, C.3.3, C.3.4] |
| `statement-pdf` | HKEKP 2 + HKTAN 4 → 3076, HIEKP 2 with the PDF (not base64), period, number 11 of 2026, account, name, file name and receipt code `QTG-2026-11`; HKQTG with that code in the next message → 0020 | [Messages C.2.5.2, C.9.4], [PINTAN B.4.2.1.1 2b (A)] |
| `statement-overview` | HKKAU 3 (no TAN) → two HIKAU 3: number 11, receipt open, fetchable; document `DOC-2026-10`, acknowledged | [Messages C.2.1.1.4.3] |
| `pin-change` | HKPAE (new PIN `54321`) + HKTAN 4 → 0030, challenge; HKTAN 2 with the TAN, signed with the old PIN → 0020 "PIN geändert"; HKEND signed with the new PIN | [PINTAN C.1.1, B.4.3.1.1, B.4.2.1.1] |
| `mobile` | HKMTR 3 (`01701234567` as "Mein Handy", contact consent N because HIMTRS makes it mandatory) + HKTAN 4 → challenge; TAN → 0020 and 3939; HKMTF 3 with code `ACT-4711` (no TAN) → 0020 | [PINTAN C.3.4.1.1, C.3.4.2.1] |
| `generator-sync` | dialog `DIALOGB002` of its own: initialisation with HKTAN 4 naming HKTSY → 3076 and 3931; HKTSY (ATC 12345, TAN 987654) alone → 0020; end | [PINTAN B.4.3.1, B.4.3.1.4, C.3.3] |


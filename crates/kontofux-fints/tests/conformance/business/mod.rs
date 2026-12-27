//! Business transactions [Messages C], [VOP C.10.7]: each segment version
//! with its table (status, format, length, code values), an example decoded,
//! the canonical encoding and the round trip, as in [`crate::segments`];
//! the touchdown mechanics [Formals B.6.3]; and golden exchanges of whole
//! transactions through the sans-IO engine ([`exchanges`]).
//!
//! The conventions of [`crate::segments`] apply unchanged (`Missing`,
//! `Malformed`, `LengthExceeded`, `EncodeError::Missing`/`NotAllowed`), and
//! so do its helpers [`missing`](crate::segments::missing),
//! [`malformed`](crate::segments::malformed) and
//! [`too_long`](crate::segments::too_long). Values every module uses (the
//! user's account, the payee, amounts, SEPA documents) are in [`values`].
//!
//! # Coverage
//!
//! | Specification | Segments (versions) | Module |
//! |---|---|---|
//! | [Messages C.10.1.3] SEPA-Kontoverbindung anfordern, HISPAS with the pain schemas | HKSPA, HISPA, HISPAS (1, 2, 3) | [`accounts`] |
//! | [Messages C.2.1.2] Saldenabfrage | HKSAL, HISAL, HISALS (6, 7, 8) | [`balance`] |
//! | [Messages C.2.1.1.1] Kontoumsätze MT940/MT942 | HKKAZ, HIKAZ, HIKAZS (6, 7) | [`statement`] |
//! | [Messages C.2.3.1.1] Kontoumsätze camt.052 | HKCAZ, HICAZ, HICAZS (1) | [`camt`] |
//! | [Messages C.2.1.1.5] Vormerkposten MT942 | HKVMK, HIVMK, HIVMKS (1) | [`pending`] |
//! | [Formals B.6.3] Aufsetzpunkt, code 3040, 9210 | touchdown in HIRMS and the requests | [`touchdown`] |
//! | [Messages C.10.2.1] SEPA-Einzelüberweisung | HKCCS, HICCSS (1) | [`transfer`] |
//! | [Messages C.10.2.9, C.10.3.5] Instant Payment, single and batch | HKIPZ, HIIPZ, HIIPZS, HKIPM, HIIPM, HIIPMS (1, 2) | [`instant`] |
//! | [Messages C.10.2.8.2] SEPA-Übertrag: Empfängerkonten, Überweisung auf ein Empfängerkonto | HKCUB, HICUB, HICUBS, HKCUM, HICUMS (1) | [`internal`] |
//! | [Messages C.10.2.2] Terminierte SEPA-Überweisung | HKCSE, HICSE, HICSES (1) | [`scheduled`] |
//! | [Messages C.10.3.1] SEPA-Sammelüberweisung | HKCCM, HICCMS (1) | [`batch`] |
//! | [Messages C.10.2.5, C.10.2.6, C.10.3.2, C.10.3.3] SEPA-Lastschriften, CORE and B2B | HKDSE, HKBSE, HKDME, HKBME (1, 2), HKDBS, HKBBS (1, 2), HKDMB, HKBMB, HKDSA, HKBSA, HKDSL, HKBSL, HKDML, HKBML (1), their answers and parameters; coded lead times | [`debit`] |
//! | [Messages C.10.2.3] SEPA-Daueraufträge | HKCDE, HICDE, HICDES, HKCDN, HICDN, HICDNS, HKCDB, HICDB, HICDBS, HKCDL, HICDLS (1) | [`standing`] |
//! | [Messages C.4] Wertpapiere: Depotaufstellung, Depotumsätze, Wertpapierorder, Orderstatus, Orderänderung, Orderstreichung | HKWPD, HIWPD, HIWPDS (6), HKWDU, HIWDU, HIWDUS (5), HKWPO, HIWPO, HIWPOS (5), HKWSO, HIWSO, HIWSOS (5), HKWOA, HIWOA, HIWOAS (4), HKWPS, HIWPS, HIWPSS (3) | [`securities`] |
//! | [Messages C.9.1] Freistellung von Zinserträgen: the user's exemption orders | HKFRD, HIFRD, HIFRDS (2, 3, 4), HKFRA, HIFRA, HIFRAS, HKFRN, HIFRNS, HKFRL, HIFRLS (1) | [`exemption`] |
//! | [Messages C.11.4] PSD2 Whitelists: the user's trusted payees | HKPWB, HIPWB, HIPWBS, HKPWE, HIPWE, HIPWES, HKPWA, HIPWAS (1, 2), HKPWL, HIPWLS (1) | [`trusted`] |
//! | [VOP C.10.7, D, E.8.1], [Codes] Verification of Payee | HKVPP, HIVPP, HIVPPS, HKVPA, HIVPAS, HKVOO, HIVOO, HIVOOS (1); result and return codes; flow rules | [`vop`] |
//! | [Messages C.2.1.1.3, C.2.1.1.4, C.2.3.1.2.1, C.2.5, C.9.4] Elektronischer Kontoauszug, Übersicht, Empfangsquittung | HKEKA, HIEKA, HIEKAS (3 to 6), HKEKP, HIEKP, HIEKPS (1, 2), HKECA, HIECA, HIECAS (1), HKKAU, HIKAU, HIKAUS (1 to 3), HKQTG, HIQTGS (1) | [`electronic`] |
//! | [PINTAN B.4.2.1.1, B.4.3.1.3], [VOP E.8.1] whole transactions | golden exchanges | [`exchanges`] |
//!
//! Versions: every version the 2022 Messages document (and VOP 1.02)
//! defines for these transactions, which is what banks offer today
//! (docs/RESEARCH.md R 25); each source module records its decision.

mod accounts;
mod balance;
mod batch;
mod camt;
mod debit;
mod electronic;
pub(crate) mod exchanges;
mod exemption;
mod instant;
mod internal;
mod older;
mod pending;
mod scheduled;
mod securities;
mod standing;
mod statement;
mod touchdown;
mod transfer;
mod trusted;
mod values;
mod vop;

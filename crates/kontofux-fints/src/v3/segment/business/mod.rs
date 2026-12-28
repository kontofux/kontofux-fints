//! The segments of the business transactions of Messages and VOP: one
//! module per transaction, one struct per segment version, the parameter
//! segment (`HIxxxS`) beside its request and response.
//!
//! | Module | Transaction | Segments | Source |
//! |---|---|---|---|
//! | [`accounts`] | SEPA-Kontoverbindung anfordern | HKSPA, HISPA, HISPAS | Messages C.10.1.3 |
//! | [`balance`] | Saldenabfrage | HKSAL, HISAL, HISALS | Messages C.2.1.2 |
//! | [`statement`] | Kontoumsätze (MT940) | HKKAZ, HIKAZ, HIKAZS | Messages C.2.1.1.1 |
//! | [`camt`] | Kontoumsätze camt | HKCAZ, HICAZ, HICAZS | Messages C.2.3.1.1 |
//! | [`pending`] | Vormerkposten anfordern (MT942) | HKVMK, HIVMK, HIVMKS | Messages C.2.1.1.5 |
//! | [`debit`] | SEPA-Lastschriften, CORE and B2B, single and batch: submit, list, change, cancel; the debtor's side: list, return | HKDSE, HKBSE, HKDME, HKBME, HKDBS, HKBBS, HKDMB, HKBMB, HKDSA, HKBSA, HKDSL, HKBSL, HKDML, HKBML, HKDSB, HKDSW and their answers and parameters | Messages C.10.2.5, C.10.2.6, C.10.3.2, C.10.3.3 |
//! | [`transfer`] | SEPA-Einzelüberweisung | HKCCS, HICCSS | Messages C.10.2.1 |
//! | [`instant`] | SEPA Instant Payment, single and batch | HKIPZ, HIIPZ, HIIPZS, HKIPM, HIIPM, HIIPMS, status HKIPS, HIIPS, HIIPSS | Messages C.10.2.9, C.10.3.5 |
//! | [`internal`] | SEPA-Übertrag: Empfängerkonten, Überweisung auf ein Empfängerkonto | HKCUB, HICUB, HICUBS, HKCUM, HICUMS | Messages C.10.2.8.2 |
//! | [`scheduled`] | Terminierte SEPA-Überweisung | HKCSE, HICSE, HICSES | Messages C.10.2.2 |
//! | [`batch`] | SEPA-Sammelüberweisung | HKCCM, HICCMS | Messages C.10.3.1 |
//! | [`standing`] | SEPA-Daueraufträge | HKCDE, HKCDB, HKCDN, HKCDL and their answers and parameters | Messages C.10.2.3 |
//! | [`electronic`] | Elektronischer Kontoauszug, Übersicht Kontoauszüge, Empfangsquittung | HKEKA, HKEKP, HKECA, HKKAU, HKQTG and their answers and parameters | Messages C.2.1.1.3, C.2.1.1.4, C.2.3.1.2, C.2.5, C.9.4 |
//! | [`securities`] | Wertpapiere: Depotaufstellung, Depotumsätze, Wertpapierorder, Orderstatus, Orderänderung, Orderstreichung | HKWPD, HKWDU, HKWPO, HKWSO, HKWOA, HKWPS and their answers and parameters | Messages C.4 |
//! | [`trusted`] | PSD2 Whitelist: abrufen, anlegen, ändern, löschen | HKPWB, HKPWE, HKPWA, HKPWL and their answers and parameters | Messages C.11.4 |
//! | [`exemption`] | Freistellungsdaten: abfragen, anlegen, ändern, löschen | HKFRD, HKFRA, HKFRN, HKFRL and their answers and parameters | Messages C.9.1 |
//! | [`vop`] | Namensabgleich (Verification of Payee) | HKVPP, HIVPP, HIVPPS, HKVPA, HIVPAS; opt-out HKVOO, HIVOO, HIVOOS | VOP C.10.7 |
//!
//! Each parameter segment starts with the three elements of Formals D.6
//! (`max_orders`, `min_signatures`, `security_class`, see
//! [`parameters`](super::parameters)) followed by its own parameter group.
//!
//! # Adding a transaction
//!
//! A new business transaction (direct debits HKDSE/HKDME, electronic
//! statements HKEKA/HKEKP, the statement overview HKKAU, securities, …) is a
//! new module here, declared with one `pub mod` line; a new version of a
//! segment is a new struct and a new variant of its `#[non_exhaustive]`
//! family enum in the existing module. Nothing shared changes: the groups of
//! Messages B live in [`group`](super::group), the element formats in
//! [`element`](super::element).
//!
//! Every segment is a table ([`segment!`](crate::segment)); its codec and
//! its conditional rules come from the table; the conditions that depend on
//! the bank's parameters are checked by the operations in [`crate::op`].

pub mod accounts;
pub mod balance;
pub mod batch;
pub mod camt;
pub mod debit;
pub mod electronic;
pub mod exemption;
pub mod instant;
pub mod internal;
pub mod pending;
pub mod scheduled;
pub mod securities;
pub mod standing;
pub mod statement;
pub mod transfer;
pub mod trusted;
pub mod vop;

use super::element::An;

/// Auftragsidentifikation (`an ..99`, Messages D): the bank's technical id
/// of a scheduled transfer or standing order, needed to change or delete it.
pub type OrderId = An<99>;

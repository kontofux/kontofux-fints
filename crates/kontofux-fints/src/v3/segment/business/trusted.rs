//! Verwalten von PSD2 Whitelists: the user's trusted payees
//! [Messages C.11.4].
//!
//! PSD2 exempts payments to a payee on the user's list from strong customer
//! authentication. The list belongs to the user, not to an account ("Das
//! Anlegen eines Whitelist-Eintrags ist auf den Benutzer bezogen. Es besteht
//! kein direkter Kontobezug" [Messages C.11.4.1.2]).
//!
//! | Segments | Transaction | Versions | Source |
//! |---|---|---|---|
//! | HKPWB, HIPWB, HIPWBS | list the entries | 1, 2 | Messages C.11.4.3 |
//! | HKPWE, HIPWE, HIPWES | add an entry | 1, 2 | Messages C.11.4.1 |
//! | HKPWA, HIPWAS | change an entry | 1, 2 | Messages C.11.4.2 |
//! | HKPWL, HIPWLS | delete entries | 1 | Messages C.11.4.4 |
//!
//! The two versions of a request have the same elements. They differ in
//! their conditions, which depend on the BPD and are the operations' to
//! follow ([`crate::op`]):
//!
//! | Element | Version 1 | Version 2 |
//! |---|---|---|
//! | "Kontoverbindung international Auftraggeber" where the bank does not require it | O | N (HKPWB: O) |
//! | the data of an HKPWA | O | M where the bank lets them be changed, N otherwise |
//!
//! No data segment answers HKPWA and HKPWL: 0020 or 9010/9160.

use super::debit::{family, parameters};
use crate::types::{Bic, Iban, Touchdown};
use crate::v3::segment::element::{An, Num};
use crate::v3::segment::group::Kti;

/// Technische Kennung (`an ..99`, Messages D): names an entry of the list.
pub type EntryId = An<99>;

crate::group! {
    /// Kontoverbindung international Begünstigter as a request writes it:
    /// a `kti` [Messages B.3.2] of which "IBAN und bei Nicht-Verbrauchern
    /// auch BIC" are given [Messages C.11.4.1.1], so that the BIC, which the
    /// general form demands with every IBAN, may be absent.
    ///
    /// Wire form: `DE02120300000000202051` or
    /// `DE02120300000000202051:BYLADEM1001`.
    #[derive(Clone, PartialEq, Eq)]
    pub struct TrustedAccount {
        /// IBAN (`an ..34`).
        iban: Iban [M],
        /// BIC (`an ..11`).
        bic: Option<Bic> [O],
    }
}

crate::group! {
    /// "Parameter Eintrag in einer PSD2 Whitelist anlegen" and, in version
    /// 1, "… ändern" [Messages D], where version 1 of the segments may leave
    /// them out.
    ///
    /// Wire form: `N`.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub struct OwnAccountParameters: may_be_empty {
        /// Eigene Kontoverbindung erforderlich (`jn`, M).
        own_account_required: Option<bool> [M tolerated],
    }
}

crate::group! {
    /// Parameter Eintrag in einer PSD2 Whitelist ändern, version 2
    /// [Messages D].
    ///
    /// Wire form: `N:J:J:N`.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub struct ChangeEntryParameters {
        /// Eigene Kontoverbindung erforderlich (`jn`, M).
        own_account_required: bool [M],
        /// Ändern Name Whitelist-Eintrag erlaubt (`jn`, M).
        entry_name_changeable: bool [M],
        /// Ändern SEPA-Name Begünstigter erlaubt (`jn`, M).
        payee_name_changeable: bool [M],
        /// Ändern Kontoverbindung international Begünstigter erlaubt (`jn`,
        /// M).
        account_changeable: bool [M],
    }
}

crate::group! {
    /// Parameter Einträge einer PSD2 Whitelist abrufen, version 1 [Messages
    /// D].
    ///
    /// Wire form: `N:N`.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub struct ListEntriesParameters {
        /// Eigene Kontoverbindung erforderlich (`jn`, M).
        own_account_required: bool [M],
        /// Eingabe Anzahl Einträge erlaubt (`jn`, M).
        max_entries_allowed: bool [M],
    }
}

crate::group! {
    /// Parameter Eintrag aus einer PSD2 Whitelist löschen, version 1
    /// [Messages D].
    ///
    /// Wire form: `N:J:N`.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub struct DeleteEntryParameters {
        /// Eigene Kontoverbindung erforderlich (`jn`, M).
        own_account_required: bool [M],
        /// Senden der Whitelist-Daten erforderlich (`jn`, M).
        entry_data_required: bool [M],
        /// Alle Einträge löschen erlaubt (`jn`, M).
        delete_all_allowed: bool [M],
    }
}

/// Declares a version of HKPWB.
macro_rules! list_request {
    ($(#[$meta:meta])* $name:ident: $id:literal version $version:literal) => {
        crate::segment! {
            $(#[$meta])*
            pub struct $name: $id version $version, Request {
                /// Kontoverbindung international Auftraggeber (`kti`, C: M if
                /// "Eigene Kontoverbindung erforderlich" (BPD) = J, O
                /// otherwise).
                account: Option<Kti> [C personal],
                /// Maximale Anzahl Einträge (`num ..4`, C: > 0, O if "Eingabe
                /// Anzahl Einträge erlaubt" (BPD) = J, N otherwise).
                max_entries: Option<Num<4>> [C nonzero],
                /// Aufsetzpunkt (`an ..35`, C: M if the bank returned one).
                touchdown: Option<Touchdown> [C],
            }
        }
    };
}

list_request! {
    /// Einträge einer PSD2 Whitelist abrufen, version 1: Messages
    /// C.11.4.3.1 "Kundenauftrag".
    HkpwbV1: "HKPWB" version 1
}

list_request! {
    /// Einträge einer PSD2 Whitelist abrufen, version 2: Messages
    /// C.11.4.3.2 "Kundenauftrag".
    HkpwbV2: "HKPWB" version 2
}

crate::segment! {
    /// Einträge einer PSD2 Whitelist rückmelden, version 1: Messages
    /// C.11.4.3.1 "Kreditinstitutsrückmeldung". One per entry.
    pub struct HipwbV1: "HIPWB" version 1, Response {
        /// Technische Kennung (`an ..99`, M).
        id: EntryId [M],
        /// Name Whitelist-Eintrag (`an ..70`, O): the user's name for the
        /// entry.
        entry_name: Option<An<70>> [O personal],
        /// SEPA-Name Begünstigter (`an ..70`, O).
        payee_name: Option<An<70>> [O personal],
        /// Kontoverbindung international Begünstigter (`kti`, O).
        payee_account: Option<Kti> [O personal],
    }
}

crate::segment! {
    /// Einträge einer PSD2 Whitelist rückmelden, version 2: Messages
    /// C.11.4.3.2 "Kreditinstitutsrückmeldung". One per entry. The elements
    /// after the id are mandatory; an entry without one of them is still an
    /// entry the user has to see.
    pub struct HipwbV2: "HIPWB" version 2, Response {
        /// Technische Kennung (`an ..99`, M).
        id: EntryId [M],
        /// Name Whitelist-Eintrag (`an ..70`, M).
        entry_name: Option<An<70>> [M tolerated personal],
        /// SEPA-Name Begünstigter (`an ..70`, M).
        payee_name: Option<An<70>> [M tolerated personal],
        /// Kontoverbindung international Begünstigter (`kti`, M).
        payee_account: Option<Kti> [M tolerated personal],
    }
}

parameters! {
    /// Einträge einer PSD2 Whitelist abrufen Parameter, version 1: Messages
    /// C.11.4.3.1 "Bankparameterdaten".
    HipwbsV1: "HIPWBS" version 1, ListEntriesParameters
}

parameters! {
    /// Einträge einer PSD2 Whitelist abrufen Parameter, version 2: Messages
    /// C.11.4.3.2 "Bankparameterdaten".
    HipwbsV2: "HIPWBS" version 2, ListEntriesParameters
}

/// Declares a version of HKPWE.
macro_rules! add_request {
    ($(#[$meta:meta])* $name:ident: $id:literal version $version:literal) => {
        crate::segment! {
            $(#[$meta])*
            pub struct $name: $id version $version, Request {
                /// Kontoverbindung international Auftraggeber (`kti`, C: M if
                /// "Eigene Kontoverbindung erforderlich" (BPD) = J; otherwise
                /// O in version 1, N in version 2).
                account: Option<Kti> [C personal],
                /// Name Whitelist-Eintrag (`an ..70`, M).
                entry_name: An<70> [M personal],
                /// SEPA-Name Begünstigter (`an ..70`, M).
                payee_name: An<70> [M personal],
                /// Kontoverbindung international Begünstigter (`kti`, M).
                payee_account: TrustedAccount [M personal],
            }
        }
    };
}

add_request! {
    /// Eintrag in einer PSD2 Whitelist anlegen, version 1: Messages
    /// C.11.4.1.1 "Kundenauftrag".
    HkpweV1: "HKPWE" version 1
}

add_request! {
    /// Eintrag in einer PSD2 Whitelist anlegen, version 2: Messages
    /// C.11.4.1.2 "Kundenauftrag".
    HkpweV2: "HKPWE" version 2
}

/// Declares a version of HIPWE.
macro_rules! added {
    ($(#[$meta:meta])* $name:ident: $id:literal version $version:literal) => {
        crate::segment! {
            $(#[$meta])*
            pub struct $name: $id version $version, Response {
                /// Technische Kennung (`an ..99`, O): needed to change or
                /// delete the entry; the list names it, too.
                id: Option<EntryId> [O],
            }
        }
    };
}

added! {
    /// Anlegen eines Eintrags in einer PSD2 Whitelist bestätigen, version 1:
    /// Messages C.11.4.1.1 "Kreditinstitutsrückmeldung".
    HipweV1: "HIPWE" version 1
}

added! {
    /// Anlegen eines Eintrags in einer PSD2 Whitelist bestätigen, version 2:
    /// Messages C.11.4.1.2 "Kreditinstitutsrückmeldung".
    HipweV2: "HIPWE" version 2
}

parameters! {
    /// Eintrag in einer PSD2 Whitelist anlegen Parameter, version 1:
    /// Messages C.11.4.1.1 "Bankparameterdaten". The group is optional in
    /// this version.
    HipwesV1: "HIPWES" version 1, OwnAccountParameters
}

parameters! {
    /// Eintrag in einer PSD2 Whitelist anlegen Parameter, version 2: Messages
    /// C.11.4.1.2 "Bankparameterdaten".
    HipwesV2: "HIPWES" version 2, OwnAccountParameters
}

/// Declares a version of HKPWA.
macro_rules! change_request {
    ($(#[$meta:meta])* $name:ident: $id:literal version $version:literal) => {
        crate::segment! {
            $(#[$meta])*
            pub struct $name: $id version $version, Request {
                /// Kontoverbindung international Auftraggeber (`kti`, C: M if
                /// "Eigene Kontoverbindung erforderlich" (BPD) = J; otherwise
                /// O in version 1, N in version 2).
                account: Option<Kti> [C personal],
                /// Technische Kennung (`an ..99`, M): the entry of HIPWB.
                id: EntryId [M],
                /// Name Whitelist-Eintrag (`an ..70`): O in version 1; in
                /// version 2 M where it can be changed (BPD), N otherwise.
                entry_name: Option<An<70>> [C personal],
                /// SEPA-Name Begünstigter (`an ..70`), as the entry's name.
                payee_name: Option<An<70>> [C personal],
                /// Kontoverbindung international Begünstigter (`kti`), as the
                /// entry's name.
                payee_account: Option<TrustedAccount> [C personal],
            }
        }
    };
}

change_request! {
    /// Eintrag in einer PSD2 Whitelist ändern, version 1: Messages
    /// C.11.4.2.1 "Kundenauftrag".
    HkpwaV1: "HKPWA" version 1
}

change_request! {
    /// Eintrag in einer PSD2 Whitelist ändern, version 2: Messages
    /// C.11.4.2.2 "Kundenauftrag".
    HkpwaV2: "HKPWA" version 2
}

parameters! {
    /// Eintrag in einer PSD2 Whitelist ändern Parameter, version 1: Messages
    /// C.11.4.2.1 "Bankparameterdaten". The group is optional in this
    /// version.
    HipwasV1: "HIPWAS" version 1, OwnAccountParameters
}

parameters! {
    /// Eintrag in einer PSD2 Whitelist ändern Parameter, version 2: Messages
    /// C.11.4.2.2 "Bankparameterdaten".
    HipwasV2: "HIPWAS" version 2, ChangeEntryParameters
}

crate::segment! {
    /// Eintrag aus einer PSD2 Whitelist löschen, version 1: Messages
    /// C.11.4.4 "Kundenauftrag".
    pub struct HkpwlV1: "HKPWL" version 1, Request {
        /// Kontoverbindung international Auftraggeber (`kti`, C: M if "Eigene
        /// Kontoverbindung erforderlich" (BPD) = J, O otherwise).
        account: Option<Kti> [C personal],
        /// Technische Kennung (`an ..99`, M): the entry of HIPWB.
        id: EntryId [M],
        /// Name Whitelist-Eintrag (`an ..70`, C: M if "Senden der
        /// Whitelist-Daten erforderlich" (BPD) = J, O otherwise).
        entry_name: Option<An<70>> [C personal],
        /// SEPA-Name Begünstigter (`an ..70`, C, as the entry's name).
        payee_name: Option<An<70>> [C personal],
        /// Kontoverbindung international Begünstigter (`kti`, C, as the
        /// entry's name).
        payee_account: Option<TrustedAccount> [C personal],
        /// Alle Einträge (`jn`, C: M if "Alle Einträge löschen erlaubt" = J
        /// and "Senden der Whitelist-Daten erforderlich" = N (BPD), N
        /// otherwise): `J` deletes the whole list, whatever entry is named.
        all_entries: Option<bool> [C],
    }
}

parameters! {
    /// Eintrag aus einer PSD2 Whitelist löschen Parameter, version 1:
    /// Messages C.11.4.4 "Bankparameterdaten".
    HipwlsV1: "HIPWLS" version 1, DeleteEntryParameters
}

family! {
    /// HKPWB, all implemented versions.
    Hkpwb: "HKPWB" { V1(HkpwbV1) = 1, V2(HkpwbV2) = 2 }
}

family! {
    /// HIPWB, all implemented versions.
    Hipwb: "HIPWB" { V1(HipwbV1) = 1, V2(HipwbV2) = 2 }
}

family! {
    /// HIPWBS, all implemented versions.
    Hipwbs: "HIPWBS" { V1(HipwbsV1) = 1, V2(HipwbsV2) = 2 }
}

family! {
    /// HKPWE, all implemented versions.
    Hkpwe: "HKPWE" { V1(HkpweV1) = 1, V2(HkpweV2) = 2 }
}

family! {
    /// HIPWE, all implemented versions.
    Hipwe: "HIPWE" { V1(HipweV1) = 1, V2(HipweV2) = 2 }
}

family! {
    /// HIPWES, all implemented versions.
    Hipwes: "HIPWES" { V1(HipwesV1) = 1, V2(HipwesV2) = 2 }
}

family! {
    /// HKPWA, all implemented versions.
    Hkpwa: "HKPWA" { V1(HkpwaV1) = 1, V2(HkpwaV2) = 2 }
}

family! {
    /// HIPWAS, all implemented versions.
    Hipwas: "HIPWAS" { V1(HipwasV1) = 1, V2(HipwasV2) = 2 }
}

family! {
    /// HKPWL, all implemented versions.
    Hkpwl: "HKPWL" { V1(HkpwlV1) = 1 }
}

family! {
    /// HIPWLS, all implemented versions.
    Hipwls: "HIPWLS" { V1(HipwlsV1) = 1 }
}

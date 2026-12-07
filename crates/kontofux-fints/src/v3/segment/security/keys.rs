//! The key-management segments of RAH (HBCI B.6.1): requesting and
//! delivering a public key, changing and locking the user's keys, with the
//! data elements of the HBCI data dictionary (HBCI D).
//!
//! They are sent only in the key-management messages of HBCI B.6.2 and, for
//! `HKISA`/`HIISA`, in the dialog initialisation (Formals C.3.1.4, C.3.2).

use super::super::element::{Bin, Num};
use super::groups::{AlgorithmCode, Certificate, KeyName, Profile, SecurityTimestamp};
use crate::types::DialogId;

code_enum! {
    /// Nachrichtenbeziehung, kodiert (HBCI D).
    pub enum KeyMessageRelation {
        /// The key-management message is an answer.
        Answer = "1",
        /// The key-management message expects an answer.
        ExpectsAnswer = "2",
    }
}

code_enum! {
    /// Bezeichner für Funktionstyp (HBCI D).
    pub enum KeyFunction {
        /// Certificate Replacement: a key change (HKSAK).
        Replacement = "112",
        /// Certificate Status Request: a request for a public key (HKISA).
        StatusRequest = "124",
        /// Certificate Revocation: a lock (HKSSP).
        Revocation = "130",
        /// Certificate Status Notice: a public key delivered (HIISA).
        StatusNotice = "224",
        /// Revocation Confirmation: a lock confirmed (HISSP).
        RevocationConfirmation = "231",
    }
}

code_enum! {
    /// Sperrenkennzeichen (HBCI D).
    pub enum RevocationReason {
        /// The key of the certificate owner is compromised.
        Compromised = "1",
        /// Certificate invalid on suspicion of compromise.
        SuspectedCompromise = "501",
        /// Locked for other reasons.
        OtherReasons = "999",
    }
}

code_enum! {
    /// Verwendungszweck für öffentlichen Schlüssel (HBCI D): to be kept
    /// consistent with the Schlüsselart of the key name.
    pub enum PublicKeyUsage {
        /// Owner Ciphering: an encryption key (`V`).
        Encryption = "5",
        /// Owner Signing: a signing key (`S`).
        Signing = "6",
    }
}

crate::group! {
    /// Öffentlicher Schlüssel (HBCI D, version 2). RAH-10: a signing key is
    /// `6:19:10:<modulus>:12:<exponent>:13` (PSS), an encryption key
    /// `5:2:10:<modulus>:12:<exponent>:13` (HBCI B.1.5 "Operationsmodus bei
    /// Verschlüsselung: 2").
    #[derive(Clone, PartialEq, Eq)]
    pub struct PublicKeyGroup {
        /// Verwendungszweck für öffentlichen Schlüssel (`code ..3`, M).
        usage: PublicKeyUsage [M],
        /// Operationsmodus, kodiert (`code ..3`, M): 2, 18 or 19.
        mode: AlgorithmCode [M],
        /// Verfahren Benutzer (`code ..3`, M): 10, RSA.
        algorithm: AlgorithmCode [M],
        /// Wert für Modulus (`bin ..512`, M).
        modulus: Bin<512> [M],
        /// Bezeichner für Modulus (`code ..3`, M): 12.
        modulus_kind: AlgorithmCode [M],
        /// Wert für Exponent (`bin ..512`, M): 65537.
        exponent: Bin<512> [M],
        /// Bezeichner für Exponent (`code ..3`, M): 13.
        exponent_kind: AlgorithmCode [M],
    }
}

crate::segment! {
    /// Anforderung eines öffentlichen Schlüssels, HBCI B.6.1.2 (Formals
    /// C.3.1.4): one per key of the bank, in the first key request and in
    /// every dialog initialisation with RAH.
    pub struct HkisaV3: "HKISA" version 3, Admin {
        /// Nachrichtenbeziehung, kodiert (`code 1`, M): `2`.
        relation: KeyMessageRelation [M],
        /// Bezeichner für Funktionstyp (`code ..3`, M): `124`.
        function: KeyFunction [M],
        /// Sicherheitsprofil (M): the profile the keys are for.
        profile: Profile [M],
        /// Schlüsselname (M): the bank's key as the customer knows it, `999`
        /// in number and version (and user id, in the first request) while
        /// it knows none.
        key: KeyName [M personal],
        /// Zertifikat (O).
        certificate: Option<Certificate> [O],
    }
}

crate::segment! {
    /// Übermittlung eines öffentlichen Schlüssels, HBCI B.6.1.3: one public
    /// key of the bank.
    pub struct HiisaV3: "HIISA" version 3, Admin {
        /// Nachrichtenbeziehung, kodiert (`code 1`, M): `1`.
        relation: KeyMessageRelation [M],
        /// Austauschkontrollreferenz (`id`, M): the dialog id of the request.
        exchange_reference: DialogId [M],
        /// Nachrichtenreferenznummer (`num ..4`, M, > 0): the message number
        /// of the request.
        message_reference: Num<4> [M nonzero],
        /// Bezeichner für Funktionstyp (`code ..3`, M): `224`.
        function: KeyFunction [M],
        /// Schlüsselname (M): the name to reference the key by.
        key: KeyName [M personal],
        /// Öffentlicher Schlüssel (M).
        public_key: PublicKeyGroup [M],
        /// Zertifikat (O).
        certificate: Option<Certificate> [O],
    }
}

crate::segment! {
    /// Schlüsseländerung, HBCI B.6.1.1: one public key of the user, in the
    /// first submission (B.6.2.3) and in a key change (B.6.2.1).
    pub struct HksakV3: "HKSAK" version 3, Admin {
        /// Nachrichtenbeziehung, kodiert (`code 1`, M): `2`.
        relation: KeyMessageRelation [M],
        /// Bezeichner für Funktionstyp (`code ..3`, M): `112`.
        function: KeyFunction [M],
        /// Sicherheitsprofil (M): the profile of the keys.
        profile: Profile [M],
        /// Schlüsselname (M): the name of the new key.
        key: KeyName [M personal],
        /// Öffentlicher Schlüssel (M).
        public_key: PublicKeyGroup [M],
        /// Zertifikat (O; RAH-10 has none).
        certificate: Option<Certificate> [O],
    }
}

crate::segment! {
    /// Schlüsselsperrung, HBCI B.6.1.4: locks all the user's keys, named by
    /// the signing key.
    pub struct HksspV3: "HKSSP" version 3, Admin {
        /// Nachrichtenbeziehung, kodiert (`code 1`, M): `2`.
        relation: KeyMessageRelation [M],
        /// Bezeichner für Funktionstyp (`code ..3`, M): `130`.
        function: KeyFunction [M],
        /// Sicherheitsprofil (M).
        profile: Profile [M],
        /// Schlüsselname (M): the signing key, `999:999` without the medium.
        key: KeyName [M personal],
        /// Sperrenkennzeichen (`code ..3`, M).
        reason: RevocationReason [M],
        /// Sicherheitsdatum und -uhrzeit (O): from when, with the kind `6`
        /// (CRT); not every bank supports a dated lock.
        timestamp: Option<SecurityTimestamp> [O],
        /// Zertifikat (O).
        certificate: Option<Certificate> [O],
    }
}

crate::segment! {
    /// Bestätigung der Schlüsselsperrung, HBCI B.6.1.5.
    pub struct HisspV3: "HISSP" version 3, Admin {
        /// Nachrichtenbeziehung, kodiert (`code 1`, M): `1`.
        relation: KeyMessageRelation [M],
        /// Austauschkontrollreferenz (`id`, M): the dialog id of the lock.
        exchange_reference: DialogId [M],
        /// Nachrichtenreferenznummer (`num ..4`, M, > 0): the message number
        /// of the lock.
        message_reference: Num<4> [M nonzero],
        /// Bezeichner für Funktionstyp (`code ..3`, M): `231`.
        function: KeyFunction [M],
        /// Schlüsselname (M): the locked signing key.
        key: KeyName [M personal],
        /// Sperrenkennzeichen (`code ..3`, M).
        reason: RevocationReason [M],
        /// Sicherheitsdatum und -uhrzeit (M): from when the keys are invalid.
        /// The table of HBCI B.6.1.5 makes it mandatory, its rule says
        /// "Enthält optional Datum und Uhrzeit": a confirmation without it is
        /// refused in `Strict` mode and read with a deviation otherwise.
        timestamp: Option<SecurityTimestamp> [M tolerated],
        /// Zertifikat (O).
        certificate: Option<Certificate> [O],
    }
}

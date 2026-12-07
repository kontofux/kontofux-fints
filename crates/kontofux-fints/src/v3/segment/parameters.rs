//! Bank and user parameter data: Bankparameter allgemein (Formals D.2),
//! Sicherheitsverfahren (D.4),
//! Kommunikationszugang (D.3, I.5), Userparameter allgemein (E.2) and
//! Kontoinformation (E.3).
//!
//! Parameter segments of business transactions (`HIxxxS`, D.6) belong to
//! the module of their transaction. Each starts with the three elements of
//! D.6 (Maximale Anzahl Aufträge `num ..3`, Anzahl Signaturen mindestens
//! `num 1`, Sicherheitsklasse [`SecurityClass`]) as fields `max_orders`,
//! `min_signatures` and `security_class`, followed by its own parameter
//! group.

use super::element::{An, Num};
use super::group::{Btg, Kik, Ktv};
use super::security::SecurityMethodCode;
use crate::types::{Currency, CustomerId, Language, SegmentId, UserId};

/// Declares a parameter segment of a business transaction ("Geschäfts-
/// vorfallspezifische Parameter", Formals D.6): the three elements every
/// one has, then the transaction's parameter group if it has one ("Ge-
/// schäftsvorfallspezifische Parameter existieren nicht" otherwise). One
/// declaration of the frame instead of its rows in every segment.
macro_rules! parameter_segment {
    ($(#[$meta:meta])* $name:ident: $id:literal version $version:literal $(, $group:ty)?) => {
        crate::segment! {
            $(#[$meta])*
            pub struct $name: $id version $version, Parameter {
                /// Maximale Anzahl Aufträge (`num ..3`, M).
                max_orders: crate::v3::segment::element::Num<3> [M],
                /// Anzahl Signaturen mindestens (`num 1`, M: 0 to 3).
                min_signatures: crate::v3::segment::element::Num<1> [M range(0..=3)],
                /// Sicherheitsklasse (`code 1`, M).
                security_class: crate::v3::segment::parameters::SecurityClass [M],
                $(
                    /// The transaction's parameters (M).
                    parameters: $group [M],
                )?
            }
        }
    };
}

pub(crate) use parameter_segment;

crate::group! {
    /// Unterstützte Sprachen (Formals G, DEG version 2): one group with 1 to 9
    /// language codes, `1:2:3`.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct SupportedLanguages(pub Vec<Language>) [M *9];
}

crate::group! {
    /// Unterstützte HBCI-Versionen (Formals G, DEG version 2): one group with 1
    /// to 9 versions, `220:300`.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct SupportedVersions(pub Vec<Num<3>>) [M *9];
}

crate::segment! {
    /// Bankparameter allgemein, Formals D.2. Its version number is the BPD
    /// version the customer sends in HKVVB.
    pub struct HibpaV3: "HIBPA" version 3, Admin {
        /// BPD-Version (`num ..3`, M).
        bpd_version: Num<3> [M],
        /// Kreditinstitutskennung (`kik`, M).
        bank: Kik [M],
        /// Kreditinstitutsbezeichnung (`an ..60`, M).
        bank_name: An<60> [M public],
        /// Anzahl Geschäftsvorfallsarten (`num ..3`, M): transaction kinds per
        /// message.
        max_transaction_kinds: Num<3> [M],
        /// Unterstützte Sprachen (M).
        languages: SupportedLanguages [M],
        /// Unterstützte HBCI-Versionen (M).
        versions: SupportedVersions [M],
        /// Maximale Nachrichtengröße (`num ..4`, O).
        max_message_size: Option<Num<4>> [O],
        /// Minimaler Timeout-Wert (`num ..4`, O).
        min_timeout: Option<Num<4>> [O],
        /// Maximaler Timeout-Wert (`num ..4`, O).
        max_timeout: Option<Num<4>> [O],
    }
}

code_enum! {
    /// Sicherheitsklasse (Formals G): the security service each signature of a
    /// transaction needs. Only meaningful for HBCI; with PIN/TAN banks send
    /// the filler `0` and clients must not evaluate it (PINTAN B.9.11).
    pub enum SecurityClass {
        /// No security service.
        None = "0",
        /// Authentication.
        Authentication = "1",
        /// Authentication with advanced signature (S key).
        AdvancedAuthentication = "2",
        /// Non-repudiation with advanced signature (DS key), optional
        /// certificate check.
        NonRepudiation = "3",
        /// Non-repudiation with advanced signature (DS key), mandatory
        /// certificate check.
        QualifiedNonRepudiation = "4",
    }
}

code_enum! {
    /// Kommunikationsdienst (Formals G, version 2).
    pub enum CommunicationService {
        /// T-Online (no longer supported with FinTS 3.0).
        TOnline = "1",
        /// TCP/IP.
        TcpIp = "2",
        /// HTTPS, used with PIN/TAN.
        Https = "3",
    }
}

code_enum! {
    /// Filterfunktion (HBCI G): a 7-bit transfer encoding of the message.
    pub enum Filter {
        /// MIME Base 64.
        Base64 = "MIM",
        /// Uuencode.
        Uuencode = "UUE",
    }
}

crate::group! {
    /// Kommunikationsparameter (Formals G, DEG version 2).
    #[derive(Clone, PartialEq, Eq)]
    pub struct CommunicationParameters {
        /// Kommunikationsdienst (`num ..2`, M).
        service: CommunicationService [M],
        /// Kommunikationsadresse (`an ..512`, M): for HTTPS the URL.
        address: An<512> [M],
        /// Kommunikationsadressenzusatz (`an ..512`, C: M for T-Online, N
        /// otherwise).
        address_suffix: Option<An<512>> [O],
        /// Filterfunktion (`an 3`, C: M for TCP/IP, N otherwise).
        filter: Option<Filter> [O],
        /// Version der Filterfunktion (`num ..3`, C: O with a filter, N
        /// otherwise).
        filter_version: Option<Num<3>> [O],
    }
}

crate::segment! {
    /// Kommunikationszugang rückmelden, Formals I.5 (in the BPD: D.3).
    pub struct HikomV4: "HIKOM" version 4, Admin {
        /// Kreditinstitutskennung (`kik`, M).
        bank: Kik [M],
        /// Standardsprache (`num ..3`, M): the bank's default language, which
        /// a dialog initialisation uses while the customer has no other
        /// choice (Formals C.3.1.3).
        default_language: Language [M],
        /// Kommunikationsparameter (M, 1 to 9).
        parameters: Vec<CommunicationParameters> [M *9],
    }
}

code_enum! {
    /// UPD-Verwendung (Formals G, version 2).
    pub enum UpdUsage {
        /// Transactions not listed for an account are not allowed.
        ListedOnly = "0",
        /// For transactions not listed nothing can be said; the bank decides
        /// online.
        Unknown = "1",
    }
}

crate::segment! {
    /// Userparameter allgemein, Formals E.2.
    pub struct HiupaV4: "HIUPA" version 4, Admin {
        /// Benutzerkennung (`id`, M).
        user: UserId [M personal],
        /// UPD-Version (`num ..3`, M). Version 0 in answer to version 0: the
        /// UPD are valid for this dialog only.
        upd_version: Num<3> [M],
        /// UPD-Verwendung (`code`, M).
        usage: UpdUsage [M],
        /// Benutzername (`an ..35`, O).
        user_name: Option<An<35>> [O personal],
        /// Erweiterung, allgemein (`an ..2048`, O).
        extension: Option<An<2048>> [O],
    }
}

code_enum! {
    /// Limitart (Formals G, version 2).
    pub enum LimitKind {
        /// Einzelauftragslimit.
        Order = "E",
        /// Tageslimit.
        Day = "T",
        /// Wochenlimit.
        Week = "W",
        /// Monatslimit.
        Month = "M",
        /// Zeitlimit: over a number of days.
        Days = "Z",
    }
}

crate::group! {
    /// Kontolimit (Formals G, DEG version 2).
    #[derive(Clone, PartialEq, Eq)]
    pub struct AccountLimit {
        /// Limitart (`code`, M).
        kind: LimitKind [M],
        /// Limitbetrag (`btg`, C: O unless the kind is `Z`, N then).
        amount: Option<Btg> [O],
        /// Limit-Tage (`num ..3`, C: O for kind `Z`, N otherwise; > 0).
        days: Option<Num<3>> [O],
    }
}

crate::group! {
    /// Erlaubte Geschäftsvorfälle (Formals G, DEG version 2).
    #[derive(Clone, PartialEq, Eq)]
    pub struct AllowedTransaction {
        /// Geschäftsvorfall (`an ..6`, M): the request segment.
        segment: SegmentId [M],
        /// Anzahl benötigter Signaturen (`num ..2`, M, 0 to 3).
        signatures: Num<2> [M],
        /// Limitart (`code`, O).
        limit_kind: Option<LimitKind> [O],
        /// Limitbetrag (`btg`, C: O unless the kind is `Z`, N then).
        limit_amount: Option<Btg> [O],
        /// Limit-Tage (`num ..3`, C: O for kind `Z`, N otherwise).
        limit_days: Option<Num<3>> [O],
    }
}

crate::segment! {
    /// Kontoinformation, Formals E.3: one account of the user.
    ///
    /// Two tolerances of E.3 are part of the format: the holder names allow
    /// 35 characters (the table says 27), and an IBAN of 35 characters (a
    /// mistake of the original definition) is accepted with its 35th
    /// character cut, reported as
    /// [`DeviationKind::LengthExceeded`](crate::compat::DeviationKind::LengthExceeded).
    pub struct HiupdV6: "HIUPD" version 6, Admin {
        /// Kontoverbindung (`ktv`, C: N for transactions without account,
        /// M otherwise).
        account: Option<Ktv> [C personal],
        /// IBAN (`an ..34`, O). A 35th character is cut (Formals E.3).
        iban: Option<An<34>> [O personal truncate],
        /// Kunden-ID (`id`, M).
        customer: CustomerId [M personal],
        /// Kontoart (`num ..2`, O).
        account_kind: Option<Num<2>> [O],
        /// Kontowährung (`cur`, O).
        currency: Option<Currency> [O],
        /// Name des Kontoinhabers 1 (`an ..27`, 35 allowed, M).
        holder: An<35> [M personal],
        /// Name des Kontoinhabers 2 (`an ..27`, 35 allowed, O).
        holder_2: Option<An<35>> [O personal],
        /// Kontoproduktbezeichnung (`an ..30`, O).
        product_name: Option<An<30>> [O],
        /// Kontolimit (O).
        limit: Option<AccountLimit> [O],
        /// Erlaubte Geschäftsvorfälle (O, up to 999).
        transactions: Vec<AllowedTransaction> [O *999 compressible],
        /// Erweiterung, kontobezogen (`an ..2048`, O): a JSON document (E.3.1).
        extension: Option<An<2048>> [O],
    }
}

crate::group! {
    /// Unterstützte Sicherheitsverfahren (Formals G, DEG version 3): one
    /// security method and the versions of it the bank supports, `PIN:1` or
    /// `RAH:9:10`.
    #[derive(Clone, PartialEq, Eq)]
    pub struct SupportedSecurityMethod {
        /// Sicherheitsverfahren, Code (`code 3`, M: DDV, RAH, RDH, PIN).
        method: SecurityMethodCode [M],
        /// Version des Sicherheitsverfahrens (`num ..3`, M, 1 to 9 times).
        versions: Vec<Num<3>> [M *9],
    }
}

crate::segment! {
    /// Sicherheitsverfahren, Formals D.4: the security methods the bank
    /// supports. With PIN/TAN it carries `PIN:1` (PINTAN B.9.1); a client
    /// never chooses its PIN/TAN profile from it.
    pub struct HishvV3: "HISHV" version 3, Admin {
        /// Mischung zulässig (`jn`, M): whether signatures of different
        /// methods may be mixed in one message.
        mixing_allowed: bool [M],
        /// Unterstützte Sicherheitsverfahren (M, 1 to 9).
        methods: Vec<SupportedSecurityMethod> [M *9],
    }
}

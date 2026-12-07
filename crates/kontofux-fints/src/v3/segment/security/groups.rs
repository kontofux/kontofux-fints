//! The elements and data element groups of the security envelope (HBCI
//! G): profile, functions, identification, algorithms, key names.

use super::super::element::{Bin, Element, ElementError, Format, Num, numeric, owned_text};
use super::super::group::Kik;
use crate::types::{Date, InvalidReason, InvalidValue, SystemId, TanMethodId, Time, UserId};
use crate::v3::wire::RawValue;

code_enum! {
    /// Sicherheitsverfahren, Code (HBCI G "Sicherheitsprofil").
    pub enum SecurityMethodCode {
        /// DDV (retired).
        Ddv = "DDV",
        /// RAH.
        Rah = "RAH",
        /// RDH (retired).
        Rdh = "RDH",
        /// PIN/TAN.
        Pin = "PIN",
    }
}

crate::group! {
    /// Sicherheitsprofil (HBCI G): `PIN:1` for one-step, `PIN:2` for two-step
    /// dialogs (PINTAN B.9.1).
    #[derive(Clone, PartialEq, Eq)]
    pub struct Profile {
        /// Sicherheitsverfahren, Code (`code 3`, M).
        method: SecurityMethodCode [M],
        /// Version des Sicherheitsverfahrens (`num ..3`, M).
        version: Num<3> [M],
    }
}

/// Sicherheitsfunktion, kodiert (`code ..3`, PINTAN D).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SecurityFunction {
    /// `1`: Non-Repudiation of Origin (RAH, signature head).
    NonRepudiation,
    /// `2`: Message Origin Authentication (RAH, signature head).
    Authentication,
    /// `4`: Encryption (RAH, encryption head).
    Encryption,
    /// `998`: data in clear text under TLS (PIN/TAN, encryption head).
    Cleartext,
    /// `900` to `997`: a two-step TAN method, or `999`: the one-step method
    /// (PIN/TAN, signature head; PINTAN B.9.4).
    PinTan(TanMethodId),
}

impl Element for SecurityFunction {
    /// 1, 2, 4 (RAH), 998 (PIN/TAN encryption head), 900 to 997 and 999
    /// (PIN/TAN signature head) (PINTAN D "Sicherheitsfunktion, kodiert").
    const FORMAT: Format = Format::Code;

    fn decode(value: &RawValue<'_>) -> Result<Self, ElementError> {
        let code = numeric(value, 3).map_err(|_| ElementError::UnknownCode)?;
        match code {
            1 => Ok(Self::NonRepudiation),
            2 => Ok(Self::Authentication),
            4 => Ok(Self::Encryption),
            998 => Ok(Self::Cleartext),
            code => u16::try_from(code)
                .ok()
                .and_then(|code| TanMethodId::new(code).ok())
                .map(Self::PinTan)
                .ok_or(ElementError::UnknownCode),
        }
    }

    fn encode(&self) -> Result<RawValue<'_>, ElementError> {
        let code = match self {
            Self::NonRepudiation => 1,
            Self::Authentication => 2,
            Self::Encryption => 4,
            Self::Cleartext => 998,
            Self::PinTan(method) => method.get(),
        };
        owned_text(&code.to_string())
    }
}

code_enum! {
    /// Bereich der Sicherheitsapplikation, kodiert (HBCI G).
    pub enum SecurityArea {
        /// SHM: signature head and data. The only value allowed (HBCI B.5.1).
        HeadAndData = "1",
        /// SHT: from signature head to signature tail.
        HeadToTail = "2",
    }
}

code_enum! {
    /// Rolle des Sicherheitslieferanten, kodiert (HBCI G).
    pub enum SecurityRole {
        /// ISS: the signer issued the message.
        Issuer = "1",
        /// CON: the signer supports the content (second signature).
        Cosigner = "3",
        /// WIT: the signer witnessed the message.
        Witness = "4",
    }
}

code_enum! {
    /// Bezeichner für Sicherheitspartei (HBCI G).
    pub enum SecurityParty {
        /// Message Sender.
        Sender = "1",
        /// Message Receiver.
        Receiver = "2",
    }
}

crate::group! {
    /// Sicherheitsidentifikation, Details (HBCI G, version 2).
    #[derive(Clone, PartialEq, Eq)]
    pub struct SecurityIdentification {
        /// Bezeichner für Sicherheitspartei (`code ..3`, M).
        party: SecurityParty [M],
        /// CID (`bin ..256`, C: M for chip cards, N otherwise; PINTAN B.9.3: N).
        cid: Option<Bin<256>> [O],
        /// Identifizierung der Partei (`id`, C): the system id with PIN/TAN,
        /// `0` during a synchronisation (HBCI B.5.1).
        party_id: Option<SystemId> [O],
    }
}

code_enum! {
    /// Datum- und Zeitbezeichner, kodiert (HBCI G).
    pub enum TimestampKind {
        /// STS: security timestamp.
        Security = "1",
        /// CRT: certificate revocation time.
        CertificateRevocation = "6",
    }
}

crate::group! {
    /// Sicherheitsdatum und -uhrzeit (HBCI G, version 2). Documentary only
    /// (Formals B.3.5).
    #[derive(Clone, PartialEq, Eq)]
    pub struct SecurityTimestamp {
        /// Datum- und Zeitbezeichner, kodiert (`code ..3`, M).
        kind: TimestampKind [M],
        /// Datum (`dat`, O).
        date: Option<Date> [O],
        /// Uhrzeit (`tim`, C: O with a date, N otherwise).
        time: Option<Time> [O],
    }
}

/// A code of the cryptographic algorithm groups (`code ..3`), kept open:
/// HBCI lists the values allowed for RAH, PIN/TAN writes fixed filler values
/// outside those lists (PINTAN B.9.5 to B.9.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AlgorithmCode(u16);

impl AlgorithmCode {
    /// A code the caller knows to be in range, for the fixed fillers of the
    /// PIN/TAN envelope; a value above 999 becomes 999.
    pub(crate) const fn fixed(code: u16) -> Self {
        Self(if code > 999 { 999 } else { code })
    }

    /// Validates `0..=999`.
    pub fn new(code: u16) -> Result<Self, InvalidValue> {
        if code > 999 {
            return Err(InvalidValue::new("algorithm code", InvalidReason::OutOfRange));
        }
        Ok(Self(code))
    }

    /// The code.
    pub fn get(self) -> u16 {
        self.0
    }
}

impl Element for AlgorithmCode {
    /// `code ..3`, kept open (see the type).
    const FORMAT: Format = Format::Code;

    fn decode(value: &RawValue<'_>) -> Result<Self, ElementError> {
        let code = numeric(value, 3)?;
        u16::try_from(code).map(Self).map_err(|_| ElementError::OutOfRange)
    }

    fn encode(&self) -> Result<RawValue<'_>, ElementError> {
        owned_text(&self.0.to_string())
    }
}

crate::group! {
    /// Hashalgorithmus (HBCI G, version 2). PIN/TAN: `1:999:1`.
    #[derive(Clone, PartialEq, Eq)]
    pub struct HashAlgorithm {
        /// Verwendung des Hashalgorithmus, kodiert (M).
        usage: AlgorithmCode [M],
        /// Hashalgorithmus, kodiert (M).
        algorithm: AlgorithmCode [M],
        /// Bezeichner für Hashalgorithmusparameter (M).
        parameter_kind: AlgorithmCode [M],
        /// Wert des Hashalgorithmusparameters (`bin ..512`, O; PINTAN B.9.5: N).
        parameter: Option<Bin<512>> [O],
    }
}

crate::group! {
    /// Signaturalgorithmus (HBCI G, version 2). PIN/TAN: `6:10:16`.
    #[derive(Clone, PartialEq, Eq)]
    pub struct SignatureAlgorithm {
        /// Verwendung des Signaturalgorithmus, kodiert (M).
        usage: AlgorithmCode [M],
        /// Signaturalgorithmus, kodiert (M).
        algorithm: AlgorithmCode [M],
        /// Operationsmodus, kodiert (M).
        mode: AlgorithmCode [M],
    }
}

code_enum! {
    /// Schlüsselart (HBCI G).
    pub enum KeyKind {
        /// DS key: digital signatures (bank signature card).
        DigitalSignature = "D",
        /// Signing key.
        Signing = "S",
        /// Encryption key.
        Encryption = "V",
    }
}

crate::group! {
    /// Schlüsselname (HBCI G, version 3). PIN/TAN: number and version are the
    /// filler `0` (PINTAN B.9.2).
    #[derive(Clone, PartialEq, Eq)]
    pub struct KeyName {
        /// Kreditinstitutskennung (`kik`, M).
        bank: Kik [M],
        /// Benutzerkennung (`id`, M).
        user: UserId [M],
        /// Schlüsselart (`code 1`, M).
        kind: KeyKind [M],
        /// Schlüsselnummer (`num ..3`, M).
        number: Num<3> [M],
        /// Schlüsselversion (`num ..3`, M).
        version: Num<3> [M],
    }
}

code_enum! {
    /// Zertifikatstyp (HBCI G).
    pub enum CertificateKind {
        /// ZKA.
        Zka = "1",
        /// UN/EDIFACT.
        Edifact = "2",
        /// X.509.
        X509 = "3",
    }
}

crate::group! {
    /// Zertifikat (HBCI G, version 2). Never used with PIN/TAN (PINTAN B.9.4).
    #[derive(Clone, PartialEq, Eq)]
    pub struct Certificate {
        /// Zertifikatstyp (`code 1`, M).
        kind: CertificateKind [M],
        /// Zertifikatsinhalt (`bin ..4096`, M).
        content: Bin<4096> [M],
    }
}

crate::group! {
    /// Verschlüsselungsalgorithmus (HBCI G, version 2). PIN/TAN:
    /// `2:2:13:@8@<8 zero bytes>:5:1` (PINTAN B.9.9).
    #[derive(Clone, PartialEq, Eq)]
    pub struct EncryptionAlgorithm {
        /// Verwendung des Verschlüsselungsalgorithmus, kodiert (M).
        usage: AlgorithmCode [M],
        /// Operationsmodus, kodiert (M).
        mode: AlgorithmCode [M],
        /// Verschlüsselungsalgorithmus, kodiert (M).
        algorithm: AlgorithmCode [M],
        /// Wert des Algorithmusparameters, Schlüssel (`bin ..512`, M).
        key: Bin<512> [M],
        /// Bezeichner für Algorithmusparameter, Schlüssel (M).
        key_kind: AlgorithmCode [M],
        /// Bezeichner für Algorithmusparameter, IV (M).
        iv_kind: AlgorithmCode [M],
        /// Wert des Algorithmusparameters, IV (`bin ..512`, O; PINTAN: N).
        iv: Option<Bin<512>> [O],
    }
}

code_enum! {
    /// Komprimierungsfunktion (HBCI G). Compression is neither supported
    /// nor offered by this crate (docs/ARCHITECTURE.md §6): it writes `0`.
    pub enum Compression {
        /// No compression.
        None = "0",
        /// LZW.
        Lzw = "1",
        /// Optimized LZW.
        Com = "2",
        /// LZSS.
        Lzss = "3",
        /// LZ + Huffman.
        LzHuf = "4",
        /// PKZIP.
        Zip = "5",
        /// deflate (GZIP).
        Gzip = "6",
        /// bzip2.
        Bzip2 = "7",
        /// Mutually agreed.
        Agreed = "999",
    }
}

//! The values the security segments (`HNSHK`, `HNVSK`, `HNSHA`) and the
//! key-management segments are built from, shared by the PIN/TAN and the
//! RAH-10 envelopes and the key messages: one constructor
//! per value instead of one copy per mechanism.

use crate::types::{BankCode, SystemId, Timestamp, UserId};
use crate::v3::segment::EncodeError;
use crate::v3::segment::element::{An, Country, Num};
use crate::v3::segment::group::Kik;
use crate::v3::segment::security::{
    AlgorithmCode, KeyKind, KeyName, Profile, SecurityIdentification, SecurityMethodCode, SecurityParty,
    SecurityTimestamp, TimestampKind,
};

use super::SecurityError;

/// `<method>:<version>` (Formals B.5.1 "Sicherheitsprofil"; PINTAN B.9.2:
/// `PIN:1`/`PIN:2`; HBCI B.1.5: `RAH:10`).
pub(crate) fn profile(method: SecurityMethodCode, version: u8) -> Result<Profile, SecurityError> {
    let version = Num::new(u64::from(version)).map_err(|_| invalid("profile"))?;
    Ok(Profile { method, version })
}

/// `1::<system id>`: the customer as message sender, `0` while the system
/// has none (PINTAN B.9.3; HBCI B.5.1, D "Bezeichner für
/// Sicherheitspartei"; Formals C.8).
pub(crate) fn identification(system_id: Option<&SystemId>) -> Result<SecurityIdentification, SecurityError> {
    let system = match system_id {
        Some(system_id) => system_id.clone(),
        None => SystemId::new("0").map_err(|_| invalid("identification"))?,
    };
    Ok(SecurityIdentification { party: SecurityParty::Sender, cid: None, party_id: Some(system) })
}

/// `1:<date>:<time>`: the security timestamp (Formals B.5.1, documentary).
pub(crate) fn timestamp(now: Timestamp) -> SecurityTimestamp {
    SecurityTimestamp { kind: TimestampKind::Security, date: Some(now.date()), time: Some(now.time()) }
}

/// `<country>:<bank code>:<holder>:<kind>:<number>:<version>` (HBCI D
/// "Schlüsselname"; PIN/TAN fills number and version with 0, PINTAN B.9.2).
pub(crate) fn key_name(
    bank: &BankCode,
    holder: UserId,
    kind: KeyKind,
    number: u16,
    version: u16,
) -> Result<KeyName, SecurityError> {
    let country = Country::new(bank.country()).map_err(|_| invalid("key"))?;
    let code = An::new(bank.code()).map_err(|_| invalid("key"))?;
    Ok(KeyName {
        bank: Kik { country, code: Some(code) },
        user: holder,
        kind,
        number: Num::new(u64::from(number)).map_err(|_| invalid("key number"))?,
        version: Num::new(u64::from(version)).map_err(|_| invalid("key version"))?,
    })
}

/// An algorithm code; every one the envelopes use is below 1000.
pub(crate) const fn code(value: u16) -> AlgorithmCode {
    AlgorithmCode::fixed(value)
}

/// A value the envelope cannot be written with.
pub(crate) fn invalid(field: &'static str) -> SecurityError {
    SecurityError::Encode(EncodeError::Invalid { field })
}

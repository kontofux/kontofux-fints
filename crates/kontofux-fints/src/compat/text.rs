//! The text form of rule conditions and quirks, for rules an application
//! keeps in its configuration (docs/API.md §5.5). With the `serde` feature a
//! [`QuirkRule`] is read and written as `{ when, apply, note }` in that form.
//!
//! ```text
//! bank:280:12030000            Match::Bank
//! range:280:20000000:20099999  Match::BankRange
//! name:<text>                  Match::BankName
//! observed:HKKAZ:7:9075        Match::Observed
//! cap:HKTAN:6                  Quirk::CapSegmentVersion
//! no-anonymous-dialog          Quirk::NoAnonymousDialog
//! skip-payee-check             Quirk::SkipPayeeCheck
//! authorise-always:HKKAZ       Quirk::AuthoriseAlways
//! ```

use std::fmt;
use std::str::FromStr;

use super::{Match, Quirk, Symptom};
use crate::feedback::ReturnCode;
use crate::types::{BankCode, InvalidReason, InvalidValue, SegmentId};

#[cfg(feature = "serde")]
use super::QuirkRule;

const WHAT_MATCH: &str = "quirk rule condition";
const WHAT_QUIRK: &str = "quirk";

fn invalid(what: &'static str) -> InvalidValue {
    InvalidValue::new(what, InvalidReason::InvalidCharacter)
}

fn number<T: FromStr>(text: &str, what: &'static str) -> Result<T, InvalidValue> {
    text.parse().map_err(|_| invalid(what))
}

fn bank(country: &str, code: &str) -> Result<BankCode, InvalidValue> {
    BankCode::new(number(country, WHAT_MATCH)?, code)
}

impl fmt::Display for Match {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bank(bank) => write!(f, "bank:{bank}"),
            Self::BankRange { from, to } => write!(f, "range:{from}:{}", to.code()),
            Self::BankName(name) => write!(f, "name:{name}"),
            Self::Observed(symptom) => {
                write!(f, "observed:{}:{}:{}", symptom.segment, symptom.version, symptom.code.get())
            }
        }
    }
}

impl FromStr for Match {
    type Err = InvalidValue;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let (kind, rest) = text.split_once(':').ok_or(invalid(WHAT_MATCH))?;
        let parts: Vec<&str> = rest.split(':').collect();
        match (kind, parts.as_slice()) {
            ("name", _) if !rest.is_empty() => Ok(Self::BankName(rest.to_owned().into())),
            ("bank", [country, code]) => Ok(Self::Bank(bank(country, code)?)),
            ("range", [country, from, to]) => {
                Ok(Self::BankRange { from: bank(country, from)?, to: bank(country, to)? })
            }
            ("observed", [segment, version, code]) => Ok(Self::Observed(Symptom::new(
                SegmentId::new(segment)?,
                number(version, WHAT_MATCH)?,
                ReturnCode::new(number(code, WHAT_MATCH)?)?,
            ))),
            _ => Err(invalid(WHAT_MATCH)),
        }
    }
}

impl fmt::Display for Quirk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CapSegmentVersion { segment, max } => write!(f, "cap:{segment}:{max}"),
            Self::NoAnonymousDialog => f.write_str("no-anonymous-dialog"),
            Self::SkipPayeeCheck => f.write_str("skip-payee-check"),
            Self::AuthoriseAlways { segment } => write!(f, "authorise-always:{segment}"),
        }
    }
}

impl FromStr for Quirk {
    type Err = InvalidValue;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let parts: Vec<&str> = text.split(':').collect();
        match parts.as_slice() {
            ["cap", segment, max] => {
                Ok(Self::CapSegmentVersion { segment: SegmentId::new(segment)?, max: number(max, WHAT_QUIRK)? })
            }
            ["no-anonymous-dialog"] => Ok(Self::NoAnonymousDialog),
            ["skip-payee-check"] => Ok(Self::SkipPayeeCheck),
            ["authorise-always", segment] => Ok(Self::AuthoriseAlways { segment: SegmentId::new(segment)? }),
            _ => Err(invalid(WHAT_QUIRK)),
        }
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for QuirkRule {
    /// `{ "when": "<condition>", "apply": ["<quirk>", …], "note": "…" }`.
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let apply: Vec<String> = self.apply.iter().map(ToString::to_string).collect();
        let mut rule = serializer.serialize_struct("QuirkRule", 3)?;
        rule.serialize_field("when", &self.when.to_string())?;
        rule.serialize_field("apply", &apply)?;
        rule.serialize_field("note", self.note.as_ref())?;
        rule.end()
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for QuirkRule {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_struct("QuirkRule", &["when", "apply", "note"], RuleVisitor)
    }
}

#[cfg(feature = "serde")]
struct RuleVisitor;

#[cfg(feature = "serde")]
impl<'de> serde::de::Visitor<'de> for RuleVisitor {
    type Value = QuirkRule;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a quirk rule with `when`, `apply` and `note`")
    }

    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<QuirkRule, A::Error> {
        use serde::de::Error;
        let (mut when, mut apply, mut note) = (None, None, None);
        while let Some(key) = map.next_key::<String>()? {
            match key.as_str() {
                "when" => when = Some(map.next_value::<String>()?),
                "apply" => apply = Some(map.next_value::<Vec<String>>()?),
                "note" => note = Some(map.next_value::<String>()?),
                other => return Err(A::Error::unknown_field(other, &["when", "apply", "note"])),
            }
        }
        let when: Match = when.ok_or(A::Error::missing_field("when"))?.parse().map_err(A::Error::custom)?;
        let apply = apply.ok_or(A::Error::missing_field("apply"))?;
        let apply = apply.iter().map(|quirk| quirk.parse()).collect::<Result<Vec<Quirk>, _>>();
        Ok(QuirkRule::new(when, apply.map_err(A::Error::custom)?, note.unwrap_or_default()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conditions_and_quirks_read_back_what_they_write() {
        let conditions =
            ["bank:280:76030080", "range:280:20000000:20099999", "name:Sparkasse", "observed:HKKAZ:7:9075"];
        for text in conditions {
            assert_eq!(text.parse::<Match>().unwrap().to_string(), text);
        }
        let quirks = ["cap:HKTAN:6", "no-anonymous-dialog", "skip-payee-check", "authorise-always:HKKAZ"];
        for text in quirks {
            assert_eq!(text.parse::<Quirk>().unwrap().to_string(), text);
        }
    }

    #[test]
    fn malformed_rule_text_is_refused() {
        for text in ["bank:280", "bank:x:1", "name:", "observed:HKKAZ:7", "elsewhere:1", "range:280:1"] {
            assert!(text.parse::<Match>().is_err(), "{text}");
        }
        for text in ["cap:HKTAN", "cap:HKTAN:x", "authorise-always", "unknown"] {
            assert!(text.parse::<Quirk>().is_err(), "{text}");
        }
    }
}

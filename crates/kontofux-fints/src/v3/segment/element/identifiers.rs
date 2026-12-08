//! The identifiers of [`crate::types`] as elements: tokens the client
//! echoes, and identifiers whose structure is checked (Formals B.4.1,
//! B.4.2).

use std::borrow::Cow;

use super::text::{read_token, strict, write_text};
use super::{Element, ElementError, Format, Tolerated};
use crate::compat::DeviationKind;
use crate::types::{
    Bic, CustomerId, DialogId, Iban, ProductId, SegmentId, SepaDescriptor, SystemId, TanMediumName, Touchdown, UserId,
};
use crate::v3::wire::RawValue;

/// The identifier types of [`crate::types`] that are `an` values: read
/// tolerantly as tokens ([`read_token`]), written with their length
/// checked.
macro_rules! text_element {
    ($($type:ty => $max:literal, $format:ident;)+) => {
        $(
            impl Element for $type {
                const FORMAT: Format = Format::$format;

                fn decode(value: &RawValue<'_>) -> Result<Self, ElementError> {
                    strict(Self::decode_tolerant(value)?, $max)
                }

                fn decode_tolerant(value: &RawValue<'_>) -> Result<Tolerated<Self>, ElementError> {
                    Ok(read_token(value, $max)?.map(<$type>::from_wire))
                }

                fn encode(&self) -> Result<RawValue<'_>, ElementError> {
                    write_text(self.as_str(), $max)
                }
            }
        )+
    };
}

text_element! {
    UserId => 30, Id;
    CustomerId => 30, Id;
    SystemId => 30, Id;
    DialogId => 30, Id;
    ProductId => 25, Alphanumeric;
    TanMediumName => 32, Alphanumeric;
    SepaDescriptor => 256, Alphanumeric;
}

/// "Aufsetzpunkt" (`an ..35`, Formals B.6.3): read like the other tokens,
/// but written back exactly as the bank sent it, also beyond 35
/// characters. The point is the bank's own value and only it can continue
/// the response; a bank that issues a longer one (read tolerantly, with
/// [`DeviationKind::LengthExceeded`], bounded by the message limits) takes
/// it back. Refusing it would make the rest of the answer unreachable.
impl Element for Touchdown {
    const FORMAT: Format = Format::Alphanumeric;

    fn decode(value: &RawValue<'_>) -> Result<Self, ElementError> {
        strict(Self::decode_tolerant(value)?, 35)
    }

    fn decode_tolerant(value: &RawValue<'_>) -> Result<Tolerated<Self>, ElementError> {
        Ok(read_token(value, 35)?.map(Touchdown::from_wire))
    }

    fn encode(&self) -> Result<RawValue<'_>, ElementError> {
        write_text(self.as_str(), self.as_str().chars().count().max(35))
    }
}

/// Identifiers whose structure is checked on reading. The strict reading
/// takes the canonical form only; the tolerant one also a form the
/// constructor normalises (lower case, blanks), with
/// [`DeviationKind::InvalidCharacter`].
macro_rules! checked_element {
    ($($type:ty => $construct:ident;)+) => {
        $(
            impl Element for $type {
                const FORMAT: Format = Format::Alphanumeric;

                fn decode(value: &RawValue<'_>) -> Result<Self, ElementError> {
                    strict(Self::decode_tolerant(value)?, 0)
                }

                fn decode_tolerant(value: &RawValue<'_>) -> Result<Tolerated<Self>, ElementError> {
                    let text = super::ascii(value)?;
                    let checked = <$type>::$construct(text)?;
                    Ok(match checked.as_str() == text {
                        true => Tolerated::clean(checked),
                        false => Tolerated::clean(checked).with(DeviationKind::InvalidCharacter),
                    })
                }

                fn encode(&self) -> Result<RawValue<'_>, ElementError> {
                    Ok(RawValue::Text(Cow::Borrowed(self.as_str().as_bytes())))
                }
            }
        )+
    };
}

checked_element! {
    Iban => parse;
    Bic => parse;
    SegmentId => new;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_read_tolerantly_is_one_the_persisted_formats_load() {
        // The state and a challenge keep these ids as text and read them
        // back with `from_stored`: whatever a message can put into them must
        // pass, each byte at the start, inside and at the end of the value.
        for byte in 0..=u8::MAX {
            for bytes in [[byte, b'I', b'D'], [b'I', byte, b'D'], [b'I', b'D', byte]] {
                let raw = RawValue::Text(Cow::Borrowed(bytes.as_slice()));
                let system = SystemId::decode_tolerant(&raw).unwrap().into_value();
                assert_eq!(SystemId::from_stored(system.as_str().to_owned()), Some(system), "{bytes:?}");
                let dialog = DialogId::decode_tolerant(&raw).unwrap().into_value();
                assert_eq!(DialogId::from_stored(dialog.as_str().to_owned()), Some(dialog), "{bytes:?}");
                let medium = TanMediumName::decode_tolerant(&raw).unwrap().into_value();
                assert_eq!(TanMediumName::from_stored(medium.as_str().to_owned()), Some(medium), "{bytes:?}");
            }
        }
        let long = [b'x'; 300];
        let system = SystemId::decode_tolerant(&RawValue::Text(Cow::Borrowed(&long))).unwrap().into_value();
        assert_eq!(SystemId::from_stored(system.as_str().to_owned()), Some(system));
    }
}

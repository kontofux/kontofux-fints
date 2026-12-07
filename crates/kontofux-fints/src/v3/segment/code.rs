//! Code lists: data elements of the format `code` (Formals B.4.2) whose
//! values the specification enumerates.
//!
//! Each list is an enum declared with [`code_enum!`], which records the wire
//! value of every variant in the table `CODES`, in the order of the
//! specification. The table is the single place where a code value is
//! written down; the codec reads and writes through it.

use crate::compat::DeviationKind;
use crate::v3::segment::element::{ElementError, Tolerated, text_bytes};
use crate::v3::wire::RawValue;

/// Declares a code list: the enum, its `CODES` table and its
/// [`Element`](super::element::Element) implementation.
///
/// ```text
/// code_enum! {
///     /// Synchronisierungsmodus, Formals C.8.1.2.
///     pub enum SyncMode {
///         /// Neue Kundensystem-ID zurückmelden.
///         NewSystemId = "0",
///     }
/// }
/// ```
///
/// A numeric list that banks are known to write with leading zeros (`01`
/// for `1` in a `code ..2`) is declared `pub enum Name: padded { … }`: its
/// tolerant reading accepts the padded form as the code it pads and names
/// [`DeviationKind::PaddedCode`](crate::compat::DeviationKind::PaddedCode);
/// strict reading still refuses it.
///
/// A list whose unknown value would make the data meaningless (the sign of
/// an amount) is declared `pub enum Name: closed { … }`: it has no `Other`
/// variant, and a value outside it fails the segment in both modes.
macro_rules! code_enum {
    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident $(: $form:ident)? {
            $(
                $(#[$variant_meta:meta])*
                $variant:ident = $code:literal
            ),+ $(,)?
        }
    ) => {
        code_enum!(@enum [$($form)?] $(#[$meta])* $vis enum $name { $( $(#[$variant_meta])* $variant ),+ });
        code_enum!(@impl [$($form)?] $name { $( $variant = $code ),+ });
    };
    (@enum [closed] $(#[$meta:meta])* $vis:vis enum $name:ident { $( $(#[$variant_meta:meta])* $variant:ident ),+ }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        $vis enum $name {
            $(
                $(#[$variant_meta])*
                $variant,
            )+
        }
    };
    (@enum [$($form:ident)?] $(#[$meta:meta])* $vis:vis enum $name:ident { $( $(#[$variant_meta:meta])* $variant:ident ),+ }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        $vis enum $name {
            $(
                $(#[$variant_meta])*
                $variant,
            )+
            /// A value outside the list, as the bank sent it
            /// ([`DeviationKind::UnknownCodeValue`](crate::compat::DeviationKind::UnknownCodeValue)).
            /// Read tolerantly only; never written.
            Other($crate::v3::segment::code::CodeValue),
        }
    };
    (@read [] $name:ident, $value:ident) => {
        $crate::v3::segment::code::or_other(
            $crate::v3::segment::code::decode_listed($value, $name::CODES),
            $value,
            $name::Other,
        )
    };
    (@read [padded] $name:ident, $value:ident) => {
        $crate::v3::segment::code::or_other(
            $crate::v3::segment::code::decode_padded($value, $name::CODES),
            $value,
            $name::Other,
        )
    };
    (@read [closed] $name:ident, $value:ident) => {
        $crate::v3::segment::code::decode_listed($value, $name::CODES)
    };
    (@impl [$($form:ident)?] $name:ident { $( $variant:ident = $code:literal ),+ }) => {
        impl $name {
            /// Every value of the list with its code on the wire, in the order
            /// of the specification.
            pub const CODES: &'static [(Self, &'static str)] = &[$((Self::$variant, $code)),+];
        }

        impl $crate::v3::segment::element::Element for $name {
            const FORMAT: $crate::v3::segment::element::Format = $crate::v3::segment::element::Format::Code;

            fn decode(
                value: &$crate::v3::wire::RawValue<'_>,
            ) -> ::core::result::Result<Self, $crate::v3::segment::element::ElementError> {
                $crate::v3::segment::code::decode_listed(value, Self::CODES).map(|listed| listed.into_value())
            }

            fn decode_tolerant(
                value: &$crate::v3::wire::RawValue<'_>,
            ) -> ::core::result::Result<
                $crate::v3::segment::element::Tolerated<Self>,
                $crate::v3::segment::element::ElementError,
            > {
                code_enum!(@read [$($form)?] $name, value)
            }

            fn encode(
                &self,
            ) -> ::core::result::Result<$crate::v3::wire::RawValue<'_>, $crate::v3::segment::element::ElementError>
            {
                Self::CODES
                    .iter()
                    .find(|(variant, _)| variant == self)
                    .map(|(_, code)| $crate::v3::wire::RawValue::Text(::std::borrow::Cow::Borrowed(code.as_bytes())))
                    .ok_or($crate::v3::segment::element::ElementError::UnknownCode)
            }
        }
    };
}

/// The largest code value kept as [`CodeValue`]: longer than every code of
/// the specification's lists.
const MAX_CODE_LEN: usize = 16;

/// A code value outside its list, as received: at most 16 ASCII
/// characters. Created by the library only, when it reads such a value.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct CodeValue {
    bytes: [u8; MAX_CODE_LEN],
    len: u8,
}

impl CodeValue {
    /// The value, if it is printable ASCII of at most 16 characters.
    fn new(bytes: &[u8]) -> Option<Self> {
        if bytes.is_empty() || bytes.len() > MAX_CODE_LEN || !bytes.iter().all(u8::is_ascii_graphic) {
            return None;
        }
        let mut value = Self { bytes: [0; MAX_CODE_LEN], len: u8::try_from(bytes.len()).ok()? };
        value.bytes.get_mut(..bytes.len())?.copy_from_slice(bytes);
        Some(value)
    }

    /// The value as received.
    pub fn as_str(&self) -> &str {
        let bytes = self.bytes.get(..usize::from(self.len)).unwrap_or_default();
        std::str::from_utf8(bytes).unwrap_or_default()
    }
}

impl std::fmt::Debug for CodeValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self.as_str())
    }
}

/// The tolerant reading of a list without tolerance of its own: a listed
/// value, or [`ElementError::UnknownCode`].
pub(crate) fn decode_listed<C: Copy>(
    value: &RawValue<'_>,
    codes: &[(C, &'static str)],
) -> Result<Tolerated<C>, ElementError> {
    let bytes = text_bytes(value)?;
    codes
        .iter()
        .find(|(_, code)| code.as_bytes() == bytes)
        .map(|(variant, _)| Tolerated::clean(*variant))
        .ok_or(ElementError::UnknownCode)
}

/// A value outside the list as `other` with
/// [`DeviationKind::UnknownCodeValue`]; any other result as it is. A value
/// that cannot be a code (not printable ASCII, longer than 16) stays
/// [`ElementError::UnknownCode`].
pub(crate) fn or_other<C>(
    listed: Result<Tolerated<C>, ElementError>,
    value: &RawValue<'_>,
    other: impl FnOnce(CodeValue) -> C,
) -> Result<Tolerated<C>, ElementError> {
    match listed {
        Err(ElementError::UnknownCode) => {
            let raw = CodeValue::new(text_bytes(value)?).ok_or(ElementError::UnknownCode)?;
            Ok(Tolerated::clean(other(raw)).with(DeviationKind::UnknownCodeValue))
        }
        listed => listed,
    }
}

/// The tolerant reading of a numeric code list whose codes banks pad with
/// leading zeros: a value of the list as it is, or a padded one read as the
/// code it pads with [`DeviationKind::PaddedCode`]. A value of zeros only is
/// the code `0`.
pub(crate) fn decode_padded<C: Copy>(
    value: &RawValue<'_>,
    codes: &[(C, &'static str)],
) -> Result<Tolerated<C>, ElementError> {
    let bytes = text_bytes(value)?;
    let find = |wanted: &[u8]| codes.iter().find(|(_, code)| code.as_bytes() == wanted).map(|(variant, _)| *variant);
    if let Some(variant) = find(bytes) {
        return Ok(Tolerated::clean(variant));
    }
    if bytes.len() < 2 || bytes.first() != Some(&b'0') || !bytes.iter().all(u8::is_ascii_digit) {
        return Err(ElementError::UnknownCode);
    }
    let digits =
        bytes.iter().position(|&byte| byte != b'0').map_or(&b"0"[..], |start| bytes.get(start..).unwrap_or_default());
    find(digits)
        .map(|variant| Tolerated::clean(variant).with(DeviationKind::PaddedCode))
        .ok_or(ElementError::UnknownCode)
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use super::*;

    const CODES: &[(u8, &str)] = &[(0, "0"), (1, "1"), (11, "11")];

    fn read(text: &[u8]) -> Result<Tolerated<u8>, ElementError> {
        decode_padded(&RawValue::Text(Cow::Borrowed(text)), CODES)
    }

    #[test]
    fn a_listed_code_is_clean() {
        assert_eq!(read(b"11"), Ok(Tolerated::clean(11)));
    }

    #[test]
    fn a_padded_code_is_the_code_it_pads_with_the_deviation() {
        assert_eq!(read(b"01"), Ok(Tolerated::clean(1).with(DeviationKind::PaddedCode)));
        assert_eq!(read(b"00"), Ok(Tolerated::clean(0).with(DeviationKind::PaddedCode)));
    }

    #[test]
    fn a_value_outside_the_list_is_kept_as_other() {
        let other = or_other(read(b"7"), &RawValue::Text(Cow::Borrowed(b"7")), |_| 99).unwrap();
        assert_eq!(other, Tolerated::clean(99).with(DeviationKind::UnknownCodeValue));
        let binary = RawValue::Text(Cow::Borrowed(b"\x01"));
        assert_eq!(or_other(read(b"\x01"), &binary, |_| 99), Err(ElementError::UnknownCode));
        assert_eq!(CodeValue::new(b"A1").map(|value| value.as_str().to_owned()), Some("A1".to_owned()));
        assert!(CodeValue::new(&[b'1'; 17]).is_none());
    }

    #[test]
    fn a_padded_value_outside_the_list_is_unknown() {
        assert_eq!(read(b"012"), Err(ElementError::UnknownCode));
        assert_eq!(read(b"0x"), Err(ElementError::UnknownCode));
        assert_eq!(read(b"5"), Err(ElementError::UnknownCode));
    }
}

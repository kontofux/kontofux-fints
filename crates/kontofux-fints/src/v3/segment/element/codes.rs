//! Coded elements whose values are not a plain list: `jn`, `cur`, the dialog
//! language, TAN method ids, element references (Formals B.4.2, G; PINTAN D).

use std::borrow::Cow;

use super::number::{digits, numeric};
use super::{Element, ElementError, Format, ascii, owned_text, text_bytes};
use crate::types::{Currency, ElementRef, Language, TanMethodId};
use crate::v3::wire::RawValue;

impl Element for bool {
    /// `jn`: `J` or `N`, in upper case (Formals B.4.2).
    const FORMAT: Format = Format::YesNo;

    fn decode(value: &RawValue<'_>) -> Result<Self, ElementError> {
        match text_bytes(value)? {
            b"J" => Ok(true),
            b"N" => Ok(false),
            _ => Err(ElementError::UnknownCode),
        }
    }

    fn encode(&self) -> Result<RawValue<'_>, ElementError> {
        Ok(RawValue::Text(Cow::Borrowed(if *self { b"J" } else { b"N" })))
    }
}

impl Element for Currency {
    /// `cur`: ISO 4217, three upper-case letters (Formals B.4.2).
    const FORMAT: Format = Format::Currency;

    fn decode(value: &RawValue<'_>) -> Result<Self, ElementError> {
        let text = ascii(value)?;
        if text.len() != 3 {
            return Err(ElementError::WrongLength { expected: 3 });
        }
        Currency::new(text).map_err(|_| ElementError::InvalidCharacter)
    }

    fn encode(&self) -> Result<RawValue<'_>, ElementError> {
        Ok(RawValue::Text(Cow::Borrowed(self.as_str().as_bytes())))
    }
}

impl Element for Language {
    /// Dialogsprache (`code ..3`): 0 bank default, 1 German, 2 English, 3
    /// French (Formals G).
    const FORMAT: Format = Format::Code;

    fn decode(value: &RawValue<'_>) -> Result<Self, ElementError> {
        match text_bytes(value)? {
            b"0" => Ok(Self::BankDefault),
            b"1" => Ok(Self::German),
            b"2" => Ok(Self::English),
            b"3" => Ok(Self::French),
            _ => Err(ElementError::UnknownCode),
        }
    }

    fn encode(&self) -> Result<RawValue<'_>, ElementError> {
        owned_text(&self.code().to_string())
    }
}

impl Element for TanMethodId {
    /// Sicherheitsfunktion, kodiert (`code ..3`): 900 to 997, 999 (PINTAN D).
    const FORMAT: Format = Format::Code;

    fn decode(value: &RawValue<'_>) -> Result<Self, ElementError> {
        let code = numeric(value, 3).map_err(|_| ElementError::UnknownCode)?;
        u16::try_from(code).ok().and_then(|code| TanMethodId::new(code).ok()).ok_or(ElementError::UnknownCode)
    }

    fn encode(&self) -> Result<RawValue<'_>, ElementError> {
        owned_text(&self.get().to_string())
    }
}

/// The longest element reference: `an ..7` (Formals G "Bezugsdatenelement").
const ELEMENT_REF_MAX: usize = 7;

impl Element for ElementRef {
    /// Bezugsdatenelement (`an ..7`, Formals G): `3` for a data element,
    /// `3,2` for a group element; positions start at 1.
    const FORMAT: Format = Format::Alphanumeric;

    fn decode(value: &RawValue<'_>) -> Result<Self, ElementError> {
        let text = ascii(value)?;
        if text.len() > ELEMENT_REF_MAX {
            return Err(ElementError::TooLong { max: ELEMENT_REF_MAX });
        }
        let position = |part: &str| {
            u16::try_from(digits(part)?).ok().filter(|position| *position >= 1).ok_or(ElementError::OutOfRange)
        };
        match text.split_once(',') {
            None => Ok(Self { element: position(text)?, group_element: None }),
            Some((element, group)) => Ok(Self { element: position(element)?, group_element: Some(position(group)?) }),
        }
    }

    fn encode(&self) -> Result<RawValue<'_>, ElementError> {
        let text = match self.group_element {
            None => self.element.to_string(),
            Some(group) => format!("{},{group}", self.element),
        };
        if text.len() > ELEMENT_REF_MAX {
            return Err(ElementError::TooLong { max: ELEMENT_REF_MAX });
        }
        owned_text(&text)
    }
}

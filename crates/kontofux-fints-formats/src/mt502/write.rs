//! Writing an [`Order`] as MT 502 "(erweitert)" [Datenformate C.1.2]: the
//! fields in the order of the chapter's table, each value checked before
//! it is written.

use super::codes::{ORDER_TYPES, SESSIONS, SPECIAL_CONDITIONS, VALIDITIES, is_bank_code};
use crate::charset::InvalidCharacter;
use crate::diag::WriteError;
use crate::securities::{
    DepotAccount, Instrument, Order, OrderPrice, OrderType, Quantity, QuantityKind, Side, SpecialCondition,
    TradingSession, Validity, Venue,
};
use crate::swift::text::is_allowed;
use crate::swift::values::format;
use crate::types::{Date, Decimal};

/// The longest number of format `d ..15`, with its comma.
const MAX_NUMBER: usize = 15;

/// The message being written: fields, each on a line of its own after a
/// CR LF; [`Document::finish`] adds the end marker CR LF `-`.
#[derive(Debug, Default)]
struct Document {
    text: String,
}

impl Document {
    fn field(&mut self, field: &str) {
        self.text.push_str("\r\n");
        self.text.push_str(field);
    }

    /// The message in ISO 8859-1: every character was checked to be one.
    fn finish(mut self) -> Vec<u8> {
        self.text.push_str("\r\n-");
        self.text.chars().filter_map(|character| u8::try_from(u32::from(character)).ok()).collect()
    }
}

/// Writes `order`; see [`crate::mt502`] for what is written and refused.
pub(super) fn write(order: &Order) -> Result<Vec<u8>, WriteError> {
    let mut document = Document::default();
    for field in [":16R:GENL", ":20C::SEME//NONREF", ":23G:NEWM", ":22F::TRTR//TRAD", ":16S:GENL", ":16R:ORDRDET"] {
        document.field(field);
    }
    document.field(&venue(order.venue())?);
    let (code, prices) = order_type(order.order_type())?;
    for (qualifier, price) in prices {
        document.field(":16R:PRIC");
        document.field(&self::price(qualifier, price)?);
        document.field(":16S:PRIC");
    }
    document.field(match order.side() {
        Side::Buy => ":22H::BUSE//BUYI",
        Side::Sell => ":22H::BUSE//SELL",
    });
    document.field(&session(order.session()));
    document.field(&code);
    if let Some(special) = order.special() {
        document.field(&self::special(special)?);
    }
    if let Some((validity, _)) = order.validity() {
        document.field(&self::validity(validity)?);
    }
    document.field(":22H::PAYM//APMT");
    if let Some(expiry) = expiry(order.validity())? {
        document.field(&format!(":98A::EXPI//{}", date(expiry)));
    }
    parties(order, &mut document)?;
    document.field(&format!(":36B::ORDR//{}", quantity(order.quantity())?));
    if let Some(SpecialCondition::Iceberg { peak }) = order.special() {
        document.field(&format!(":36B::MAXF//{}", quantity(*peak)?));
    }
    document.field(&instrument(order.instrument()));
    document.field(":16S:ORDRDET");
    Ok(document.finish())
}

/// Subsequence B2 `TRADPRTY`: the account-keeping bank, the depot, the
/// cash account, the telephone number and the depot key.
fn parties(order: &Order, document: &mut Document) -> Result<(), WriteError> {
    let bank_code = order.depot().bank_code().ok_or(WriteError::Missing { field: ":95R::INVE" })?;
    document.field(":16R:TRADPRTY");
    document.field(&format!(":95R::INVE/DEBL/{}", text(":95R::INVE", bank_code, 34)?));
    document.field(&format!(":97A::SAFE//{}", account(":97A::SAFE", order.depot())?));
    if let Some(cash) = order.cash_account() {
        document.field(&format!(":97A::CASH//{}", account(":97A::CASH", cash)?));
    }
    if let Some(contact) = order.contact() {
        document.field(&format!(":70C::PACO//{}", text(":70C::PACO", contact, 35)?));
    }
    if let Some(key) = order.depot_key() {
        // "Depotschlüssel des zu verkaufenden Wertpapiers (nur bei Verkäufen)".
        if order.side() == Side::Buy {
            return Err(WriteError::NotAllowed { field: ":70C::SKDE" });
        }
        document.field(&format!(":70C::SKDE//{}", text(":70C::SKDE", key, 35)?));
    }
    document.field(":16S:TRADPRTY");
    Ok(())
}

/// `:94B::TRAD/`: the sender code `ZEKR` "nur bei FREE".
fn venue(venue: &Venue) -> Result<String, WriteError> {
    const FIELD: &str = ":94B::TRAD";
    Ok(match venue {
        Venue::Exchange(mic) => format!(":94B::TRAD//EXCH/{}", self::mic(mic)?),
        Venue::OverTheCounter(None) => ":94B::TRAD//OTCO".to_owned(),
        Venue::OverTheCounter(Some(name)) => format!(":94B::TRAD//OTCO/{}", text(FIELD, name, 30)?),
        Venue::BestExecution(None) => ":94B::TRAD/ZEKR/FREE".to_owned(),
        Venue::BestExecution(Some(mic)) => format!(":94B::TRAD/ZEKR/FREE/{}", self::mic(mic)?),
    })
}

/// The code of an exchange: its MIC, four upper-case letters or digits.
fn mic(mic: &str) -> Result<&str, WriteError> {
    let valid = mic.len() == 4 && mic.bytes().all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit());
    valid.then_some(mic).ok_or(WriteError::Code { field: ":94B::TRAD" })
}

/// `:22F::TRSE//`.
fn session(session: TradingSession) -> String {
    let code = SESSIONS.iter().find(|(known, _)| *known == session).map_or("", |(_, code)| code);
    format!(":22F::TRSE//{code}")
}

/// The prices of sequence B1, by qualifier, in the order of the blocks.
type Prices<'o> = Vec<(&'static str, &'o OrderPrice)>;

/// `:22F::TOOR/` with the kind of limit, and the prices of sequence B1 it
/// requires, in the positions of "Belegung der Preise in Subfolge B1 für
/// OCOO und TRST".
fn order_type(order_type: &OrderType) -> Result<(String, Prices<'_>), WriteError> {
    let standard = |code: &str| format!(":22F::TOOR//{code}");
    let zekr = |code: &str| format!(":22F::TOOR/ZEKR/{code}");
    Ok(match order_type {
        OrderType::Market => (standard("MAKT"), Vec::new()),
        OrderType::Limit(limit) => (standard("LMTO"), vec![("LIMI", limit)]),
        OrderType::Stop(stop) => (standard("STOP"), vec![("LIMI", stop)]),
        OrderType::StopLimit { limit, stop } => (standard("STLI"), vec![("LIMI", limit), ("STOP", stop)]),
        OrderType::MarketToLimit(limit) => (zekr("MTLO"), vec![("LIMI", limit)]),
        OrderType::OneCancelsOther { stop_limit, stop, limit } => {
            let first = stop_limit.as_ref().map(|price| ("LIMI", price));
            (zekr("OCOO"), first.into_iter().chain([("STOP", stop), ("LIMI", limit)]).collect())
        }
        OrderType::TrailingStop { limit_offset, stop, distance } => {
            let first = limit_offset.as_ref().map(|price| ("LIMI", price));
            (zekr("TRST"), first.into_iter().chain([("STOP", stop), ("LIMI", distance)]).collect())
        }
        OrderType::BankSpecific { code, limit } => {
            let code = bank_code(":22F::TOOR", code, ORDER_TYPES.into_iter())?;
            (zekr(code), limit.iter().map(|price| ("LIMI", price)).collect())
        }
    })
}

/// The second `:22F::TOOR/`: `ZEKR` "nur bei ICEB, XBST und
/// institutsindividuellen Codes".
fn special(condition: &SpecialCondition) -> Result<String, WriteError> {
    Ok(match condition {
        SpecialCondition::AllOrNone => ":22F::TOOR//ALNO".to_owned(),
        SpecialCondition::Carefully => ":22F::TOOR//CARE".to_owned(),
        SpecialCondition::Iceberg { .. } => ":22F::TOOR/ZEKR/ICEB".to_owned(),
        SpecialCondition::XetraBest => ":22F::TOOR/ZEKR/XBST".to_owned(),
        SpecialCondition::BankSpecific(code) => {
            format!(":22F::TOOR/ZEKR/{}", bank_code(":22F::TOOR", code, SPECIAL_CONDITIONS.into_iter())?)
        }
    })
}

/// `:22F::TILI/`: `ZEKR` "nur bei institutsindividuellen Codes".
fn validity(validity: &Validity) -> Result<String, WriteError> {
    if let Validity::BankSpecific(code) = validity {
        let standard = VALIDITIES.iter().map(|(_, code)| *code);
        return Ok(format!(":22F::TILI/ZEKR/{}", bank_code(":22F::TILI", code, standard)?));
    }
    let code = VALIDITIES.iter().find(|(known, _)| known == validity).map_or("", |(_, code)| code);
    Ok(format!(":22F::TILI//{code}"))
}

/// A bank's own code, which must not be one of the `standard` ones.
fn bank_code<'c, 's>(
    field: &'static str,
    code: &'c str,
    standard: impl Iterator<Item = &'s str>,
) -> Result<&'c str, WriteError> {
    is_bank_code(code, standard).then_some(code).ok_or(WriteError::Code { field })
}

/// `:98A::EXPI//`: "Feld muss belegt werden, wenn B:22F:TILI = „GTHD“".
fn expiry(validity: Option<(&Validity, Option<Date>)>) -> Result<Option<Date>, WriteError> {
    match validity {
        Some((Validity::ThroughDate, None)) => Err(WriteError::Missing { field: ":98A::EXPI" }),
        Some((_, expiry)) => Ok(expiry),
        None => Ok(None),
    }
}

/// A date `JJJJMMTT`.
fn date(date: Date) -> String {
    format!("{:04}{:02}{:02}", date.year(), date.month(), date.day())
}

/// A price of sequence B1: option A `PRCT` for a percentage, option B
/// `ACTU` with the currency for an amount.
fn price(qualifier: &str, price: &OrderPrice) -> Result<String, WriteError> {
    Ok(match price {
        OrderPrice::Percent(percent) => format!(":90A::{qualifier}//PRCT/{}", number(*percent)?),
        OrderPrice::Amount(money) => format!(":90B::{qualifier}//ACTU/{}{}", money.currency, number(money.value)?),
    })
}

/// `UNIT/100,` or `FAMT/50000,`.
fn quantity(quantity: Quantity) -> Result<String, WriteError> {
    let kind = match quantity.kind() {
        QuantityKind::Units => "UNIT",
        QuantityKind::FaceAmount => "FAMT",
    };
    Ok(format!("{kind}/{}", number(quantity.value())?))
}

/// A positive number in the format `d ..15`.
fn number(value: Decimal) -> Result<String, WriteError> {
    if value.is_negative() || value.mantissa() == 0 {
        return Err(WriteError::Amount);
    }
    format(value).filter(|text| text.len() <= MAX_NUMBER).ok_or(WriteError::Amount)
}

/// `:35B:`: "ISIN" and a blank before the ISIN, or "/DE/" before the WKN.
fn instrument(instrument: &Instrument) -> String {
    match (instrument.isin_code(), instrument.wkn_code()) {
        (Some(isin), _) => format!(":35B:ISIN {isin}"),
        (None, Some(wkn)) => format!(":35B:/DE/{wkn}"),
        (None, None) => ":35B:".to_owned(),
    }
}

/// An account `BLZ/Kontonummer`, `x ..35` with the `/`.
fn account(field: &'static str, account: &DepotAccount) -> Result<String, WriteError> {
    let bank_code = account.bank_code().ok_or(WriteError::Missing { field })?;
    text(field, &format!("{bank_code}/{}", account.number()), 35)?;
    text(field, account.number(), 35)?;
    Ok(format!("{bank_code}/{}", account.number()))
}

/// A text of format `x` with at most `max` characters, refused (never
/// changed) if it is empty, longer, has a character outside the SWIFT set
/// or would begin a line with `:` or `-` [Datenformate C].
fn text<'t>(field: &'static str, value: &'t str, max: usize) -> Result<&'t str, WriteError> {
    let invalid = |character, position| WriteError::InvalidCharacter {
        field,
        character: InvalidCharacter { character, position },
    };
    if let Some((position, character)) = value.chars().enumerate().find(|(_, character)| !is_allowed(*character)) {
        return Err(invalid(character, position));
    }
    if let Some(first @ (':' | '-')) = value.chars().next() {
        return Err(invalid(first, 0));
    }
    let count = value.chars().count();
    if count == 0 || count > max {
        return Err(WriteError::Length { field, max });
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_positive_and_fit_fifteen_characters() {
        let number = |text: &str| number(Decimal::parse(text).unwrap());
        assert_eq!(number("52.70"), Ok("52,7".to_owned()));
        assert_eq!(number("12345678901234"), Ok("12345678901234,".to_owned()));
        assert_eq!(number("0.0000000"), Err(WriteError::Amount));
        assert_eq!(number("-1"), Err(WriteError::Amount));
        assert_eq!(number("123456789012345"), Err(WriteError::Amount));
        assert_eq!(number("1234567.12345678"), Err(WriteError::Amount));
    }

    #[test]
    fn a_bank_code_is_four_letters_and_no_standard_code() {
        let standard = || VALIDITIES.iter().map(|(_, code)| *code);
        assert_eq!(bank_code(":22F::TILI", "ULTI", standard()), Ok("ULTI"));
        for refused in ["GDAY", "ULT1", "ulti", "ULTIM", "ULT"] {
            assert_eq!(bank_code(":22F::TILI", refused, standard()), Err(WriteError::Code { field: ":22F::TILI" }));
        }
    }

    #[test]
    fn texts_are_checked_and_never_changed() {
        assert_eq!(text(":70C::PACO", "030/1234567", 35), Ok("030/1234567"));
        assert_eq!(text(":70C::PACO", "", 35), Err(WriteError::Length { field: ":70C::PACO", max: 35 }));
        let refused = text(":70C::PACO", "a\r\nb", 35);
        assert!(matches!(refused, Err(WriteError::InvalidCharacter { character, .. }) if character.position == 1));
    }

    #[test]
    fn an_account_needs_its_bank_code_and_fits_thirty_five_characters() {
        let long = DepotAccount::new("10020030", &"1".repeat(27));
        assert_eq!(account(":97A::SAFE", &long), Err(WriteError::Length { field: ":97A::SAFE", max: 35 }));
        let fits = DepotAccount::new("10020030", &"1".repeat(26));
        assert!(account(":97A::SAFE", &fits).is_ok());
        let without = DepotAccount { bank_code: None, number: "1".to_owned() };
        assert_eq!(account(":97A::CASH", &without), Err(WriteError::Missing { field: ":97A::CASH" }));
    }
}

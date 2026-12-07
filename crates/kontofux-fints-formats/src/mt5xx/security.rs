//! Fields several securities messages share: the security (`:35B:`), an
//! account (`:97A:`) and the price of a statement with its source and date
//! (`:90a:`, `:94B::PRIC//`, `:98a::PRIC//`) [Datenformate C.4, C.5].

use super::values::price;
use super::{Context, Item};
use crate::diag::DiagnosticKind;
use crate::securities::{DepotAccount, Price, PriceKind, PriceSourceKind, PriceValue, SecurityId, Timestamp};

/// Field `:35B:`: "ISIN" and a blank before the ISIN on the first line,
/// "/DE/" before the WKN on the first line that has it, the description in
/// the other lines [Datenformate C.4]. A field with neither ISIN nor WKN is
/// reported as missing its identification and kept with its description.
pub(crate) fn security(item: &Item<'_, '_>, cx: &mut Context<'_>) -> SecurityId {
    let mut security = SecurityId { isin: None, wkn: None, description: Vec::new() };
    for (index, line) in item.lines().enumerate() {
        let line = line.trim();
        if let Some(isin) = line.strip_prefix("ISIN ").filter(|_| index == 0) {
            security.isin = Some(isin.trim().to_owned()).filter(|isin| !isin.is_empty());
        } else if let Some(wkn) = line.strip_prefix("/DE/").filter(|_| security.wkn.is_none()) {
            security.wkn = Some(wkn.trim().to_owned()).filter(|wkn| !wkn.is_empty());
        } else if !line.is_empty() {
            security.description.push(line.to_owned());
        }
    }
    if security.isin.is_none() && security.wkn.is_none() {
        cx.report_at(DiagnosticKind::MissingField, item);
    }
    security
}

/// An account of field `:97A:`: "BLZ gefolgt von „/“ und der Kontonummer"
/// [Datenformate C.4]; without a `/` the whole value is the number. `None`
/// for an empty number.
pub(crate) fn account(value: &str) -> Option<DepotAccount> {
    let (bank_code, number) = match value.split_once('/') {
        Some((bank_code, number)) => (Some(bank_code.trim().to_owned()).filter(|code| !code.is_empty()), number),
        None => (None, value),
    };
    let number = number.trim();
    (!number.is_empty()).then(|| DepotAccount { bank_code, number: number.to_owned() })
}

/// The price of a statement's security, collected from its fields in any
/// order: `:90a:` with `MRKT` or `INDC`, `:94B::PRIC//`, `:98a::PRIC//`.
#[derive(Debug, Default)]
pub(crate) struct PriceFields {
    value: Option<(PriceKind, PriceValue)>,
    source: Option<PriceSourceKind>,
    market: Option<String>,
    quoted: Option<Timestamp>,
}

impl PriceFields {
    /// Takes `item` if it is one of the price's fields; `false` otherwise.
    pub fn take(&mut self, item: &Item<'_, '_>, cx: &mut Context<'_>) -> bool {
        match (item.tag, item.qualifier) {
            (":90A:" | ":90B:", _) => self.price(item, cx),
            (":94B:", "PRIC") => self.source(item, cx),
            (":98A:" | ":98C:", "PRIC") => self.quoted = cx.timestamp(item),
            _ => return false,
        }
        true
    }

    /// `:90A::MRKT//PRCT/105,`, `:90B::INDC//ACTU/USD45,6789`.
    fn price(&mut self, item: &Item<'_, '_>, cx: &mut Context<'_>) {
        let kind = match item.qualifier {
            "MRKT" => PriceKind::Market,
            "INDC" => PriceKind::Indicative,
            _ => {
                cx.report_at(DiagnosticKind::UnknownCode, item);
                PriceKind::Other
            }
        };
        match item.option().and_then(|option| price(option, item.value)) {
            Some(read) => {
                if read.percent_in_option_b {
                    cx.report_at(DiagnosticKind::Structure, item);
                }
                self.value = Some((kind, read.value));
            }
            None => cx.report_at(DiagnosticKind::InvalidAmount, item),
        }
    }

    /// `:94B::PRIC//LMAR/XFRA`: the source and, for an exchange, its MIC.
    fn source(&mut self, item: &Item<'_, '_>, cx: &mut Context<'_>) {
        let (code, market) = item.value.split_once('/').unwrap_or((item.value, ""));
        self.source = Some(match code {
            "LMAR" => PriceSourceKind::LocalMarket,
            "THEO" => PriceSourceKind::Theoretical,
            "VEND" => PriceSourceKind::Vendor,
            _ => {
                cx.report_at(DiagnosticKind::UnknownCode, item);
                PriceSourceKind::Other
            }
        });
        self.market = Some(market.trim().to_owned()).filter(|market| !market.is_empty());
    }

    /// The price, if the message has one.
    pub fn finish(self) -> Option<Price> {
        let (kind, value) = self.value?;
        Some(Price { kind, value, source: self.source, market: self.market, quoted: self.quoted })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_account_is_a_bank_code_and_a_number() {
        let depot = account("10020030/1234567").unwrap();
        assert_eq!((depot.bank_code(), depot.number()), (Some("10020030"), "1234567"));
        let bare = account("1234567").unwrap();
        assert_eq!((bare.bank_code(), bare.number()), (None, "1234567"));
        assert_eq!(account("10020030/"), None);
        assert_eq!(account(""), None);
    }
}

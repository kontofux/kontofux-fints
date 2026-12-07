//! The parties of a confirmation (`CONFPRTY`) and the attributes of its
//! security (`FIA`), the subsequences C1 and C2 that MT 513 and MT 515
//! share [Datenformate C.2, C.3].

use super::block::Block;
use super::security::account;
use super::values::{date, signed_amount};
use super::{Context, Item, malformed};
use crate::diag::{DiagnosticKind, ReadError};
use crate::securities::{
    AttributeDateKind, ConfirmationParties, IndicatorKind, InstrumentAttributes, NumberKind, RateKind,
};
use crate::types::Currency;

/// Subsequence C1 `CONFPRTY`: the executing bank (`:95R::INVE/DEBL/`, or
/// `:95Q::INVE//` as the second example of [Datenformate C.3] writes it,
/// reported), the customer's depot and cash account and the declaration.
/// Without the executing bank the confirmation does not say who executed
/// it ([`ReadError::Malformed`]).
pub(crate) fn parties(block: &Block<'_>, cx: &mut Context<'_>) -> Result<ConfirmationParties, ReadError> {
    let mut executing_bank = None;
    let mut parties =
        ConfirmationParties { executing_bank: String::new(), depot: None, cash_account: None, declaration: Vec::new() };
    for field in &block.fields {
        let item = Item::of(field);
        match (item.tag, item.qualifier) {
            (":95R:", "INVE") => {
                // The bank code is a German one, "DEBL" [Datenformate C.2 C1].
                if item.issuer != "DEBL" {
                    cx.report_at(DiagnosticKind::UnknownCode, &item);
                }
                executing_bank = Some(item.value.trim().to_owned());
            }
            (":95Q:", "INVE") => {
                cx.report_at(DiagnosticKind::Structure, &item);
                executing_bank = Some(item.lines().collect::<Vec<_>>().join(" ").trim().to_owned());
            }
            (":97A:", "SAFE") => parties.depot = account(item.value),
            (":97A:", "CASH") => parties.cash_account = account(item.value),
            (":70E:", "DECL") => parties.declaration = item.text(),
            _ => cx.unknown(&item),
        }
    }
    for inner in &block.blocks {
        cx.unknown_block(inner);
    }
    parties.executing_bank =
        executing_bank.filter(|bank| !bank.is_empty()).ok_or_else(|| malformed(":95R::INVE", block.line))?;
    Ok(parties)
}

/// Subsequence C2 `FIA`: indicators (`:22F:`), the currency of the face
/// amount (`:11A::DENO//`), dates (`:98A:`), rates (`:92A:`), numbers
/// (`:13B:`) and the free text (`:70E::FIAN//`). What cannot be read is
/// reported and left out.
pub(crate) fn attributes(block: &Block<'_>, cx: &mut Context<'_>) -> InstrumentAttributes {
    let mut attributes = InstrumentAttributes::default();
    for field in &block.fields {
        let item = Item::of(field);
        match item.tag {
            ":22F:" => match indicator_kind(item.qualifier) {
                Some(kind) => attributes.indicators.push((kind, item.value.trim().to_owned())),
                None => cx.unknown(&item),
            },
            ":11A:" if item.qualifier == "DENO" => match Currency::new(item.value.trim()) {
                Ok(currency) => attributes.denomination = Some(currency),
                Err(_) => cx.report_at(DiagnosticKind::UnknownCode, &item),
            },
            ":98A:" => match date(item.value) {
                Some(date) => attributes.dates.push((date_kind(&item, cx), date)),
                None => cx.report_at(DiagnosticKind::InvalidDate, &item),
            },
            ":92A:" => match signed_amount(item.value) {
                Some(rate) => attributes.rates.push((rate_kind(&item, cx), rate)),
                None => cx.report_at(DiagnosticKind::InvalidAmount, &item),
            },
            ":13B:" => attributes.numbers.push((number_kind(&item, cx), item.value.trim().to_owned())),
            ":70E:" if item.qualifier == "FIAN" => attributes.narrative = item.text(),
            _ => cx.unknown(&item),
        }
    }
    for inner in &block.blocks {
        cx.unknown_block(inner);
    }
    attributes
}

fn indicator_kind(qualifier: &str) -> Option<IndicatorKind> {
    Some(match qualifier {
        "MICO" => IndicatorKind::InterestMethod,
        "FORM" => IndicatorKind::Form,
        "PFRE" => IndicatorKind::PaymentFrequency,
        "PREF" => IndicatorKind::Preference,
        "PAYS" => IndicatorKind::PaymentStatus,
        "REST" => IndicatorKind::Restriction,
        _ => return None,
    })
}

fn date_kind(item: &Item<'_, '_>, cx: &mut Context<'_>) -> AttributeDateKind {
    match item.qualifier {
        "COUP" => AttributeDateKind::NextCoupon,
        "EXPI" => AttributeDateKind::Expiry,
        "FRNR" => AttributeDateKind::FloatingRateReset,
        "MATU" => AttributeDateKind::Maturity,
        "ISSU" => AttributeDateKind::Issue,
        "CALD" => AttributeDateKind::Call,
        "CONV" => AttributeDateKind::Conversion,
        "PUTT" => AttributeDateKind::Put,
        "DDTE" => AttributeDateKind::InterestFrom,
        _ => {
            cx.report_at(DiagnosticKind::UnknownCode, item);
            AttributeDateKind::Other
        }
    }
}

fn rate_kind(item: &Item<'_, '_>, cx: &mut Context<'_>) -> RateKind {
    match item.qualifier {
        "PRFC" => RateKind::PreviousFactor,
        "CUFC" => RateKind::CurrentFactor,
        "NWFC" => RateKind::NextFactor,
        "INTR" => RateKind::Interest,
        "NXRT" => RateKind::NextInterest,
        _ => {
            cx.report_at(DiagnosticKind::UnknownCode, item);
            RateKind::Other
        }
    }
}

fn number_kind(item: &Item<'_, '_>, cx: &mut Context<'_>) -> NumberKind {
    match item.qualifier {
        "COUP" => NumberKind::Coupon,
        "POOL" => NumberKind::Pool,
        "LOTS" => NumberKind::Lot,
        "VERN" => NumberKind::Version,
        _ => {
            cx.report_at(DiagnosticKind::UnknownCode, item);
            NumberKind::Other
        }
    }
}

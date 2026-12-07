//! The securities part of the bridge: an [`Order`] becomes the protocol
//! library's `SecuritiesOrder` with the same depot and cash account as its
//! MT 502, and the documents of a receipt or order state are read by their
//! format tag.

use kontofux_fints::op::SecuritiesOrder;
use kontofux_fints::payload::{Payload, PayloadFormat};
use kontofux_fints::types::{AccountRef, BankCode};

use crate::diag::{Limits, Read, ReadError, WriteError};
use crate::securities::{DepotAccount, ExecutionNotice, Order, OrderCopy, Settlement};
use crate::{mt502, mt513, mt515};

/// The form `:97A:` gives an account of the user parameter data: its bank
/// code and national number ("BLZ gefolgt von „/“ und der Kontonummer"
/// [Datenformate C.1.2]), for the depot (`SAFE`) and cash account (`CASH`)
/// of an [`Order`]. [`WriteError::Missing`] (`":97A:"`) for an account
/// without national number or with a bank outside Germany.
///
/// # Errors
///
/// [`WriteError`] naming the field that cannot be written (see above).
pub fn depot_account(account: &AccountRef) -> Result<DepotAccount, WriteError> {
    let bank = account.bank().filter(|bank| bank.country() == BankCode::GERMANY);
    match (account.number(), bank) {
        (Some(number), Some(bank)) => Ok(DepotAccount::new(bank.code(), number)),
        _ => Err(WriteError::Missing { field: ":97A:" }),
    }
}

/// The securities order operation (`HKWPO`) for `order` in `depot`, the
/// depot of the user parameter data, with the MT 502 written by
/// [`crate::mt502::write`]. The segment and the MT 502 must name the same
/// depot [Messages C.4.1.2.3 "Depot": "Das Feld muss identisch sein mit
/// dem Depotkonto im Feld B2:97A:"]: an order whose depot is not `depot`
/// is [`WriteError::Mismatch`] (`":97A::SAFE"`), a `depot` without its
/// national form [`WriteError::Missing`] (`":97A:"`).
///
/// The operation has no "Verrechnungskonto": where the bank's parameters
/// make it mandatory, or the order names a cash account the segment should
/// repeat, use [`securities_order_with_clearing_account`].
///
/// The result is a first submission. What the user must see or confirm
/// before and after it (key information document, important information,
/// a confirmation after "Erneutes Senden erforderlich") stays with the
/// application: `SecuritiesOrder::kid`, `acknowledging`, `confirming`.
///
/// # Errors
///
/// [`WriteError`] naming the field that cannot be written (see above).
pub fn securities_order(depot: &AccountRef, order: &Order) -> Result<SecuritiesOrder, WriteError> {
    if depot_account(depot)? != *order.depot() {
        return Err(WriteError::Mismatch { field: ":97A::SAFE" });
    }
    let document = mt502::write(order)?;
    Ok(SecuritiesOrder::new(depot.clone(), document))
}

/// [`securities_order`] with `clearing` as the segment's "Verrechnungskonto",
/// which "muss identisch mit dem Feld B2:97A:, Qualifier „CASH“, sein"
/// [Messages C.4.1.2.3]: the order's cash account must be `clearing`
/// ([`WriteError::Mismatch`] `":97A::CASH"`), and an order without one is
/// [`WriteError::Missing`] (`":97A::CASH"`).
///
/// `clearing` is the account of the user parameter data, with the IBAN the
/// segment's `kti` may carry; an account in national form only cannot be
/// built outside the protocol library.
///
/// # Errors
///
/// [`WriteError`] naming the field that cannot be written (see above).
pub fn securities_order_with_clearing_account(
    depot: &AccountRef,
    clearing: &AccountRef,
    order: &Order,
) -> Result<SecuritiesOrder, WriteError> {
    let cash = depot_account(clearing)?;
    match order.cash_account() {
        Some(account) if *account == cash => {}
        Some(_) => return Err(WriteError::Mismatch { field: ":97A::CASH" }),
        None => return Err(WriteError::Missing { field: ":97A::CASH" }),
    }
    Ok(securities_order(depot, order)?.clearing_account(clearing.clone()))
}

/// Reads the execution notice of a receipt or order state (a payload
/// tagged MT 513) with [`crate::mt513::read`]; another format is
/// [`ReadError::NotRecognised`].
///
/// # Errors
///
/// [`ReadError::NotRecognised`] for a payload of another format; otherwise the errors of the reader
/// it uses.
pub fn read_execution_notices(payload: &Payload, limits: &Limits) -> Result<Read<Vec<ExecutionNotice>>, ReadError> {
    match payload.format() {
        PayloadFormat::Mt513 => mt513::read(payload.bytes(), limits),
        _ => Err(ReadError::NotRecognised),
    }
}

/// Reads the settlement of a receipt or order state (a payload tagged
/// MT 515) with [`crate::mt515::read`]; another format is
/// [`ReadError::NotRecognised`].
///
/// # Errors
///
/// [`ReadError::NotRecognised`] for a payload of another format; otherwise the errors of the reader
/// it uses.
pub fn read_settlements(payload: &Payload, limits: &Limits) -> Result<Read<Vec<Settlement>>, ReadError> {
    match payload.format() {
        PayloadFormat::Mt515 => mt515::read(payload.bytes(), limits),
        _ => Err(ReadError::NotRecognised),
    }
}

/// Reads the copy of an order of an order state or the order history (a
/// payload tagged MT 502, "Orderanzeigeinformation" with `/COPY`
/// [Messages C.4.2.2.3]) with [`crate::mt502::read`]; another format is
/// [`ReadError::NotRecognised`].
///
/// # Errors
///
/// [`ReadError::NotRecognised`] for a payload of another format; otherwise the errors of the reader
/// it uses.
pub fn read_order_copies(payload: &Payload, limits: &Limits) -> Result<Read<Vec<OrderCopy>>, ReadError> {
    match payload.format() {
        PayloadFormat::Mt502 => mt502::read(payload.bytes(), limits),
        _ => Err(ReadError::NotRecognised),
    }
}

#[cfg(test)]
mod tests {
    use kontofux_fints::types::Iban;

    use super::*;

    fn depot() -> AccountRef {
        AccountRef::sepa(Iban::parse("DE89370400440532013000").unwrap(), None)
            .with_national("0532013000", None, BankCode::germany("37040044").unwrap())
            .unwrap()
    }

    #[test]
    fn an_account_of_the_user_parameter_data_is_named_by_bank_code_and_number() {
        let account = depot_account(&depot()).unwrap();
        assert_eq!((account.bank_code(), account.number()), (Some("37040044"), "0532013000"));
        let sepa_only = AccountRef::sepa(Iban::parse("DE89370400440532013000").unwrap(), None);
        assert_eq!(depot_account(&sepa_only), Err(WriteError::Missing { field: ":97A:" }));
        let abroad = AccountRef::sepa(Iban::parse("DE89370400440532013000").unwrap(), None)
            .with_national("1", None, BankCode::new(40, "12000").unwrap())
            .unwrap();
        assert_eq!(depot_account(&abroad), Err(WriteError::Missing { field: ":97A:" }));
    }

    #[test]
    fn other_formats_are_not_read_as_confirmations_or_copies() {
        let limits = Limits::default();
        let mt535 = Payload::new(PayloadFormat::Mt535, b"\r\n:16R:GENL\r\n:16S:GENL\r\n-".to_vec());
        assert_eq!(read_execution_notices(&mt535, &limits), Err(ReadError::NotRecognised));
        assert_eq!(read_settlements(&mt535, &limits), Err(ReadError::NotRecognised));
        assert_eq!(read_order_copies(&mt535, &limits), Err(ReadError::NotRecognised));
        let empty = Payload::new(PayloadFormat::Mt513, Vec::new());
        assert!(read_execution_notices(&empty, &limits).unwrap().value.is_empty());
    }
}

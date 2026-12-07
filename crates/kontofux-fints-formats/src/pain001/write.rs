//! The elements of a pain.001 document ([DK 2.2.1]): the payment
//! information and its credit transfer transactions, below the group
//! header the pain writers share.

use super::model::{CreditTransfer, Initiation};
use crate::charset::CharacterSet;
use crate::diag::WriteError;
use crate::iso20022::Schema;
use crate::pain::xml::Writer;
use crate::pain::{self, GroupHeader, NOT_PROVIDED, Spelling, WriteOptions, rules};
use crate::types::Date;

/// The requested execution date of a transfer that is not scheduled:
/// "In das Mussfeld RequestedExecutionDate <ReqdExctnDt> ist der 1999-01-01
/// einzustellen" ([Messages C.10.2.1]).
const AS_SOON_AS_POSSIBLE: &str = "1999-01-01";

/// What the document is written with.
struct Context {
    spelling: Spelling,
    /// Whether `ReqdExctnDt` is a choice with `Dt` (version 09) or a plain
    /// date (version 03).
    dated_choice: bool,
    characters: CharacterSet,
}

/// Writes `initiation` in `schema`: the XML and its `CtrlSum` in cents;
/// nothing is produced if any value is refused.
pub(super) fn document(
    initiation: &Initiation,
    schema: Schema,
    options: WriteOptions,
) -> Result<(Vec<u8>, i64), WriteError> {
    let characters = options.characters;
    let amounts = initiation
        .transfers()
        .iter()
        .map(|transfer| rules::amount(transfer.amount()))
        .collect::<Result<Vec<i64>, WriteError>>()?;
    let total_cents = rules::total(&amounts)?;
    let context = Context { spelling: Spelling::of(schema), dated_choice: schema.version() >= 8, characters };
    let header = GroupHeader {
        message_id: initiation.message_id(),
        created: initiation.created(),
        count: amounts.len(),
        total_cents,
        initiating_party: initiation.debtor().name(),
    };
    let mut writer = Writer::for_schema(schema, options);
    writer.element("CstmrCdtTrfInitn", |writer| {
        header.write(writer, characters)?;
        payment_information(writer, initiation, &amounts, total_cents, &context)
    })?;
    Ok((writer.finish(), total_cents))
}

/// `PmtInf`: the one block FinTS allows ([Messages C.10.3]).
fn payment_information(
    writer: &mut Writer,
    initiation: &Initiation,
    amounts: &[i64],
    total_cents: i64,
    context: &Context,
) -> Result<(), WriteError> {
    writer.element("PmtInf", |writer| {
        writer.leaf("PmtInfId", initiation.message_id());
        writer.leaf("PmtMtd", "TRF");
        if let Some(batch) = initiation.batch_booking() {
            writer.leaf("BtchBookg", if batch { "true" } else { "false" });
        }
        writer.leaf("NbOfTxs", &amounts.len().to_string());
        writer.leaf("CtrlSum", &pain::xml::format_cents(total_cents));
        payment_type(writer, initiation)?;
        execution_date(writer, initiation.execution_date(), context)?;
        let debtor = initiation.debtor();
        pain::party(writer, "Dbtr", debtor.name(), context.characters)?;
        pain::account(writer, "DbtrAcct", debtor.iban())?;
        pain::agent(writer, "DbtrAgt", debtor.bic(), true, context.spelling)?;
        if let Some(name) = initiation.ultimate_debtor() {
            pain::party(writer, "UltmtDbtr", name, context.characters)?;
        }
        writer.leaf("ChrgBr", "SLEV");
        for (transfer, cents) in initiation.transfers().iter().zip(amounts) {
            self::transfer(writer, transfer, *cents, context)?;
        }
        Ok(())
    })
}

/// `PmtTpInf`: the service level `SEPA`, the local instrument `INST` of an
/// instant transfer ([DK 2.2.4.1]; it must not be used otherwise, [DK
/// 2.2.1.5]), the category purpose.
fn payment_type(writer: &mut Writer, initiation: &Initiation) -> Result<(), WriteError> {
    writer.element("PmtTpInf", |writer| {
        writer.element("SvcLvl", |writer| {
            writer.leaf("Cd", "SEPA");
            Ok(())
        })?;
        if initiation.is_instant() {
            writer.element("LclInstrm", |writer| {
                writer.leaf("Cd", "INST");
                Ok(())
            })?;
        }
        match initiation.category_purpose() {
            Some(code) => pain::code(writer, "CtgyPurp", "CtgyPurp", code),
            None => Ok(()),
        }
    })
}

/// `ReqdExctnDt`: the requested date, or 1999-01-01 for as soon as
/// possible.
fn execution_date(writer: &mut Writer, date: Option<Date>, context: &Context) -> Result<(), WriteError> {
    let date = date.map_or_else(|| AS_SOON_AS_POSSIBLE.to_owned(), |date| date.to_string());
    if context.dated_choice {
        writer.element("ReqdExctnDt", |writer| {
            writer.leaf("Dt", &date);
            Ok(())
        })
    } else {
        writer.leaf("ReqdExctnDt", &date);
        Ok(())
    }
}

/// `CdtTrfTxInf`: one transfer.
fn transfer(writer: &mut Writer, transfer: &CreditTransfer, cents: i64, context: &Context) -> Result<(), WriteError> {
    let end_to_end_id = transfer.end_to_end_id().unwrap_or(NOT_PROVIDED);
    rules::identification("EndToEndId", end_to_end_id)?;
    writer.element("CdtTrfTxInf", |writer| {
        writer.element("PmtId", |writer| {
            writer.leaf("EndToEndId", end_to_end_id);
            Ok(())
        })?;
        writer.element("Amt", |writer| {
            writer.euro("InstdAmt", cents);
            Ok(())
        })?;
        let creditor = transfer.creditor();
        pain::agent(writer, "CdtrAgt", creditor.bic(), false, context.spelling)?;
        pain::party(writer, "Cdtr", creditor.name(), context.characters)?;
        pain::account(writer, "CdtrAcct", creditor.iban())?;
        if let Some(name) = transfer.ultimate_creditor() {
            pain::party(writer, "UltmtCdtr", name, context.characters)?;
        }
        if let Some(code) = transfer.purpose_code() {
            pain::code(writer, "Purp", "Purp", code)?;
        }
        pain::remittance(writer, transfer.remittance(), context.characters)
    })
}

//! The elements of a pain.008 document ([DK 2.2.2]): the payment
//! information with the creditor and the scheme, and its direct debit
//! transactions with their mandates, below the group header the pain
//! writers share.

use super::address;
use super::mandate::{Amendment, CreditorId, Mandate, OriginalDebtorAccount};
use super::model::{DirectDebit, Initiation};
use crate::charset::CharacterSet;
use crate::diag::WriteError;
use crate::iso20022::Schema;
use crate::pain::xml::Writer;
use crate::pain::{self, GroupHeader, NOT_PROVIDED, Spelling, WriteOptions, rules};

/// "Same Mandate New Debtor Account": the debtor's account moved to
/// another bank ([DK 2.2.2.8] `OrgnlDbtrAcct/Id/Othr/Id`).
const SMNDA: &str = "SMNDA";

/// What the document is written with.
struct Context {
    spelling: Spelling,
    /// Whether a postal address is structured (version 08) or written as
    /// lines (version 02).
    structured_address: bool,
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
        .debits()
        .iter()
        .map(|debit| rules::amount(debit.amount()))
        .collect::<Result<Vec<i64>, WriteError>>()?;
    let total_cents = rules::total(&amounts)?;
    let context = Context { spelling: Spelling::of(schema), structured_address: schema.version() >= 8, characters };
    let header = GroupHeader {
        message_id: initiation.message_id(),
        created: initiation.created(),
        count: amounts.len(),
        total_cents,
        initiating_party: initiation.creditor().name(),
    };
    let mut writer = Writer::for_schema(schema, options);
    writer.element("CstmrDrctDbtInitn", |writer| {
        header.write(writer, characters)?;
        payment_information(writer, initiation, &amounts, total_cents, &context)
    })?;
    Ok((writer.finish(), total_cents))
}

/// `PmtInf`: the one block FinTS allows ([Messages C.10.3.2.2.1]), with
/// both counts and the control sum ([DK 2.2.2.5]).
fn payment_information(
    writer: &mut Writer,
    initiation: &Initiation,
    amounts: &[i64],
    total_cents: i64,
    context: &Context,
) -> Result<(), WriteError> {
    writer.element("PmtInf", |writer| {
        writer.leaf("PmtInfId", initiation.message_id());
        writer.leaf("PmtMtd", "DD");
        if let Some(batch) = initiation.batch_booking() {
            writer.leaf("BtchBookg", if batch { "true" } else { "false" });
        }
        writer.leaf("NbOfTxs", &amounts.len().to_string());
        writer.leaf("CtrlSum", &pain::xml::format_cents(total_cents));
        payment_type(writer, initiation)?;
        writer.leaf("ReqdColltnDt", &initiation.collection_date().to_string());
        creditor(writer, initiation, context)?;
        for (debit, cents) in initiation.debits().iter().zip(amounts) {
            transaction(writer, debit, *cents, context)?;
        }
        Ok(())
    })
}

/// `PmtTpInf`: the service level `SEPA`, the local instrument `CORE` or
/// `B2B`, the sequence type and the category purpose ([DK 2.2.2.5]).
fn payment_type(writer: &mut Writer, initiation: &Initiation) -> Result<(), WriteError> {
    writer.element("PmtTpInf", |writer| {
        writer.element("SvcLvl", |writer| {
            writer.leaf("Cd", "SEPA");
            Ok(())
        })?;
        writer.element("LclInstrm", |writer| {
            writer.leaf("Cd", initiation.instrument().code());
            Ok(())
        })?;
        writer.leaf("SeqTp", initiation.sequence().code());
        match initiation.category_purpose() {
            Some(code) => pain::code(writer, "CtgyPurp", "CtgyPurp", code),
            None => Ok(()),
        }
    })
}

/// The creditor on the payment information level ([DK 2.2.2.5]): name,
/// account, agent (BIC or `NOTPROVIDED`), the ultimate creditor, the
/// charge bearer `SLEV` and the creditor identifier.
fn creditor(writer: &mut Writer, initiation: &Initiation, context: &Context) -> Result<(), WriteError> {
    let creditor = initiation.creditor();
    pain::party(writer, "Cdtr", creditor.name(), context.characters)?;
    pain::account(writer, "CdtrAcct", creditor.iban())?;
    pain::agent(writer, "CdtrAgt", creditor.bic(), true, context.spelling)?;
    if let Some(name) = initiation.ultimate_creditor() {
        pain::party(writer, "UltmtCdtr", name, context.characters)?;
    }
    writer.leaf("ChrgBr", "SLEV");
    scheme_id(writer, "CdtrSchmeId", None, Some(initiation.creditor_id()), context.characters)
}

/// A creditor scheme identification: the name where given, and the
/// identifier as a private identification of the scheme `SEPA`
/// (`<Id><PrvtId><Othr><Id>…</Id><SchmeNm><Prtry>SEPA</Prtry>…`, [DK
/// 2.2.2.5] `CdtrSchmeId`, [DK 2.2.2.8] `OrgnlCdtrSchmeId`).
fn scheme_id(
    writer: &mut Writer,
    element: &'static str,
    name: Option<&str>,
    id: Option<&CreditorId>,
    characters: CharacterSet,
) -> Result<(), WriteError> {
    if let Some(name) = name {
        rules::text("Nm", name, rules::NAME, characters)?;
    }
    writer.element(element, |writer| {
        if let Some(name) = name {
            writer.leaf("Nm", name);
        }
        match id {
            Some(id) => private_id(writer, id),
            None => Ok(()),
        }
    })
}

/// `<Id><PrvtId><Othr>` with the creditor identifier and the scheme name
/// `SEPA`.
fn private_id(writer: &mut Writer, id: &CreditorId) -> Result<(), WriteError> {
    writer.element("Id", |writer| {
        writer.element("PrvtId", |writer| {
            writer.element("Othr", |writer| {
                writer.leaf("Id", id.as_str());
                writer.element("SchmeNm", |writer| {
                    writer.leaf("Prtry", "SEPA");
                    Ok(())
                })
            })
        })
    })
}

/// `DrctDbtTxInf`: one debit ([DK 2.2.2.6]).
fn transaction(writer: &mut Writer, debit: &DirectDebit, cents: i64, context: &Context) -> Result<(), WriteError> {
    let end_to_end_id = debit.end_to_end_id().unwrap_or(NOT_PROVIDED);
    rules::identification("EndToEndId", end_to_end_id)?;
    writer.element("DrctDbtTxInf", |writer| {
        writer.element("PmtId", |writer| {
            writer.leaf("EndToEndId", end_to_end_id);
            Ok(())
        })?;
        writer.euro("InstdAmt", cents);
        mandate(writer, debit.mandate(), context)?;
        let debtor = debit.debtor();
        pain::agent(writer, "DbtrAgt", debtor.bic(), true, context.spelling)?;
        self::debtor(writer, debit, context)?;
        pain::account(writer, "DbtrAcct", debtor.iban())?;
        if let Some(name) = debit.ultimate_debtor() {
            pain::party(writer, "UltmtDbtr", name, context.characters)?;
        }
        if let Some(code) = debit.purpose_code() {
            pain::code(writer, "Purp", "Purp", code)?;
        }
        pain::remittance(writer, debit.remittance(), context.characters)
    })
}

/// `Dbtr`: the name and, where given, the postal address, which a debtor
/// whose bank is outside the EU/EEA must have ([DK 2.2.2.6]
/// `Dbtr/PstlAdr`).
fn debtor(writer: &mut Writer, debit: &DirectDebit, context: &Context) -> Result<(), WriteError> {
    let debtor = debit.debtor();
    rules::text("Nm", debtor.name(), rules::NAME, context.characters)?;
    let address = debit.debtor_address();
    if address.is_none() && address::required_for(debtor.iban()) {
        return Err(WriteError::Missing { field: "PstlAdr" });
    }
    writer.element("Dbtr", |writer| {
        writer.leaf("Nm", debtor.name());
        match address {
            Some(address) => address.write(writer, context.structured_address, context.characters),
            None => Ok(()),
        }
    })
}

/// `DrctDbtTx/MndtRltdInf`: the mandate's identification and date of
/// signature, and what changed in an amended one ([DK 2.2.2.7]).
fn mandate(writer: &mut Writer, mandate: &Mandate, context: &Context) -> Result<(), WriteError> {
    rules::identification("MndtId", mandate.id())?;
    writer.element("DrctDbtTx", |writer| {
        writer.element("MndtRltdInf", |writer| {
            writer.leaf("MndtId", mandate.id());
            writer.leaf("DtOfSgntr", &mandate.signed().to_string());
            match mandate.amendment() {
                Some(amendment) => {
                    writer.leaf("AmdmntInd", "true");
                    amendment_details(writer, amendment, context)
                }
                None => Ok(()),
            }
        })
    })
}

/// `AmdmntInfDtls` ([DK 2.2.2.8]): "Mandatory if AmendmentIndicator =
/// True" ([DK 2.2.2.7]), so an amendment that names no change is refused.
fn amendment_details(writer: &mut Writer, amendment: &Amendment, context: &Context) -> Result<(), WriteError> {
    let creditor = (amendment.original_creditor_name(), amendment.original_creditor_id());
    let account = amendment.original_debtor_account();
    let mandate_id = amendment.original_mandate_id();
    if mandate_id.is_none() && creditor == (None, None) && account.is_none() {
        return Err(WriteError::Missing { field: "AmdmntInfDtls" });
    }
    if let Some(id) = mandate_id {
        rules::identification("OrgnlMndtId", id)?;
    }
    writer.element("AmdmntInfDtls", |writer| {
        if let Some(id) = mandate_id {
            writer.leaf("OrgnlMndtId", id);
        }
        if creditor != (None, None) {
            scheme_id(writer, "OrgnlCdtrSchmeId", creditor.0, creditor.1, context.characters)?;
        }
        match account {
            Some(account) => original_debtor_account(writer, account),
            None => Ok(()),
        }
    })
}

/// `OrgnlDbtrAcct`: the old IBAN at the same bank, or `SMNDA` for an
/// account at another bank ([DK 2.2.2.8]).
fn original_debtor_account(writer: &mut Writer, account: &OriginalDebtorAccount) -> Result<(), WriteError> {
    match account {
        OriginalDebtorAccount::SameBank(iban) => pain::account(writer, "OrgnlDbtrAcct", iban),
        OriginalDebtorAccount::OtherBank => writer.element("OrgnlDbtrAcct", |writer| {
            writer.element("Id", |writer| {
                writer.element("Othr", |writer| {
                    writer.leaf("Id", SMNDA);
                    Ok(())
                })
            })
        }),
    }
}

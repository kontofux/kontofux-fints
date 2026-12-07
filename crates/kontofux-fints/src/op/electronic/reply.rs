//! What [`ElectronicStatements`](super::ElectronicStatements) reads: the
//! statements of `HIEKP` [Messages C.2.5], `HIEKA` [Messages C.2.1.1.3] and
//! `HIECA` [Messages C.2.3.1.2.1], each with what acknowledges it where the
//! bank requires that [Messages C.9.4].

use super::{ElectronicStatement, StatementReceipt};
use crate::dialog::plan::AnswerCx;
use crate::error::Error;
use crate::payload::{Payload, PayloadFormat};
use crate::types::{Bic, DocumentId, Iban};
use crate::v3::segment::business::electronic::camt::{HiecaV1, HiecasV1};
use crate::v3::segment::business::electronic::pdf::{HiekpV1, HiekpV2, HiekpsV1, HiekpsV2};
use crate::v3::segment::business::electronic::statement::{
    HiekaV3, HiekaV4, HiekaV5, HiekaV6, HiekasV3, HiekasV4, HiekasV5, HiekasV6, StatementText,
};
use crate::v3::segment::business::electronic::{ReportPeriod, StatementFormatCode};
use crate::v3::segment::element::{An, Bytes, Num};

/// Every statement of the answer, in the bank's order. An answer without a
/// statement ("keine neuen Kontoauszüge", 3010) is an empty list.
pub(super) fn statements(answer: &mut AnswerCx<'_, '_>) -> Result<Vec<ElectronicStatement>, Error> {
    let mut statements = Vec::new();
    let required = receipts_required::<HiekpsV1>(answer, |hiekps| hiekps.parameters.receipt_required);
    for hiekp in answer.responses::<HiekpV1>()? {
        // [Messages C.2.5.1] version 1 carries the PDF base64 encoded,
        // "entgegen der Festlegung im Data Dictionary".
        let document = Payload::new(PayloadFormat::Pdf, decode_base64(hiekp.booked, answer)?);
        statements.push(Statement::new(document, None).receipt(hiekp.receipt_code, required).finish(answer));
    }
    let parameters = answer.parameters::<HiekpsV2>().map(|hiekps| hiekps.parameters);
    let (required, base64) =
        parameters.map_or((false, false), |parameters| (parameters.receipt_required, parameters.base64));
    for hiekp in answer.responses::<HiekpV2>()? {
        statements.push(pdf_v2(hiekp, required, base64, answer)?);
    }
    hieka(answer, &mut statements)?;
    let required = receipts_required::<HiecasV1>(answer, |hiecas| hiecas.parameters.receipt_required);
    for hieca in answer.responses::<HiecaV1>()? {
        statements.push(camt(hieca, required, answer));
    }
    Ok(statements)
}

/// "Quittierung benötigt" in the parameter segment `P`.
fn receipts_required<P: crate::v3::segment::Segment>(answer: &AnswerCx<'_, '_>, required: fn(P) -> bool) -> bool {
    answer.parameters::<P>().is_some_and(required)
}

/// A PDF sent base64 encoded, decoded; a document that is not base64 is an
/// answer that cannot be read [Messages C.2.5].
fn decode_base64(booked: Bytes, answer: &AnswerCx<'_, '_>) -> Result<Vec<u8>, Error> {
    let encoded = booked.into_bytes();
    // The decoded document is shorter than its encoding: the bound only
    // keeps the decoder's contract.
    crate::base64::decode(&encoded, encoded.len()).map_err(|_| answer.malformed("booked"))
}

/// `HIEKP` 2 [Messages C.2.5.2]: base64 encoded where `HIEKPS` 2 says so.
fn pdf_v2(
    hiekp: HiekpV2,
    required: bool,
    base64: bool,
    answer: &AnswerCx<'_, '_>,
) -> Result<ElectronicStatement, Error> {
    let bytes = match base64 {
        true => decode_base64(hiekp.booked, answer)?,
        false => hiekp.booked.into_bytes(),
    };
    let mut statement = Statement::new(Payload::new(PayloadFormat::Pdf, bytes), Some(&hiekp.period));
    statement.inner.created = hiekp.created;
    statement.numbered(hiekp.number, hiekp.year);
    statement.account(hiekp.iban, hiekp.bic, [hiekp.name, hiekp.name2, hiekp.name_suffix]);
    statement.inner.file_name = hiekp.file_name.map(|name| name.as_str().to_owned());
    Ok(statement.receipt(hiekp.receipt_code, required).finish(answer))
}

/// The payload format of an `HIEKA` statement: MT940, a printable
/// document (PDF), or ISO 8583, for which there is no name.
fn eka_format(format: StatementFormatCode) -> PayloadFormat {
    match format {
        StatementFormatCode::Mt940 => PayloadFormat::Mt940,
        StatementFormatCode::Printable => PayloadFormat::Pdf,
        StatementFormatCode::Iso8583 | StatementFormatCode::Other(_) => PayloadFormat::Other,
    }
}

/// The statements of `HIEKA` 3 to 6, with the receipts their parameter
/// segment of the same version requires.
fn hieka(answer: &mut AnswerCx<'_, '_>, statements: &mut Vec<ElectronicStatement>) -> Result<(), Error> {
    macro_rules! read {
        ($response:ty, $parameters:ty $(, |$hieka:ident, $statement:ident| $extra:block)?) => {{
            let required = receipts_required::<$parameters>(answer, |hiekas| hiekas.parameters.receipt_required);
            for hieka in answer.responses::<$response>()? {
                let format = eka_format(hieka.format);
                let mut statement = Statement::new(Payload::new(format.clone(), Vec::new()), Some(&hieka.period));
                // What only some versions have, read before the rest is moved.
                $({
                    let ($hieka, $statement) = (&hieka, &mut statement);
                    $extra
                })?
                statement.inner.document = Payload::new(format, hieka.booked.into_bytes());
                statement.texts(hieka.closing_info, hieka.terms, hieka.advertisement);
                statement.account(hieka.iban, hieka.bic, [hieka.name, hieka.name2, hieka.name_suffix]);
                statements.push(statement.receipt(hieka.receipt_code, required).finish(answer));
            }
        }};
    }
    read!(HiekaV3, HiekasV3);
    read!(HiekaV4, HiekasV4);
    read!(HiekaV5, HiekasV5, |hieka, statement| {
        statement.inner.created = hieka.created;
        statement.numbered(hieka.number, hieka.year);
    });
    read!(HiekaV6, HiekasV6, |hieka, statement| {
        statement.inner.created = hieka.created;
        statement.numbered(hieka.number, hieka.year);
        statement.inner.document_id =
            hieka.document_id.as_ref().map(|id| DocumentId::from_wire(id.as_str().to_owned()));
    });
    Ok(())
}

/// `HIECA` 1 [Messages C.2.3.1.2.1]: a camt.053 document of the named
/// schema.
fn camt(hieca: HiecaV1, required: bool, answer: &AnswerCx<'_, '_>) -> ElectronicStatement {
    let document = Payload::new(PayloadFormat::Sepa(hieca.descriptor), hieca.booked.into_bytes());
    let mut statement = Statement::new(document, Some(&hieca.period));
    statement.inner.created = hieca.created;
    statement.numbered(hieca.number, hieca.year);
    statement.texts(hieca.closing_info, hieca.terms, hieca.advertisement);
    statement.account(hieca.iban, hieca.bic, [hieca.name, hieca.name2, hieca.name_suffix]);
    statement.receipt(hieca.receipt_code, required).finish(answer)
}

/// An [`ElectronicStatement`] while it is read, with the receipt code to
/// tie to the answer.
struct Statement {
    inner: ElectronicStatement,
    receipt: Option<Option<Vec<u8>>>,
}

impl Statement {
    fn new(document: Payload, period: Option<&ReportPeriod>) -> Self {
        let inner = ElectronicStatement {
            document,
            period: period.map(|period| (period.start, period.end)),
            created: None,
            number: None,
            year: None,
            document_id: None,
            iban: None,
            bic: None,
            names: Vec::new(),
            file_name: None,
            closing_info: None,
            terms: None,
            advertisement: None,
            receipt: None,
        };
        Self { inner, receipt: None }
    }

    fn numbered(&mut self, number: Option<Num<5>>, year: Option<Num<4>>) {
        self.inner.number = number.and_then(|number| u32::try_from(number.get()).ok());
        self.inner.year = year.and_then(|year| u16::try_from(year.get()).ok());
    }

    fn account(&mut self, iban: Option<Iban>, bic: Option<Bic>, names: [Option<An<35>>; 3]) {
        self.inner.iban = iban;
        self.inner.bic = bic;
        self.inner.names = names.into_iter().flatten().map(|name| name.as_str().to_owned()).collect();
    }

    fn texts(&mut self, closing: Option<StatementText>, terms: Option<StatementText>, ads: Option<StatementText>) {
        let text = |text: Option<StatementText>| text.map(|text| text.as_str().to_owned());
        self.inner.closing_info = text(closing);
        self.inner.terms = text(terms);
        self.inner.advertisement = text(ads);
    }

    /// A receipt where the bank requires one ("Quittierung benötigt") or
    /// sent a "Quittungscode" with the statement [Messages C.9.4].
    #[must_use]
    fn receipt(mut self, code: Option<Bytes>, required: bool) -> Self {
        let code = code.map(Bytes::into_bytes);
        if required || code.is_some() {
            self.receipt = Some(code);
        }
        self
    }

    /// The statement, its receipt tied to the answer that delivered it.
    fn finish(self, answer: &AnswerCx<'_, '_>) -> ElectronicStatement {
        let mut statement = self.inner;
        let (dialog, message) = answer.answer_position();
        statement.receipt = self.receipt.map(|code| StatementReceipt { code, dialog: dialog.clone(), message });
        statement
    }
}

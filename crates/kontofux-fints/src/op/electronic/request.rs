//! What [`ElectronicStatements`] sends: `HKEKP` [Messages C.2.5], `HKEKA`
//! [Messages C.2.1.1.3] or `HKECA` [Messages C.2.3.1.2.1], in the version
//! the bank offers, with the selection its parameters allow.

use super::{DocumentFormat, ElectronicStatements, Selection};
use crate::dialog::plan::{Plan, PlanCx};
use crate::error::{Error, NotOffered};
use crate::op::address::{kti, ktv, national};
use crate::op::statement::common_formats;
use crate::types::{SegmentId, SepaDescriptor};
use crate::v3::segment::business::camt::CamtMessages;
use crate::v3::segment::business::electronic::camt::{HiecasV1, Hkeca, HkecaV1};
use crate::v3::segment::business::electronic::pdf::{HiekpsV1, HiekpsV2, Hkekp, HkekpV1, HkekpV2};
use crate::v3::segment::business::electronic::receipt::HiqtgsV1;
use crate::v3::segment::business::electronic::statement::{
    HiekasV3, HiekasV4, HiekasV5, HiekasV6, Hkeka, HkekaV3, HkekaV4, HkekaV5, HkekaV6,
};
use crate::v3::segment::business::electronic::{
    DocumentId, StatementFormatCode, StatementNumber, StatementParameters, StatementYear,
};
use crate::v3::segment::element::{An, Num};
use crate::v3::segment::{EncodeError, Segment};

/// The plan of `request`: one segment for the one account, without
/// "Maximale Anzahl Einträge" (the bank cuts the answer where it wants
/// [Formals B.6.3]) and with the touchdown point of the page before.
pub(super) fn plan(request: &ElectronicStatements, cx: &PlanCx<'_>) -> Result<Plan, Error> {
    match &request.format {
        DocumentFormat::Pdf => match cx.version::<Hkekp>() {
            Ok(version) => pdf(request, version, cx),
            // [Messages C.2.1.1.3] Kontoauszugsformat 3, "Druckaufbereitetes
            // Dateiformat (z.B. PDF)", where the bank has no HKEKP.
            Err(error) => eka(request, StatementFormatCode::Printable, cx).map_err(|_| error),
        },
        DocumentFormat::Mt940 => eka(request, StatementFormatCode::Mt940, cx),
        DocumentFormat::Camt(schemas) => eca(request, schemas, cx),
    }
}

/// The selection as elements: number and year, or the document id.
struct Selected {
    number: Option<StatementNumber>,
    year: Option<StatementYear>,
    document_id: Option<DocumentId>,
}

/// The selection of `request` for `segment`: a number only where the bank
/// allows it ("Kontoauszugsnummer erlaubt"), a document id only where the
/// segment has one [Messages C.2.1.1.3.6].
fn selected(
    request: &ElectronicStatements,
    segment: SegmentId,
    number_allowed: bool,
    document_id_allowed: bool,
) -> Result<Selected, Error> {
    let not_allowed = |what| Error::NotOffered(NotOffered::NotAllowed { segment, what });
    let invalid = |field| Error::Invalid(EncodeError::Invalid { field });
    match &request.selection {
        Selection::New => Ok(Selected { number: None, year: None, document_id: None }),
        Selection::Number { .. } if !number_allowed => Err(not_allowed("a statement number")),
        Selection::Number { number, year } => Ok(Selected {
            number: Some(Num::new(u64::from(*number)).map_err(|_| invalid("number"))?),
            year: year.map(|year| Num::new(u64::from(year)).map_err(|_| invalid("year"))).transpose()?,
            document_id: None,
        }),
        Selection::Document(_) if !document_id_allowed => Err(not_allowed("a document id")),
        Selection::Document(id) => {
            let id = An::new(id.as_str()).map_err(|_| invalid("document_id"))?;
            Ok(Selected { number: None, year: None, document_id: Some(id) })
        }
    }
}

/// `HKEKP` 1 or 2 [Messages C.2.5.1, C.2.5.2].
fn pdf(request: &ElectronicStatements, version: u16, cx: &PlanCx<'_>) -> Result<Plan, Error> {
    cx.permitted(&request.account, HkekpV2::ID)?;
    let number_allowed = match version {
        1 => cx.parameters::<HiekpsV1>().is_some_and(|hiekps| hiekps.parameters.number_allowed),
        _ => cx.parameters::<HiekpsV2>().is_some_and(|hiekps| hiekps.parameters.number_allowed),
    };
    let Selected { number, year, .. } = selected(request, HkekpV2::ID, number_allowed, false)?;
    let (account, touchdown) = (kti(&request.account, cx)?, request.touchdown.clone());
    let plan = Plan::new(HkekpV2::ID);
    Ok(match version {
        1 => plan.segment(HkekpV1 { account, number, year, max_entries: None, touchdown }),
        _ => plan.segment(HkekpV2 { account, number, year, max_entries: None, touchdown }),
    })
}

/// "Maximale Anzahl Einträge" of `HKEKA` where the bank wants receipts
/// ("Quittierung benötigt") and allows the limit ("Eingabe Anzahl Einträge
/// erlaubt"): as many statements as one message can acknowledge ("Maximale
/// Anzahl Aufträge" of `HIQTGS`). The receipts must follow
/// the answer at once [Messages C.9.4], so more statements than one
/// `HKQTG` message holds could not all be acknowledged.
fn receipts_per_message(parameters: Option<&StatementParameters>, cx: &PlanCx<'_>) -> Option<Num<4>> {
    parameters.filter(|parameters| parameters.receipt_required && parameters.max_entries_allowed)?;
    let max = cx.parameters::<HiqtgsV1>()?.max_orders.get();
    Num::new(max).ok().filter(|_| max > 0)
}

/// The parameters of `HKEKA` in `version` ("Parameter Kontoauszug").
fn eka_parameters(version: u16, cx: &PlanCx<'_>) -> Option<StatementParameters> {
    match version {
        3 => cx.parameters::<HiekasV3>().map(|hiekas| hiekas.parameters),
        4 => cx.parameters::<HiekasV4>().map(|hiekas| hiekas.parameters),
        5 => cx.parameters::<HiekasV5>().map(|hiekas| hiekas.parameters),
        _ => cx.parameters::<HiekasV6>().map(|hiekas| hiekas.parameters),
    }
}

/// `HKEKA` 3 to 6 in `format`, which the bank must list ("Unterstützte
/// Kontoauszugsformate") [Messages C.2.1.1.3]: `ktv` in version 3, `kti`
/// from version 4 on, the document id in version 6 only.
fn eka(request: &ElectronicStatements, format: StatementFormatCode, cx: &PlanCx<'_>) -> Result<Plan, Error> {
    let version = cx.version::<Hkeka>()?;
    cx.permitted(&request.account, HkekaV6::ID)?;
    let parameters = eka_parameters(version, cx);
    if !parameters.as_ref().is_some_and(|parameters| parameters.formats.contains(&format)) {
        let what = "the statement format";
        return Err(Error::NotOffered(NotOffered::NotAllowed { segment: HkekaV6::ID, what }));
    }
    let max_entries = receipts_per_message(parameters.as_ref(), cx);
    let number_allowed = parameters.is_some_and(|parameters| parameters.number_allowed);
    let Selected { number, year, document_id } = selected(request, HkekaV6::ID, number_allowed, version >= 6)?;
    let (format, touchdown) = (Some(format), request.touchdown.clone());
    let plan = Plan::new(HkekaV6::ID);
    Ok(match version {
        3 => {
            let account = ktv(&national(&request.account, cx))?;
            plan.segment(HkekaV3 { account, format, number, year, max_entries, touchdown })
        }
        4 => {
            plan.segment(HkekaV4 { account: kti(&request.account, cx)?, format, number, year, max_entries, touchdown })
        }
        5 => {
            plan.segment(HkekaV5 { account: kti(&request.account, cx)?, format, number, year, max_entries, touchdown })
        }
        _ => plan.segment(HkekaV6 {
            account: kti(&request.account, cx)?,
            format,
            number,
            year,
            max_entries,
            touchdown,
            document_id,
        }),
    })
}

/// `HKECA` 1 naming the camt.053 schemas of `schemas` that the bank lists
/// [Messages C.2.3.1.2.1].
fn eca(request: &ElectronicStatements, schemas: &[SepaDescriptor], cx: &PlanCx<'_>) -> Result<Plan, Error> {
    cx.version::<Hkeca>()?;
    cx.permitted(&request.account, HkecaV1::ID)?;
    let parameters = cx.parameters::<HiecasV1>().map(|hiecas| hiecas.parameters);
    let offered = parameters.as_ref().map(|parameters| parameters.formats.as_slice()).unwrap_or_default();
    let formats = common_formats(schemas, offered);
    if formats.is_empty() {
        let what = "none of the camt versions the application reads";
        return Err(Error::NotOffered(NotOffered::NotAllowed { segment: HkecaV1::ID, what }));
    }
    let number_allowed = parameters.is_some_and(|parameters| parameters.number_allowed);
    let Selected { number, year, .. } = selected(request, HkecaV1::ID, number_allowed, false)?;
    Ok(Plan::new(HkecaV1::ID).segment(HkecaV1 {
        account: kti(&request.account, cx)?,
        formats: CamtMessages(formats),
        number,
        year,
        max_entries: None,
        touchdown: request.touchdown.clone(),
    }))
}

//! The dialog's own segments as the engine writes them: identification
//! and processing preparation (Formals C.3.1), synchronisation (C.8.1) and
//! `HKTAN` (PINTAN B.5.1).

use super::handle::DialogContext;
use super::plan::Part;
use crate::error::{Error, NotOffered, SetupRequired};
use crate::setup::Setup;
use crate::state::AccessState;
use crate::types::{BankCode, CustomerId, Date, DialogId, Language, SegmentId, SystemId, TanMediumName, TanMethodId};
use crate::v3::segment::admin::{SyncMode, SystemStatus};
use crate::v3::segment::element::{An, Country, Num, Token};
use crate::v3::segment::group::Kik;
use crate::v3::segment::pintan::TanProcess;
use crate::v3::segment::{EncodeError, Family, HkidnV2, HksynV3, Hktan, HktanV6, HktanV7, HkvvbV3, Segment};

/// The dialog id of the first message of a dialog (Formals G "Dialog-ID").
const NEW_DIALOG: &str = "0";
/// The customer id of an anonymous dialog (Formals C.5.1).
pub(crate) const ANONYMOUS_CUSTOMER: &str = "9999999999";
/// The `HKTAN` version of an anonymous dialog when no parameter data are
/// known: the first that signals the ability for strong authentication
/// (PINTAN B.4.3.1).
pub(crate) const SCA_BASELINE: u16 = 6;
/// The FinTS filler for a TAN medium name the bank ignores: the dialog that
/// lists the TAN media (PINTAN B.4.3.1.3, A "FinTS-Füllwert").
const MEDIUM_FILLER: &str = "noref";

/// The synchronisation request for a new system id (Formals C.8.1.2).
pub(crate) fn hksyn() -> HksynV3 {
    HksynV3 { mode: SyncMode::NewSystemId }
}

/// `HKIDN`, the segment that the authentication of a dialog initialisation
/// refers to (PINTAN B.4.3.3 Schritt 1a).
pub(crate) const HKIDN: SegmentId = HkidnV2::ID;
/// The segment of strong customer authentication (PINTAN B.5.1).
pub(crate) const HKTAN: SegmentId = SegmentId::from_static("HKTAN");

pub(crate) fn new_dialog() -> Result<DialogId, Error> {
    DialogId::new(NEW_DIALOG).map_err(|_| invalid("dialog id"))
}

/// `HKIDN` (Formals C.3.1.2): system id `0` while there is none.
pub(crate) fn hkidn(
    bank: &BankCode,
    customer: CustomerId,
    system_id: Option<SystemId>,
    status: SystemStatus,
) -> Result<HkidnV2, Error> {
    let system_id = match system_id {
        Some(system_id) => system_id,
        None => SystemId::new("0").map_err(|_| invalid("system_id"))?,
    };
    Ok(HkidnV2 { bank: kik(bank)?, customer, system_id, system_status: status })
}

/// `HKVVB` (Formals C.3.1.3): the parameter data versions the client holds,
/// or 0 where fresh ones are due, the language and
/// the product. An anonymous dialog announces no UPD.
pub(crate) fn hkvvb(setup: &Setup, state: &AccessState, today: Date, authenticated: bool) -> Result<HkvvbV3, Error> {
    let language = match setup.language() {
        Language::BankDefault => state.bank().and_then(|bank| bank.language()).unwrap_or_default(),
        chosen => chosen,
    };
    let (bpd_version, upd_version) = state.announced_versions(today, setup.max_parameter_age_days(), authenticated);
    Ok(HkvvbV3 {
        bpd_version: Num::new(u64::from(bpd_version)).map_err(|_| invalid("bpd_version"))?,
        upd_version: Num::new(u64::from(upd_version)).map_err(|_| invalid("upd_version"))?,
        language,
        product: setup.product().id().clone(),
        product_version: An::new(setup.product().version()).map_err(|_| invalid("product_version"))?,
    })
}

pub(crate) fn kik(bank: &BankCode) -> Result<Kik, Error> {
    let country = Country::new(bank.country()).map_err(|_| invalid("bank"))?;
    Ok(Kik { country, code: Some(An::new(bank.code()).map_err(|_| invalid("bank"))?) })
}

/// The `HKTAN` version for `method`: the version of the newest `HITANS`
/// that describes it (PINTAN B.5) and that a cap on `HKTAN` allows
/// ([`crate::compat::Quirk::CapSegmentVersion`]), else the
/// best one offered.
pub(crate) fn hktan_version(state: &AccessState, method: TanMethodId, context: &DialogContext) -> u16 {
    let bank = state.bank();
    let cap = context.profile.version_cap(HKTAN).unwrap_or(u16::MAX);
    let described = bank.and_then(|bank| bank.method_up_to(method, cap)).map(|method| method.version);
    let best = || bank.and_then(|bank| bank.catalog().best::<Hktan>(&context.profile));
    described.or_else(best).unwrap_or(SCA_BASELINE)
}

/// The TAN medium `HKTAN` process 4 names: the chosen one where the method
/// requires one ("Bezeichnung des TAN-Mediums erforderlich" = 2), the filler
/// where none can be chosen yet.
pub(crate) fn medium(state: &AccessState, method: TanMethodId, filler: bool) -> Result<Option<TanMediumName>, Error> {
    let required = state.bank().and_then(|bank| bank.method(method)).is_some_and(|method| method.medium_required);
    if !required {
        return Ok(None);
    }
    match (state.selected_tan_medium(), filler) {
        (Some(medium), _) => Ok(Some(medium.clone())),
        (None, true) => TanMediumName::new(MEDIUM_FILLER).map(Some).map_err(|_| invalid("medium")),
        (None, false) => Err(Error::Setup(SetupRequired::TanMedium)),
    }
}

/// `HKTAN` process 4: the authentication refers to `segment` (PINTAN B.5.1).
pub(crate) fn hktan(
    version: u16,
    process: TanProcess,
    segment: Option<SegmentId>,
    reference: Option<&str>,
    medium: Option<TanMediumName>,
) -> Result<Box<dyn Part>, Error> {
    let order_reference = reference.map(Token::new).transpose().map_err(|_| invalid("order_reference"))?;
    let more_tans = matches!(process, TanProcess::One | TanProcess::Two | TanProcess::Status).then_some(false);
    // The two versions carry the same fields here (PINTAN B.5.1 a, B.5.2 a).
    macro_rules! hktan {
        ($segment:ident) => {
            Box::new($segment {
                process,
                segment,
                account: None,
                order_hash: None,
                order_reference,
                more_tans,
                cancel: None,
                sms_account: None,
                challenge_class: None,
                challenge_parameters: None,
                medium,
                hhd_uc: None,
            }) as Box<dyn Part>
        };
    }
    match version {
        7 => Ok(hktan!(HktanV7)),
        6 => Ok(hktan!(HktanV6)),
        _ => Err(Error::NotOffered(NotOffered::Transaction { segment: <Hktan as Family>::ID })),
    }
}

/// `HKTAN` process 2 or S with the order reference (PINTAN B.5.1).
pub(crate) fn hktan_answer(version: u16, process: TanProcess, reference: Option<&str>) -> Result<Box<dyn Part>, Error> {
    hktan(version, process, None, reference, None)
}

pub(crate) fn invalid(field: &'static str) -> Error {
    Error::Invalid(EncodeError::Invalid { field })
}

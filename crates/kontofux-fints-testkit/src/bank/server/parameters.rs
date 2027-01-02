//! The mock bank's parameter data: what it offers everyone (BPD, Formals D;
//! PINTAN B.8) and what it allows the user (UPD, Formals E), built from the
//! scenario. The parameters of single business transactions come from
//! their handlers ([`super::super::handlers`]).

use kontofux_fints::state::AccountLimitKind;
use kontofux_fints::types::{BankCode, CustomerId, Language, SegmentId, TanMethodId, UserId};
use kontofux_fints::v3::segment::element::{An, Country, Num};
use kontofux_fints::v3::segment::group::{Kik, Ktv};
use kontofux_fints::v3::segment::parameters::{
    AccountLimit, AllowedTransaction, CommunicationParameters, CommunicationService, Filter, LimitKind, SecurityClass,
    SupportedLanguages, SupportedSecurityMethod, SupportedVersions, UpdUsage,
};
use kontofux_fints::v3::segment::pintan::{
    AccountRequirement, HipinsV1, HitansV7, InitMode, MultiTanTiming, OrderHashMethod, PinTanParameters,
    PinTanTransaction, ProcessVariant, Requirement, TanFormat, TwoStepMethodV7, TwoStepParametersV7,
};
use kontofux_fints::v3::segment::security::SecurityMethodCode;
use kontofux_fints::v3::segment::{EncodeError, HibpaV3, HikomV4, HishvV3, HiupaV4, HiupdV6};

use super::super::account::MockLimit;
use super::super::handlers::{self, common};
use super::super::scenario::Scenario;
use super::super::securities;
use super::super::tan::{MockTanMethod, TanFlow};
use super::super::transaction::Transaction;
use super::reply::{Deferred, deferred};
use super::vop;
use kontofux_fints::v3::segment::Segment;
use kontofux_fints::v3::segment::business::vop::{
    CheckParameters, HivoosV1, HivpasV1, HivppsV1, HkvpaV1, HkvppV1, OptOutParameters, ReportDelivery, ReportFormats,
};

/// The version of the mock bank's parameter data.
pub(crate) const BPD_VERSION: u16 = 1;
/// The version of the user parameter data the mock bank sends.
pub(crate) const UPD_VERSION: u16 = 1;

fn invalid(field: &'static str) -> impl Fn(kontofux_fints::types::InvalidValue) -> EncodeError {
    move |_| EncodeError::Invalid { field }
}

fn num<const N: usize>(value: u64, field: &'static str) -> Result<Num<N>, EncodeError> {
    Num::new(value).map_err(invalid(field))
}

fn an<const N: usize>(value: &str, field: &'static str) -> Result<An<N>, EncodeError> {
    An::new(value).map_err(invalid(field))
}

/// The security methods of `HISHV` (Formals D.4): PIN/TAN 1 and 2, and
/// RAH-10 for a scenario with key files ([`Scenario::rah`]).
fn security_methods(scenario: &Scenario) -> Result<Vec<SupportedSecurityMethod>, EncodeError> {
    let mut methods = vec![SupportedSecurityMethod {
        method: SecurityMethodCode::Pin,
        versions: vec![num(1, "versions")?, num(2, "versions")?],
    }];
    if scenario.rah.is_some() {
        methods.push(SupportedSecurityMethod { method: SecurityMethodCode::Rah, versions: vec![num(10, "versions")?] });
    }
    Ok(methods)
}

/// The bank's `kik`.
pub(crate) fn kik(bank: &BankCode) -> Result<Kik, EncodeError> {
    Ok(Kik { country: Country::new(bank.country()).map_err(invalid("bank"))?, code: Some(an(bank.code(), "bank")?) })
}

/// The BPD segments, each referring to `reference` (the customer's `HKVVB`).
pub(crate) fn bank_parameters(scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
    let bank = kik(&scenario.bank)?;
    let at = Some(reference);
    let mut segments = vec![
        deferred(
            HibpaV3 {
                bpd_version: num(u64::from(BPD_VERSION), "bpd_version")?,
                bank: bank.clone(),
                bank_name: an(&scenario.bank_name, "bank_name")?,
                max_transaction_kinds: num(99, "max_transaction_kinds")?,
                languages: SupportedLanguages(vec![Language::German]),
                versions: SupportedVersions(vec![num(300, "versions")?]),
                max_message_size: scenario
                    .max_message_kib
                    .map(|kib| num(u64::from(kib), "max_message_size"))
                    .transpose()?,
                min_timeout: None,
                max_timeout: None,
            },
            at,
        ),
        deferred(hikom(bank)?, at),
        deferred(HishvV3 { mixing_allowed: false, methods: security_methods(scenario)? }, at),
        deferred(hipins(scenario)?, at),
    ];
    if scenario.strong_authentication {
        segments.push(deferred(hitans(scenario)?, at));
    }
    for handler in handlers::offered(scenario) {
        segments.extend(handler.parameters(scenario, reference)?);
    }
    segments.extend(payee_parameters(scenario, reference)?);
    Ok(segments)
}

fn hikom(bank: Kik) -> Result<HikomV4, EncodeError> {
    Ok(HikomV4 {
        bank,
        default_language: Language::German,
        parameters: vec![CommunicationParameters {
            service: CommunicationService::Https,
            address: an("https://bank.example.invalid/fints", "address")?,
            address_suffix: None,
            filter: Some(Filter::Base64),
            filter_version: None,
        }],
    })
}

/// `HIPINS` (PINTAN B.8.1): the transactions over PIN/TAN and whether each
/// needs a TAN.
fn hipins(scenario: &Scenario) -> Result<HipinsV1, EncodeError> {
    let mut transactions = vec![
        PinTanTransaction { segment: SegmentId::from_static("HKTAN"), tan_required: false },
        PinTanTransaction { segment: SegmentId::from_static("HKSYN"), tan_required: false },
    ];
    for transaction in &scenario.offered {
        transactions.push(PinTanTransaction {
            segment: transaction.segment(),
            tan_required: scenario.tan_required(*transaction),
        });
    }
    for segment in payee_pin_tan_segments(scenario) {
        transactions.push(PinTanTransaction { segment, tan_required: false });
    }
    Ok(HipinsV1 {
        max_orders: num(1, "max_orders")?,
        min_signatures: num(1, "min_signatures")?,
        security_class: SecurityClass::None,
        parameters: PinTanParameters {
            min_pin_len: scenario.pin_length.0.map(|min| num(u64::from(min), "min_pin_len")).transpose()?,
            max_pin_len: scenario.pin_length.1.map(|max| num(u64::from(max), "max_pin_len")).transpose()?,
            max_tan_len: Some(num(6, "max_tan_len")?),
            user_id_text: Some(an("Benutzerkennung", "user_id_text")?),
            customer_id_text: None,
            transactions,
        },
    })
}

/// `HITANS` 7 with every method of the scenario (PINTAN B.5.2 c).
fn hitans(scenario: &Scenario) -> Result<HitansV7, EncodeError> {
    Ok(HitansV7 {
        max_orders: num(1, "max_orders")?,
        min_signatures: num(1, "min_signatures")?,
        security_class: SecurityClass::Authentication,
        parameters: TwoStepParametersV7 {
            one_step_allowed: true,
            multiple_orders: false,
            order_hash: OrderHashMethod::None,
            methods: scenario
                .tan_methods
                .iter()
                .map(|known| method(known, scenario.continue_across_dialogs))
                .collect::<Result<_, _>>()?,
        },
    })
}

/// One method of `HITANS` 7; `across`: "TAN Zeit- und Dialogbezug" 2,
/// the steps of an order may happen in different dialogs (PINTAN B.1, D).
fn method(method: &MockTanMethod, across: bool) -> Result<TwoStepMethodV7, EncodeError> {
    let decoupled = match &method.flow {
        TanFlow::Decoupled(plan) => Some(plan),
        TanFlow::TwoStep => None,
    };
    let seconds = |duration: std::time::Duration| num(duration.as_secs().min(999), "wait");
    let class = &method.class;
    let default_class = decoupled.map(|_| "Decoupled");
    Ok(TwoStepMethodV7 {
        function: method.id,
        process: ProcessVariant::Two,
        technical_id: an(class.technical_id.as_deref().unwrap_or(default_class.unwrap_or("TAN")), "technical_id")?,
        dk_method: class.dk_method.as_deref().or(default_class).map(|dk| an(dk, "dk_method")).transpose()?,
        dk_version: class.dk_version.as_deref().map(|version| an(version, "dk_version")).transpose()?,
        name: an(&method.name, "name")?,
        max_tan_len: decoupled.is_none().then(|| num(6, "max_tan_len")).transpose()?,
        tan_format: decoupled.is_none().then_some(TanFormat::Numeric),
        return_text: an("TAN", "return_text")?,
        max_return_len: num(2048, "max_return_len")?,
        multi_tan: false,
        multi_tan_timing: if across { MultiTanTiming::Asynchronous } else { MultiTanTiming::Synchronous },
        cancel_allowed: false,
        sms_account: Requirement::NotAllowed,
        ordering_account: AccountRequirement::NotAllowed,
        challenge_class_required: false,
        challenge_structured: class.structured,
        init_mode: InitMode::Cleartext,
        medium_name: if method.medium_required { Requirement::Required } else { Requirement::NotAllowed },
        hhd_uc_required: false,
        active_media: method.medium_required.then(|| num(1, "active_media")).transpose()?,
        max_polls: decoupled.and_then(|plan| plan.max_polls).map(|max| num(u64::from(max), "max_polls")).transpose()?,
        first_wait: decoupled.map(|plan| seconds(plan.wait)).transpose()?,
        next_wait: decoupled.map(|plan| seconds(plan.wait)).transpose()?,
        manual_confirmation: decoupled.map(|_| true),
        automatic_polling: decoupled.map(|plan| plan.automatic_polling),
    })
}

/// The methods allowed for the user: parameters of return code 3920.
pub(crate) fn allowed_methods(scenario: &Scenario) -> Vec<String> {
    scenario.tan_methods.iter().map(|method| method.id.get().to_string()).collect()
}

/// Whether `method` is one the scenario allows, or the one-step function.
pub(crate) fn knows_method(scenario: &Scenario, method: TanMethodId) -> bool {
    method == TanMethodId::ONE_STEP || scenario.tan_methods.iter().any(|known| known.id == method)
}

/// The UPD segments, each referring to `reference` (the customer's `HKVVB`).
pub(crate) fn user_parameters(scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
    let customer = CustomerId::new(scenario.user.as_str()).map_err(invalid("customer"))?;
    let at = Some(reference);
    let mut segments = vec![deferred(
        HiupaV4 {
            user: UserId::new(scenario.user.as_str()).map_err(invalid("user"))?,
            upd_version: num(u64::from(UPD_VERSION), "upd_version")?,
            usage: if scenario.upd_lists_all { UpdUsage::ListedOnly } else { UpdUsage::Unknown },
            user_name: None,
            extension: None,
        },
        at,
    )];
    for account in &scenario.accounts {
        let iban = account.iban.as_str();
        let number = iban.get(iban.len().saturating_sub(10)..).unwrap_or(iban);
        let depot = securities::is_depot(scenario, &account.iban);
        let allowed = scenario
            .offered
            .iter()
            .filter(|transaction| !account.forbidden.contains(transaction) && transaction.is_securities() == depot)
            .filter(|transaction| !(scenario.user_permissions_apart && transaction.is_of_the_user()));
        let transactions = allowed
            .map(|transaction| {
                let limit = account.transaction_limits.iter().find(|(limited, _)| limited == transaction);
                allowed_transaction(transaction.segment(), limit.map(|(_, limit)| *limit))
            })
            .chain([allowed_transaction(SegmentId::from_static("HKTAN"), None)])
            .collect::<Result<_, _>>()?;
        let hiupd = HiupdV6 {
            account: Some(Ktv { number: an(number, "number")?, subaccount: None, bank: kik(&scenario.bank)? }),
            iban: if depot { None } else { Some(an(iban, "iban")?) },
            customer: customer.clone(),
            account_kind: Some(num(securities::account_kind(depot), "account_kind")?),
            currency: Some(account.currency),
            holder: an(&account.holder, "holder")?,
            holder_2: None,
            product_name: account.product_name.as_deref().map(|name| an(name, "product_name")).transpose()?,
            limit: account.limit.map(account_limit).transpose()?,
            transactions,
            extension: None,
        };
        segments.push(deferred(hiupd, at));
    }
    if scenario.user_permissions_apart {
        let transactions = scenario
            .offered
            .iter()
            .filter(|transaction| transaction.is_of_the_user())
            .map(|transaction| allowed_transaction(transaction.segment(), None))
            .collect::<Result<_, _>>()?;
        let hiupd = HiupdV6 {
            account: None,
            iban: None,
            customer: customer.clone(),
            account_kind: None,
            currency: None,
            holder: an(crate::fixtures::HOLDER, "holder")?,
            holder_2: None,
            product_name: None,
            limit: None,
            transactions,
            extension: None,
        };
        segments.push(deferred(hiupd, at));
    }
    Ok(segments)
}

fn allowed_transaction(segment: SegmentId, limit: Option<MockLimit>) -> Result<AllowedTransaction, EncodeError> {
    let limit = limit.map(account_limit).transpose()?;
    Ok(AllowedTransaction {
        segment,
        signatures: num(1, "signatures")?,
        limit_kind: limit.as_ref().map(|limit| limit.kind),
        limit_amount: limit.as_ref().and_then(|limit| limit.amount),
        limit_days: limit.and_then(|limit| limit.days),
    })
}

/// A limit as the user parameter data write it [Formals G "Kontolimit"]:
/// an amount, or for a limit over days their number.
fn account_limit(limit: MockLimit) -> Result<AccountLimit, EncodeError> {
    let (kind, amount) = match limit {
        MockLimit::Days(days) => {
            let days = Some(num(u64::from(days), "limit_days")?);
            return Ok(AccountLimit { kind: LimitKind::Days, amount: None, days });
        }
        MockLimit::Amount(kind, amount) => (kind, amount),
    };
    let kind = match kind {
        AccountLimitKind::Day => LimitKind::Day,
        AccountLimitKind::Week => LimitKind::Week,
        AccountLimitKind::Month => LimitKind::Month,
        _ => LimitKind::Order,
    };
    Ok(AccountLimit { kind, amount: Some(common::btg(&amount)?), days: None })
}

/// The parameters of the check, the confirmation and the opt-out, and
/// whether `HIPINS` lists them: offered only by a bank with a check.
pub(crate) fn payee_parameters(scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
    if scenario.payee.is_none() {
        return Ok(Vec::new());
    }
    let head = common::head()?;
    let orders: Vec<SegmentId> = scenario
        .offered
        .iter()
        .filter(|transaction| payee_checked(scenario, **transaction))
        .map(|transaction| transaction.segment())
        .collect();
    let batches = [Transaction::BatchTransfer, Transaction::InstantBatchTransfer].map(Transaction::segment);
    let hivpps = HivppsV1 {
        max_orders: head.max_orders,
        min_signatures: head.min_signatures,
        security_class: head.security_class,
        parameters: CheckParameters {
            max_transactions: num(u64::from(scenario.max_checked_transactions), "max_transactions")?,
            structured_notice: scenario.payee_notice_structured,
            delivery: match scenario.payee_report_stepwise {
                true => ReportDelivery::Stepwise,
                false => ReportDelivery::Complete,
            },
            single_order_batches: true,
            max_entries_allowed: false,
            report_formats: ReportFormats(vec![vop::descriptor(vop::PAIN_002)?]),
            orders: orders.clone(),
        },
    };
    let head = common::head()?;
    let hivpas = HivpasV1 {
        max_orders: head.max_orders,
        min_signatures: head.min_signatures,
        security_class: head.security_class,
    };
    let head = common::head()?;
    let hivoos = HivoosV1 {
        max_orders: head.max_orders,
        min_signatures: head.min_signatures,
        security_class: head.security_class,
        parameters: OptOutParameters {
            structured_notice: scenario.payee_notice_structured,
            orders: orders.into_iter().filter(|order| batches.contains(order)).collect(),
        },
    };
    let at = Some(reference);
    Ok(vec![deferred(hivpps, at), deferred(hivpas, at), deferred(hivoos, at)])
}

/// Whether the scenario lists `transaction` in `HIVPPS`.
fn payee_checked(scenario: &Scenario, transaction: Transaction) -> bool {
    transaction.is_credit_transfer()
        || (scenario.internal_payee_checked && transaction == Transaction::InternalTransfer)
        || payee_checked_debit(scenario, transaction)
}

/// Whether `transaction` submits direct debits that the scenario lists in
/// `HIVPPS` ([`Scenario::debit_payee_check`]).
fn payee_checked_debit(scenario: &Scenario, transaction: Transaction) -> bool {
    let submissions = [
        Transaction::DirectDebit,
        Transaction::B2bDirectDebit,
        Transaction::BatchDirectDebit,
        Transaction::B2bBatchDirectDebit,
    ];
    scenario.debits.payee_checked && submissions.contains(&transaction)
}

/// The check and the confirmation need no TAN [VOP C.10.7.1.1, C.10.7.1.2].
pub(crate) fn payee_pin_tan_segments(scenario: &Scenario) -> Vec<SegmentId> {
    match scenario.payee {
        Some(_) => vec![HkvppV1::ID, HkvpaV1::ID],
        None => Vec::new(),
    }
}

//! The figures of the bank parameter data an application needs, asked in
//! banking terms instead of segment versions (docs/API.md §5.3):
//! statement formats and how long the bank keeps transactions, lead
//! times, the size of batches and the SEPA schemas of an order.
//!
//! Each answer is read from the parameters of the segment version the
//! library would send (the highest one both sides support). `None` means
//! the bank does not offer the service or its parameters do not say.

use std::ops::RangeInclusive;

use super::capabilities::{Capabilities, Service, StatementFormat};
use super::schemas::{self, SepaOrder};
use crate::compat::Profile;
use crate::types::{Amount, SepaDescriptor};
use crate::v3::segment::business::batch::{HiccmsV1, Hkccm};
use crate::v3::segment::business::camt::{HicazsV1, Hkcaz};
use crate::v3::segment::business::debit::batch::{HibmesV1, HibmesV2, HidmesV1, HidmesV2, Hkbme, Hkdme};
use crate::v3::segment::business::debit::returned::{HidsbsV1, HidswsV1, Hkdsb, Hkdsw};
use crate::v3::segment::business::instant::{HiipmsV1, HiipmsV2, Hkipm};
use crate::v3::segment::business::scheduled::{HicsesV1, Hkcse};
use crate::v3::segment::business::securities::status::HiwsosV5;
use crate::v3::segment::business::standing::{
    DeleteParameters, HicdesV1, HicdlsV1, HicdlsV2, HicdnsV1, Hkcde, Hkcdl, Hkcdn, ModifyParameters,
};
use crate::v3::segment::business::statement::{HikazsV5, HikazsV6, HikazsV7, Hkkaz};
use crate::v3::segment::business::trusted::{HipwasV2, Hkpwa};
use crate::v3::segment::business::vop::HivppsV1;
use crate::v3::segment::element::Num;
use crate::v3::segment::pintan::HipinsV1;
use crate::v3::segment::{Catalog, Family, Segment};

impl Capabilities<'_> {
    /// The SEPA schemas the bank accepts for `order`, in its spelling and
    /// order: the transaction's own list where its parameters have one
    /// (instant payments, direct debits), `HISPAS` otherwise. Write the
    /// document in one of them; the operation sends it under the bank's
    /// spelling.
    pub fn sepa_schemas(&self, order: SepaOrder) -> Vec<SepaDescriptor> {
        schemas::offered(self.state(), order)
    }

    /// The statement formats the bank offers and the library reads: MT940
    /// (`HKKAZ`) and camt.052 (`HKCAZ`).
    pub fn statement_formats(&self) -> Vec<StatementFormat> {
        let mut formats = Vec::new();
        if self.best::<Hkkaz>().is_some() {
            formats.push(StatementFormat::Mt940);
        }
        if self.best::<Hkcaz>().is_some() {
            formats.push(StatementFormat::Camt);
        }
        formats
    }

    /// The camt.052 versions the bank delivers ("Unterstützte camt-messages"
    /// of `HICAZS`), in its spelling: name the ones the application reads
    /// with [`Statement::camt_schemas`](crate::op::Statement::camt_schemas).
    pub fn camt_versions(&self) -> Vec<SepaDescriptor> {
        self.parameters::<HicazsV1>().map(|hicazs| hicazs.parameters.formats).unwrap_or_default()
    }

    /// For how many days back the bank keeps the transactions of `format`
    /// ("Speicherzeitraum" [Messages D]): an older start of a statement is
    /// answered partially or refused.
    pub fn statement_retention_days(&self, format: StatementFormat) -> Option<u16> {
        let days = match format {
            StatementFormat::Mt940 => match self.best::<Hkkaz>()? {
                5 => self.parameters::<HikazsV5>()?.parameters.retention_days,
                6 => self.parameters::<HikazsV6>()?.parameters.retention_days,
                _ => self.parameters::<HikazsV7>()?.parameters.retention_days,
            },
            StatementFormat::Camt => {
                self.best::<Hkcaz>()?;
                self.parameters::<HicazsV1>()?.parameters.retention_days
            }
        };
        u16::try_from(days.get()).ok()
    }

    /// The days an order of `service` must be given ahead of its date, and
    /// how far ahead it may be at most ("Minimale/Maximale Vorlaufzeit",
    /// calendar days [Messages D]): for
    /// [`Service::ScheduledTransfer`] (`HICSES`) and
    /// [`Service::StandingOrders`] (`HICDES`). `None` for other services:
    /// the lead times of direct debits depend on the sequence type and are
    /// the bank's to check.
    pub fn lead_days(&self, service: Service) -> Option<RangeInclusive<u16>> {
        let (min, max) = match service {
            Service::ScheduledTransfer => {
                self.best::<Hkcse>()?;
                let parameters = self.parameters::<HicsesV1>()?.parameters;
                (parameters.min_lead_days.get(), parameters.max_lead_days.get())
            }
            Service::StandingOrders => {
                self.best::<Hkcde>()?;
                let parameters = self.parameters::<HicdesV1>()?.parameters;
                (parameters.min_lead_days.get(), parameters.max_lead_days.get())
            }
            _ => return None,
        };
        Some(u16::try_from(min).ok()?..=u16::try_from(max).ok()?)
    }

    /// The most transactions one batch of `service` may hold ("Maximale
    /// Anzahl CreditTransferTransactionInformation" or
    /// "…DirectDebitTransferTransactionInformation" [Messages D]): for
    /// [`Service::BatchTransfer`], [`Service::InstantBatchTransfer`],
    /// [`Service::DirectDebitCore`] and [`Service::DirectDebitB2b`]
    /// (their batches).
    pub fn max_batch_transactions(&self, service: Service) -> Option<u32> {
        let max = match service {
            Service::BatchTransfer => {
                self.best::<Hkccm>()?;
                self.parameters::<HiccmsV1>()?.parameters.max_transactions
            }
            Service::InstantBatchTransfer => match self.best::<Hkipm>()? {
                1 => self.parameters::<HiipmsV1>()?.parameters.max_transactions,
                _ => self.parameters::<HiipmsV2>()?.parameters.max_transactions,
            },
            Service::DirectDebitCore => match self.best::<Hkdme>()? {
                1 => self.parameters::<HidmesV1>()?.parameters.max_transactions,
                _ => self.parameters::<HidmesV2>()?.parameters.max_transactions,
            },
            Service::DirectDebitB2b => match self.best::<Hkbme>()? {
                1 => self.parameters::<HibmesV1>()?.parameters.max_transactions,
                _ => self.parameters::<HibmesV2>()?.parameters.max_transactions,
            },
            _ => return None,
        };
        u32::try_from(max.get()).ok()
    }

    /// Whether a batch of `service` may ask the bank to book every payment
    /// on its own ("Einzelbuchung erlaubt" [Messages D];
    /// [`BatchTransfer::single_bookings`](crate::op::BatchTransfer::single_bookings)):
    /// for [`Service::BatchTransfer`], [`Service::DirectDebitCore`] and
    /// [`Service::DirectDebitB2b`] (their batches). `None` for other
    /// services: the parameters of an instant batch have no such field.
    pub fn single_bookings_allowed(&self, service: Service) -> Option<bool> {
        Some(match service {
            Service::BatchTransfer => {
                self.best::<Hkccm>()?;
                self.parameters::<HiccmsV1>()?.parameters.single_booking_allowed
            }
            Service::DirectDebitCore => match self.best::<Hkdme>()? {
                1 => self.parameters::<HidmesV1>()?.parameters.single_booking_allowed,
                _ => self.parameters::<HidmesV2>()?.parameters.single_booking_allowed,
            },
            Service::DirectDebitB2b => match self.best::<Hkbme>()? {
                1 => self.parameters::<HibmesV1>()?.parameters.single_booking_allowed,
                _ => self.parameters::<HibmesV2>()?.parameters.single_booking_allowed,
            },
            _ => return None,
        })
    }

    /// The most transactions a batch may hold that goes to the Verification
    /// of Payee ("Maximale Anzahl CreditTransferTransactionInformation Opt-In" of
    /// `HIVPPS` [VOP D]), which can be fewer than
    /// [`Self::max_batch_transactions`]: a larger batch has to waive the
    /// check where the bank allows that, or be split. `None` if the bank
    /// states no limit (also as 0) or offers no check.
    pub fn max_checked_transactions(&self) -> Option<u32> {
        let max = self.parameters::<HivppsV1>()?.parameters.max_transactions;
        u32::try_from(max.get()).ok().filter(|max| *max > 0)
    }

    /// How long a new PIN must and may be ("Minimale/Maximale PIN-Länge" of
    /// `HIPINS` [PINTAN B.8.1]), to show it before the user enters one. The
    /// library refuses a PIN outside these limits before anything is sent
    /// ([`ChangePin`](crate::op::ChangePin)).
    pub fn pin_length(&self) -> PinLength {
        let parameters = self.parameters::<HipinsV1>().map(|hipins| hipins.parameters);
        let length = |limit: Option<Num<2>>| limit.and_then(|limit| u16::try_from(limit.get()).ok());
        PinLength {
            min: parameters.as_ref().and_then(|parameters| length(parameters.min_pin_len)),
            max: parameters.as_ref().and_then(|parameters| length(parameters.max_pin_len)),
        }
    }

    /// What a change of a standing order may touch ("… änderbar" of
    /// `HICDNS` [Messages C.10.2.3.2]), so that a user interface can
    /// disable what the bank does not allow; `None` if the
    /// bank offers no change.
    pub fn standing_order_changes(&self) -> Option<StandingOrderChanges> {
        self.best::<Hkcdn>()?;
        Some(StandingOrderChanges::of(&self.parameters::<HicdnsV1>()?.parameters))
    }

    /// How a standing order may be deleted ("Parameter SEPA-Dauerauftrag
    /// löschen" of `HICDLS` [Messages C.10.2.3.6]); `None` if the bank
    /// offers no deletion.
    pub fn standing_order_deletion(&self) -> Option<StandingOrderDeletion> {
        let parameters = match self.best::<Hkcdl>()? {
            2 => self.parameters::<HicdlsV2>()?.parameters.common(),
            _ => self.parameters::<HicdlsV1>()?.parameters,
        };
        Some(StandingOrderDeletion::of(&parameters))
    }

    /// How the bank takes back direct debits ("Lastschriftwiderspruch"
    /// [Messages C.10.2.5.2, C.10.2.5.3]): from the parameters of the return
    /// (`HIDSWS`) and of the list of returnable debits (`HIDSBS`); `None` if
    /// the bank offers no return.
    pub fn debit_returns(&self) -> Option<DebitReturns> {
        self.best::<Hkdsw>()?;
        let returns = self.parameters::<HidswsV1>().map(|hidsws| hidsws.parameters);
        let list = self.best::<Hkdsb>().and_then(|_| self.parameters::<HidsbsV1>()).map(|hidsbs| hidsbs.parameters);
        Some(DebitReturns {
            order_data_required: returns.as_ref().is_none_or(|returns| returns.order_data_required),
            price: returns
                .and_then(|returns| returns.price)
                .map(|price| Amount { value: price.value, currency: price.currency }),
            period_allowed: list.is_some_and(|list| list.period_allowed),
            retention_days: list.map(|list| days(list.retention_days.get())).filter(|days| *days > 0),
        })
    }

    /// What a change of a trusted payee may touch ("Ändern … erlaubt" of
    /// `HIPWAS` [Messages C.11.4.2]); `None` if the bank offers no change:
    /// remove the entry and add it again.
    pub fn trusted_payee_changes(&self) -> Option<TrustedPayeeChanges> {
        match self.best::<Hkpwa>()? {
            // "Es können grundsätzlich alle Felder geändert werden."
            1 => Some(TrustedPayeeChanges { entry_name: true, name: true, account: true }),
            _ => {
                let parameters = self.parameters::<HipwasV2>()?.parameters;
                Some(TrustedPayeeChanges {
                    entry_name: parameters.entry_name_changeable,
                    name: parameters.payee_name_changeable,
                    account: parameters.account_changeable,
                })
            }
        }
    }

    /// Whether a listing of securities orders may ask for a copy of each
    /// order ("Orderauskunft gewünscht erlaubt" of `HIWSOS`,
    /// [`SecuritiesOrders::with_order_copies`](crate::op::SecuritiesOrders::with_order_copies));
    /// `false` if the bank does not say.
    pub fn securities_order_copies(&self) -> bool {
        self.parameters::<HiwsosV5>().is_some_and(|hiwsos| hiwsos.parameters.details_allowed)
    }

    fn catalog(&self) -> Option<&Catalog> {
        self.state().bank().map(|bank| bank.catalog())
    }

    /// The version of `F` the library would send, quirks aside.
    fn best<F: Family>(&self) -> Option<u16> {
        self.catalog()?.best::<F>(&Profile::default())
    }

    fn parameters<P: Segment>(&self) -> Option<P> {
        self.catalog()?.parameters::<P>().ok().flatten()
    }
}

/// What a change of a standing order may touch, from "Parameter
/// SEPA-Dauerauftrag ändern" (`HICDNS` [Messages C.10.2.3.2]). The payment
/// parts are in the pain.001 document, which the library does not read:
/// the application keeps them as allowed; the schedule parts are checked
/// before sending.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct StandingOrderChanges {
    /// "Anzahl terminierter Änderungen": pending dated changes per order;
    /// 0 none (a change applies from the next execution), 9 no limit.
    pub max_scheduled_changes: u8,
    /// "Minimale Vorlaufzeit": calendar days a change must be given before
    /// the execution it applies from.
    pub min_lead_days: u16,
    /// "Maximale Vorlaufzeit": calendar days a change may be given before
    /// the execution it applies from, at most.
    pub max_lead_days: u16,
    /// "CreditorAccount/Agent änderbar".
    pub creditor_account: bool,
    /// "Creditor änderbar".
    pub creditor: bool,
    /// "InstructedAmount änderbar".
    pub amount: bool,
    /// "RemittanceInformation änderbar".
    pub remittance: bool,
    /// "Erstes Ausführungsdatum änderbar".
    pub first_date: bool,
    /// "Zeiteinheit änderbar".
    pub unit: bool,
    /// "Turnus änderbar".
    pub rhythm: bool,
    /// "Ausführungstag änderbar".
    pub day: bool,
    /// "Letztes Ausführungsdatum änderbar".
    pub last_date: bool,
}

impl StandingOrderChanges {
    pub(crate) fn of(parameters: &ModifyParameters) -> Self {
        Self {
            max_scheduled_changes: u8::try_from(parameters.max_scheduled_changes.get()).unwrap_or(u8::MAX),
            min_lead_days: days(parameters.min_lead_days.get()),
            max_lead_days: days(parameters.max_lead_days.get()),
            creditor_account: parameters.creditor_account_changeable,
            creditor: parameters.creditor_changeable,
            amount: parameters.amount_changeable,
            remittance: parameters.remittance_changeable,
            first_date: parameters.first_date_changeable,
            unit: parameters.unit_changeable,
            rhythm: parameters.rhythm_changeable,
            day: parameters.day_changeable,
            last_date: parameters.last_date_changeable,
        }
    }

    /// Whether any part of "Dauerauftragdetails" may change.
    pub fn schedule_changeable(&self) -> bool {
        self.first_date || self.unit || self.rhythm || self.day || self.last_date
    }
}

/// How a standing order may be deleted, from "Parameter SEPA-Dauerauftrag
/// löschen" (`HICDLS` [Messages C.10.2.3.6]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct StandingOrderDeletion {
    /// "Löschung terminierbar": whether a deletion may name the execution
    /// date from which the order no longer runs; otherwise it takes effect
    /// at once.
    pub dated: bool,
    /// "Minimale Vorlaufzeit": calendar days a dated deletion must be given
    /// before its date.
    pub min_lead_days: u16,
    /// "Maximale Vorlaufzeit": calendar days a dated deletion may be given
    /// before its date, at most.
    pub max_lead_days: u16,
    /// "Senden der Auftragsdaten erforderlich": whether the deletion must
    /// carry the order as the bank listed it (its document).
    pub order_data_required: bool,
}

impl StandingOrderDeletion {
    fn of(parameters: &DeleteParameters) -> Self {
        Self {
            dated: parameters.scheduled_deletion,
            min_lead_days: days(parameters.min_lead_days.get()),
            max_lead_days: days(parameters.max_lead_days.get()),
            order_data_required: parameters.order_data_required,
        }
    }
}

/// The length of a PIN at the bank, in characters, from "Parameter
/// PIN/TAN-spezifische Informationen" (`HIPINS` [PINTAN B.8.1]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct PinLength {
    /// "Minimale PIN-Länge"; `None` if the bank does not say.
    pub min: Option<u16>,
    /// "Maximale PIN-Länge"; `None` if the bank does not say.
    pub max: Option<u16>,
}

/// What a change of a trusted payee may touch, from "Parameter Eintrag in
/// einer PSD2 Whitelist ändern" (`HIPWAS` [Messages D]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct TrustedPayeeChanges {
    /// "Ändern Name Whitelist-Eintrag erlaubt": the user's name for it.
    pub entry_name: bool,
    /// "Ändern SEPA-Name Begünstigter erlaubt".
    pub name: bool,
    /// "Ändern Kontoverbindung international Begünstigter erlaubt".
    pub account: bool,
}

/// How the bank takes back direct debits, from "Parameter
/// SEPA-Lastschriftwiderspruch" (`HIDSWS`) and "Parameter Bestand
/// SEPA-Lastschriftwiderspruch" (`HIDSBS`) [Messages D].
///
/// The parameters name no deadline: the periods of the SEPA scheme apply,
/// and the bank refuses a late return.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct DebitReturns {
    /// "Senden der Auftragsdaten erforderlich": the bank identifies a debit
    /// by its data (account, booking, amount, creditor), so that one known
    /// only from a statement can be returned; otherwise by its own id,
    /// which only its list gives. `true` where the bank does not say.
    pub order_data_required: bool,
    /// "Rückgabepreis": what the bank charges for a return, if it says so.
    pub price: Option<Amount>,
    /// "Zeitraum möglich": whether the list may be limited to a period.
    pub period_allowed: bool,
    /// "Speicherzeitraum": for how many days back the bank lists returnable
    /// debits; `None` if it has no list or does not say.
    pub retention_days: Option<u16>,
}

/// A number of days of the parameter data (`num ..4`), which always fits.
fn days(days: u64) -> u16 {
    u16::try_from(days).unwrap_or(u16::MAX)
}

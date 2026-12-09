//! The non-secret configuration of one access to a bank.
//!
//! A [`Setup`] says *who talks to which bank as which product*: bank code,
//! user, customer, the application's product registration, dialog language
//! and the library's own knobs (limits, conformance, quirks). It contains no
//! secret and no endpoint: the PIN is passed per call, and the URL belongs to
//! the transport.

use std::fmt;

use crate::compat::{Conformance, QuirkTable};
use crate::limits::Limits;
use crate::types::{BankCode, CustomerId, InvalidValue, Language, ProductId, Protocol, UserId, check_an};

mod access;

pub use self::access::AccessId;

/// The customer product, as it identifies itself in every dialog
/// initialisation (`HKVVB`, Formals C.3.1.3).
///
/// Both elements must describe the *application*, explicitly not a FinTS
/// library it uses. Since 1 August 2019 banks only serve products registered
/// with Die Deutsche Kreditwirtschaft; the registration number is the product
/// id. This library has no registration of its own and supplies no default.
///
/// The registration number is not public: the `Debug` of this type, of
/// [`Setup`] and of its builder shows it as `ProductId(<redacted>)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Product {
    id: ProductId,
    version: String,
}

impl Product {
    /// The application's registration number and its version
    /// ("Produktversion": 1 to 5 characters of ISO 8859-1).
    ///
    /// # Errors
    ///
    /// [`InvalidValue`] naming the value if it breaks the rules above.
    pub fn new(id: ProductId, version: &str) -> Result<Self, InvalidValue> {
        check_an("product version", version, 5)?;
        Ok(Self { id, version: version.to_owned() })
    }

    /// The registration number.
    pub fn id(&self) -> &ProductId {
        &self.id
    }

    /// The product version.
    pub fn version(&self) -> &str {
        &self.version
    }
}

/// The configuration of one access. Built with [`Setup::builder`].
#[derive(Debug, Clone)]
pub struct Setup {
    access: AccessId,
    customer: Option<CustomerId>,
    product: Product,
    language: Language,
    protocol: Option<Protocol>,
    limits: Limits,
    conformance: Conformance,
    quirks: QuirkTable,
    max_parameter_age_days: u16,
}

/// The default maximum age of the bank and user parameter data, in days,
/// after which the next initialisation asks for fresh ones
/// ([`SetupBuilder::max_parameter_age_days`]).
pub const DEFAULT_MAX_PARAMETER_AGE_DAYS: u16 = 7;

/// A [`Setup`] could not be built.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SetupIncomplete {
    /// No [`Product`] was given. There is no default: an unregistered or
    /// borrowed registration would get the user's access warned or blocked.
    MissingProduct,
}

impl fmt::Display for SetupIncomplete {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingProduct => f.write_str("the application's product registration is missing"),
        }
    }
}

impl std::error::Error for SetupIncomplete {}

/// Builds a [`Setup`].
#[derive(Debug, Clone)]
#[must_use]
pub struct SetupBuilder {
    bank: BankCode,
    user: UserId,
    customer: Option<CustomerId>,
    product: Option<Product>,
    language: Language,
    protocol: Option<Protocol>,
    limits: Limits,
    conformance: Conformance,
    quirks: QuirkTable,
    max_parameter_age_days: u16,
}

impl Setup {
    /// Starts a setup for `user` at `bank`.
    ///
    /// Defaults: customer id equal to the user id, the bank's default
    /// language, the highest protocol version both sides implement,
    /// [`Limits::default`], [`Conformance::Tolerant`], the built-in quirk
    /// table and parameter data refreshed after
    /// [`DEFAULT_MAX_PARAMETER_AGE_DAYS`]. The product has no default.
    pub fn builder(bank: BankCode, user: UserId) -> SetupBuilder {
        SetupBuilder {
            bank,
            user,
            customer: None,
            product: None,
            language: Language::default(),
            protocol: None,
            limits: Limits::default(),
            conformance: Conformance::default(),
            quirks: QuirkTable::builtin(),
            max_parameter_age_days: DEFAULT_MAX_PARAMETER_AGE_DAYS,
        }
    }

    /// The identity of the access: bank, user and customer. Dialogs,
    /// continuations, the state and stored records are bound to it.
    pub fn access(&self) -> &AccessId {
        &self.access
    }

    /// The bank.
    pub fn bank(&self) -> &BankCode {
        self.access.bank()
    }

    /// The user.
    pub fn user(&self) -> &UserId {
        self.access.user()
    }

    /// The customer id as it was given, if one was given. The id in effect
    /// is [`AccessId::customer`].
    pub fn customer(&self) -> Option<&CustomerId> {
        self.customer.as_ref()
    }

    /// The application's product registration.
    pub fn product(&self) -> &Product {
        &self.product
    }

    /// The dialog language to ask for.
    pub fn language(&self) -> Language {
        self.language
    }

    /// The protocol version the application pinned, if any.
    pub fn protocol(&self) -> Option<Protocol> {
        self.protocol
    }

    /// The bounds in effect.
    pub fn limits(&self) -> &Limits {
        &self.limits
    }

    /// How deviations in received data are treated.
    pub fn conformance(&self) -> Conformance {
        self.conformance
    }

    /// The compatibility rules in effect.
    pub fn quirks(&self) -> &QuirkTable {
        &self.quirks
    }

    /// After how many days the bank and user parameter data are asked for
    /// again.
    pub fn max_parameter_age_days(&self) -> u16 {
        self.max_parameter_age_days
    }
}

impl SetupBuilder {
    /// The application's product registration. Mandatory.
    pub fn product(mut self, product: Product) -> Self {
        self.product = Some(product);
        self
    }

    /// The customer id ("Kunden-ID"), where it differs from the user id.
    pub fn customer(mut self, customer: CustomerId) -> Self {
        self.customer = Some(customer);
        self
    }

    /// The dialog language. A language other than the bank's default may only
    /// be requested if the bank's parameter data lists it (Formals
    /// C.3.1.3); the engine falls back to the default otherwise.
    pub fn language(mut self, language: Language) -> Self {
        self.language = language;
        self
    }

    /// Pins the protocol version instead of negotiating the highest common one.
    pub fn protocol(mut self, protocol: Protocol) -> Self {
        self.protocol = Some(protocol);
        self
    }

    /// Replaces the bounds.
    pub fn limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// Sets how deviations in received data are treated.
    pub fn conformance(mut self, conformance: Conformance) -> Self {
        self.conformance = conformance;
        self
    }

    /// Replaces the compatibility rules, for example with the built-in table
    /// plus rules of the application.
    pub fn quirks(mut self, quirks: QuirkTable) -> Self {
        self.quirks = quirks;
        self
    }

    /// After how many days the next dialog initialisation asks for fresh
    /// bank and user parameter data (it announces version 0, Formals
    /// C.3.1.3). Banks change their parameter data without always raising
    /// the version; `0` asks in every initialisation.
    pub fn max_parameter_age_days(mut self, days: u16) -> Self {
        self.max_parameter_age_days = days;
        self
    }

    /// Finishes the setup.
    ///
    /// # Errors
    ///
    /// [`SetupIncomplete`] naming what is missing (the product registration, the address).
    pub fn build(self) -> Result<Setup, SetupIncomplete> {
        Ok(Setup {
            access: AccessId::new(self.bank, self.user, self.customer.clone()),
            customer: self.customer,
            product: self.product.ok_or(SetupIncomplete::MissingProduct)?,
            language: self.language,
            protocol: self.protocol,
            limits: self.limits,
            conformance: self.conformance,
            quirks: self.quirks,
            max_parameter_age_days: self.max_parameter_age_days,
        })
    }
}

#[cfg(test)]
mod tests;

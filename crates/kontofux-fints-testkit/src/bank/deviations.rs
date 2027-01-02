//! How the mock bank's login and parameter data deviate from the default:
//! the shapes of real banks that the core's docs/GUIDE.md ("Bank
//! specifics") describes, as builder methods of [`Scenario`].

use kontofux_fints::types::SepaDescriptor;

use super::scenario::Scenario;
#[cfg(doc)]
use super::transaction::Sca;
use super::transaction::Transaction;

impl Scenario {
    /// A bank without strong customer authentication over FinTS, as ING
    /// in 2025 (read access with the PIN alone): its BPD carry no `HITANS`
    /// and no `HKTAN` from version 6 on, and its 3920 names the scenario's
    /// methods, which no `HITANS` describes. Every dialog runs with the
    /// one-step function 999 [PINTAN B.4.3.1].
    #[must_use]
    pub fn without_strong_authentication(mut self) -> Self {
        self.strong_authentication = false;
        self
    }

    /// Whether the bank names the methods allowed for the user with return
    /// code 3920 (default: yes) [PINTAN B.8.2]. Some banks never do before
    /// a method is chosen.
    #[must_use]
    pub fn announce_tan_methods(mut self, announce: bool) -> Self {
        self.announce_methods = announce;
        self
    }

    /// A message of the bank to the user (`HIKIM`) in every answer to an
    /// authenticated initialisation [Formals C.3.2.5].
    #[must_use]
    pub fn bank_message(mut self, subject: &str, text: &str) -> Self {
        self.bank_messages.push((subject.to_owned(), text.to_owned()));
        self
    }

    /// `HIPINS` says `transaction` needs no TAN, yet the bank refuses it
    /// without `HKTAN` with 9075 (message code 9050, the dialog stays
    /// open), as Consorsbank does for reading. Combine with
    /// [`Sca::Exempt`] for the answer with `HKTAN`: 3076 and the data.
    #[must_use]
    pub fn hipins_without_tan(mut self, transaction: Transaction) -> Self {
        self.hipins_exempt.push(transaction);
        self
    }

    /// Whether the UPD say that transactions they do not list for an
    /// account are not allowed ("UPD-Verwendung" 0, default) or leave them
    /// to the bank (1) [Formals E.2].
    #[must_use]
    pub fn upd_lists_all(mut self, all: bool) -> Self {
        self.upd_lists_all = all;
        self
    }

    /// The user parameter data list the transactions that belong to the user
    /// and to no account ([`Transaction::is_of_the_user`]) in an `HIUPD` of
    /// their own without an account ("nicht kontobezogene
    /// Geschäftsvorfälle" [Formals E.3]) instead of with each account
    /// (default: no).
    #[must_use]
    pub fn user_permissions_apart(mut self, apart: bool) -> Self {
        self.user_permissions_apart = apart;
        self
    }

    /// Offers `transaction` in these segment versions instead of the newest
    /// one (default), and answers each request in its version: comdirect
    /// and ING offer `HKSAL` and `HKKAZ` in version 5 only, Deutsche Bank
    /// `HKCDB` and `HKCDL` in version 2 only.
    ///
    /// The transactions with several versions in the mock: balance (5 to
    /// 8), MT940 statements (5 to 7), depot statement (5, 6), depot
    /// transactions (4, 5), TAN media (4, 5), standing-order list and
    /// deletion and suspension (1, 2), TAN generator activation and phone activation (1,
    /// 3), TAN medium removal (1, 2), the trusted payees except for
    /// their removal (1, 2), the exemption orders' list (2 to 4): Sparkassen offer the first versions
    /// of the TAN media. A version the mock does not know is left out of
    /// the parameter data.
    #[must_use]
    pub fn segment_versions(mut self, transaction: Transaction, versions: &[u16]) -> Self {
        self.versions.retain(|(listed, _)| *listed != transaction);
        self.versions.push((transaction, versions.to_vec()));
        self
    }

    /// "Nationale Kontoverbindung erlaubt" of `HISPAS` (default: `J`)
    /// [Messages B.3.2]: with `N` a `kti` may carry IBAN and BIC only, as
    /// comdirect's parameter data say.
    #[must_use]
    pub fn national_accounts(mut self, allowed: bool) -> Self {
        self.national_accounts = allowed;
        self
    }

    /// The segment versions the bank offers for `transaction`: the
    /// scenario's choice among `known`, or the newest of `known`.
    pub(crate) fn versions_of(&self, transaction: Transaction, known: &[u16]) -> Vec<u16> {
        match self.versions.iter().find(|(listed, _)| *listed == transaction) {
            Some((_, versions)) => versions.iter().copied().filter(|version| known.contains(version)).collect(),
            None => known.iter().copied().max().into_iter().collect(),
        }
    }

    /// "Unterstützte SEPA-Datenformate" in the parameters of `transaction`
    /// itself (default: none, so `HISPAS` applies) [Messages D]: the
    /// schemas the transaction accepts instead of those of `HISPAS`, in
    /// the bank's spelling. The mock writes them for
    /// instant payments (`HIIPZS`) and internal transfers (`HICUMS`).
    #[must_use]
    pub fn transaction_formats(mut self, transaction: Transaction, formats: Vec<SepaDescriptor>) -> Self {
        self.transaction_formats.retain(|(listed, _)| *listed != transaction);
        self.transaction_formats.push((transaction, formats));
        self
    }

    /// The schemas the parameters of `transaction` list themselves.
    pub(crate) fn formats_of(&self, transaction: Transaction) -> Vec<SepaDescriptor> {
        let listed = self.transaction_formats.iter().find(|(listed, _)| *listed == transaction);
        listed.map(|(_, formats)| formats.clone()).unwrap_or_default()
    }

    /// "Maximale Nachrichtengröße" of `HIBPA` in kilobytes (default: none)
    /// [Formals D.2]: the client must not send a larger message.
    #[must_use]
    pub fn max_message_kib(mut self, kib: u16) -> Self {
        self.max_message_kib = Some(kib);
        self
    }

    /// `HICDNS` says that no part of a standing order's schedule may change
    /// ("Erstes Ausführungsdatum", "Zeiteinheit", "Turnus",
    /// "Ausführungstag", "Letztes Ausführungsdatum änderbar" `N`; default:
    /// all `J`) [Messages C.10.2.3.2].
    #[must_use]
    pub fn fixed_standing_order_schedule(mut self) -> Self {
        self.standing_order_schedule_fixed = true;
        self
    }

    /// Whether `HIVPP` carries the VoP-ID alone, without a single result
    /// or a report (default: no): Sparkassen answer a match so, with 3091
    /// and the approval already started (GiroCrab #1120, #1507).
    #[must_use]
    pub fn payee_result_omitted(mut self, omitted: bool) -> Self {
        self.payee_result_omitted = omitted;
        self
    }

    /// The length of a PIN the bank names in `HIPINS` ("Minimale PIN-Länge",
    /// "Maximale PIN-Länge"; default: 5 to 20), `None` for one it does not
    /// state [PINTAN B.8.1].
    #[must_use]
    pub fn pin_length(mut self, min: Option<u8>, max: Option<u8>) -> Self {
        self.pin_length = (min, max);
        self
    }

    /// Whether a batch of credit transfers may ask for a booking per
    /// transfer ("Einzelbuchung erlaubt" in `HICCMS`; default:
    /// yes) [Messages D].
    #[must_use]
    pub fn single_bookings(mut self, allowed: bool) -> Self {
        self.single_bookings = allowed;
        self
    }

    /// How many transactions of a batch the bank checks at most ("Maximale
    /// Anzahl CreditTransferTransactionInformation Opt-In" in `HIVPPS`, 0
    /// for no limit; default: 1000) [VOP D]. The mock bank only states it.
    #[must_use]
    pub fn max_checked_transactions(mut self, max: u32) -> Self {
        self.max_checked_transactions = max;
        self
    }
}

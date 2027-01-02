# Changelog

All notable changes to the crates of this repository are documented here.
The crates are versioned and released together. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); from the first
release on, the stable tier follows
[Semantic Versioning](https://semver.org/spec/v2.0.0.html)
(`crates/kontofux-fints/docs/API.md` §2).

## Unreleased

Nothing has been released yet. The first release will contain:

### Added

- `kontofux-fints`: a sans-IO client library for FinTS 3.0 with PIN/TAN
  (including older segment versions that banks still offer): dialogs,
  synchronisation, one-step banks, strong customer authentication (TAN,
  decoupled approval, TAN media, photoTAN containers), Verification of
  Payee, accounts, balances, statements with pages (MT940 and camt), the
  list of pending transactions some banks keep beside them (`HKVMK`,
  `PendingTransactions`), electronic statements, single, instant, scheduled and batch transfers,
  transfers to the accounts the bank keeps as recipients (`HKCUB`, `HKCUM`: `RecipientAccounts`,
  `InternalTransfer`), the return of a direct debit by its payer (`HKDSB`, `HKDSW`:
  `ReturnableDebits`, `ReturnDirectDebit`), the user's trusted payees ("PSD2 Whitelist", `HKPWB`,
  `HKPWE`, `HKPWA`, `HKPWL`: `TrustedPayees`, `AddTrustedPayee`, `ChangeTrustedPayee`,
  `RemoveTrustedPayee`), the user's exemption orders ("Freistellungsaufträge", `HKFRD`, `HKFRA`,
  `HKFRN`, `HKFRL`: `ExemptionOrders`, `CreateExemptionOrder`, `ChangeExemptionOrder`,
  `DeleteExemptionOrder`),
  standing orders, direct debits, securities (holdings, transactions,
  orders), PIN and TAN-medium management; what the bank offers and which
  business transactions need a TAN (`Capabilities::service`, also for a lock of the access and
  lifting it, `Service::AccessLock` and `Service::PinUnlock`;
  `Capabilities::segment_tan_need`); the length of a PIN, whether a batch may ask for single
  bookings and how many payments of one the bank checks (`Capabilities::pin_length`,
  `single_bookings_allowed`, `max_checked_transactions`); the limits the user parameter data
  state (`Account::limit`, `Account::transaction_limit`); async and
  blocking drivers;
  persisted state with a write-ahead record of orders; redacted wire traces
  and `Debug` output that never show PINs, TANs, personal identifiers or the
  application's registration number.
  RAH-10 key media behind the unstable feature `unstable-rah`.
- `kontofux-fints-banking`: the stable application API in banking terms.
  Pending transactions reach the application also where the bank names them
  only in a list of its own: `transactions_with_pending` asks for it where
  the statement named none, never with a TAN and never at the cost of the
  transactions; where a pending document of the statement names none and the
  bank does not give the list, that "none" stands.
  `Transactions::pending_is_complete` says whether they are all,
  `Transactions::pending_list` why not, and `pending_transactions` asks for
  the list alone.
  Standing orders, scheduled transfers and the status of an instant payment
  can be read without the user: `standing_orders_without_tan`,
  `scheduled_transfers_without_tan` and `instant_status_without_tan` never
  return a challenge, and a bank that wants a TAN for the request is
  `NotOffered::AuthenticationRequired` (`without_tan` on `StandingOrders`,
  `ScheduledTransfers` and `InstantStatus` in the protocol library). An order
  the bank lists in a segment version the library does not know is a gap of
  the list (`Gap::EntriesLeftOut`), never "none".
  Transfers between the user's own accounts at a bank ("SEPA-Übertrag",
  often without a TAN): `recipient_accounts` lists the accounts the bank
  accepts, `prepare_internal_transfer` prepares a transfer to one of them,
  and `submit` sends it only if the bank listed the account in the same
  dialog; `Service::InternalTransfer` says whether the bank offers it and
  whether it needs a TAN.
  Returning a direct debit ("Lastschriftwiderspruch"): `returnable_debits`
  lists what the bank takes back, `prepare_debit_return` prepares the return
  of one, also of a debit known from a statement where the bank allows it;
  `Capabilities::debit_returns` says what the bank needs and charges.
  Trusted payees, whom the bank may pay without a TAN: `trusted_payees`
  lists them, `prepare_add_trusted_payee`, `prepare_change_trusted_payee`
  and `prepare_remove_trusted_payee` change the list. It belongs to the
  user: `UserParameters::permission` and `Capabilities::service` count what
  the user parameter data permit without naming an account.
  Exemption orders for investment income: `exemption_orders` lists them with
  their periods and what was used, `prepare_exemption_order`,
  `prepare_change_exemption_order` and `prepare_delete_exemption_order`
  submit, change and delete one. A joint order needs the partner's agreement,
  stated by the user.
  `unlock_pin` lifts a lock of the PIN where the bank offers it.
  `Period::through` asks for transactions up to a named day that may lie in
  the future, for a second question at banks that send nothing dated later
  than today for an open end; whether they then do is not known. All other
  periods are asked for as before.
- `kontofux-fints-formats`: MT940/MT942, camt.052/053/054, pain.001,
  pain.002 and pain.008, and the securities messages MT 502, 513, 515, 535
  and 536; the SEPA character sets with the purpose conversion. The
  statement model gives all the formats say about a transaction: exchange
  rates, charges and interest one by one, dates of the payment, card and
  terminal (the number masked), structured remittance information,
  references of every kind, addresses and bank names, the ultimate parties
  of both sides, the bank's words for a return; of a statement its period,
  creation time, totals, interest conditions and credit lines; and what
  could not be read, as the bank sent it (`Unreadable::content`,
  `TransactionDetails::other_fields`). A payment status report (pain.002)
  says how many transactions it is about and how many have which status
  (`StatusReport::original_transaction_count`, `original_control_sum`,
  `transactions_per_status`, and the same of each block); a number that
  cannot be read, is repeated or contradicts another one is reported and
  makes `has_doubtful_numbers` true.
- `kontofux-fints-types`: the shared value types.
- `kontofux-fints-http`: a blocking HTTPS transport (rustls with the
  platform's verifier and trust store).
- `kontofux-fints-store-fs`: a reference file store.
- `kontofux-fints-banks`: a bank directory with the banks of the FinTS
  institute list of Die Deutsche Kreditwirtschaft (derived data, not under
  the project's licence; the crate is not published on crates.io), and a
  synthetic sample (`Directory::sample`) for examples and tests.
- `tools/kontofux-fints-banks-import`: the maintainers' tool that derives
  the directory's data from the institute list.
- `kontofux-fints-keys` (unstable tier): RAH-10 key files.
- `kontofux-fints-testkit` (unstable tier): mock bank, scripted transport,
  memory store, contracts for transports and stores. The mock bank's report
  on the payees of a batch names every payment with its reference, account
  and result (`Scenario::payee_result_for`, `payee_report_stepwise`).
  It can keep transactions dated later for a request that names such an end
  (`MockStatement::pending_through`).
- Fuzz targets for every reader of bank data and of stored state.

### Changed

For those who built from an earlier commit; nothing of the API was removed.

- A result of the Verification of Payee that comes while the check still
  goes on is `PayeeCheck::interim` beside `PayeeStatus::Pending`; it was
  dropped. Challenges stored before are read as before.
- After a PIN change or a PIN lock whose outcome is open, nothing more is
  sent with the PIN that signed it: no dialog end, and no second try of the
  TAN or the status request in a new dialog. The old PIN counted as a wrong
  one where the bank had executed the change. The same after a confirmed
  lock, also through `lock_pin`, and after the cancelled approval of either.
  A change or lock the bank certainly refused ends its dialog as before.
  The TAN for lifting a lock is not tried again in a new dialog either: it
  would open with the locked PIN. Nor is the dialog ended where lifting the
  lock is in doubt or cancelled.
- A PIN change or a PIN lock the bank answers with nothing but 9800 "Dialog
  abgebrochen" is `Error::InDoubt` and stays in the record; it was
  `DialogGone` or `Rejected`, "not executed", although the bank may have
  executed it before it ended the dialog. Try the new PIN first, once.

- camt: the side of a payment with the statement's own IBAN is no longer
  the counterparty where the bank names no other side:
  `TransactionDetails::counterparty` is absent, the side named is
  `own_party`. Where the bank names only the side that should be the
  account's own, and with another IBAN, it is the counterparty (unless it
  has the holder's name).
- camt: a valid IBAN in `Othr/Id` is read as an IBAN instead of an account
  number, also that of the statement's account, whose side of a payment is
  then known. A bank as a party (`Agt`) has its name. A party may consist
  of a bank code, a bank's name or an address only, where it was absent.
- camt: the charges of version 02 (`Chrgs/Amt`) are read.
  `TransactionDetails::charges` is absent where some records are charged
  and others paid back and the bank gives no total; they were added up.
- camt: an amount or a rate that cannot be read is reported also in
  `AmtDtls` and `Chrgs`.
- camt: an entry of the pending part of a statement answer ("Nicht
  gebuchte camt-Umsätze") without a status, or with one the reader does not
  know, is pending; it was information only, and an application that shows
  booked and pending transactions did not show it. `INFO` and `FUTR` stay
  what they are, and the diagnostics still name the deviation. In both
  parts the status an entry gets no longer depends on how many diagnostics
  are kept.
- camt: a status given as the bank's own term (`Sts/Prtry`) is read, also in
  documents read directly (`camt::read`): one of the codes `BOOK`, `PDNG`,
  `INFO` and `FUTR` as that code, any other as an unknown status instead of
  a missing one. An entry with an unknown one is information in the booked
  part of an answer and in a camt.053, where it was booked.
- MT940, MT942 and the securities messages: documents joined without the
  line end between them (`-:20:`) are messages of their own; the second one
  was read as a part of the first, with its account and currency.
- MT940: `IBAN+` and `BIC+` fill a missing IBAN and BIC also beside an old
  account number and bank code. Text without a keyword behind a valid IBAN,
  BIC or purpose code (`PURP+`) is remittance text instead of a part of the
  value, which it made invalid; every other value reads as before. `OAMT+`
  and `COAM+` of a return, `DEBT+` and the account owner's own reference
  party are read, and the lines of `:61:` after the second.
- MT940: several `:86:` of one entry count as one text for
  `Limits::max_text_len`.
- Both: the text of an IBAN that is not valid is kept as
  `Party::account_number`, that of an MT940 `?30` that is neither a BIC nor
  a bank code as `Party::bank_code`; both are still reported.

### Known limitations

- The library has not yet been used with a real bank; the behaviour of
  real banks is built in from the reports of other implementations only
  (`crates/kontofux-fints/docs/GUIDE.md`, "Bank specifics").
- RAH-10 is not ready for production use.
- The bank directory's data is as of the list it was derived from
  (`Directory::info`); banks change their addresses several times a year.

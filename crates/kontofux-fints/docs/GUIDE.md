# Developer guide

Worked examples for the `kontofux-fints` crate family, task by task. Every piece of code on this page is
taken from an example that is compiled with the crates; the file is named above each one. The
reasons behind the design are in [ARCHITECTURE.md](ARCHITECTURE.md).

**Status.** The crates are implemented (not released yet; the root README has the status). Every
example runs its whole flow offline against the mock bank of `kontofux-fints-testkit`, which stands
in for the bank behind the HTTPS transport; `examples/support` holds the other stand-ins for what an
application supplies (a user interface that answers at once, a store and, in the core's examples,
a sketch of the payload formats crate). CI runs every example. The same flows are tested in
`tests/api`.

## The crates

| You want | Use | Level |
|---|---|---|
| accounts, balances, transactions, transfers in banking terms | `kontofux-fints-banking` | "transfer this amount to this IBAN" |
| full control over operations, paging and documents | `kontofux-fints` (`blocking` or `client`) | "execute `Statement`, join the pages, parse them" |
| to read or write statements and payment documents, with or without FinTS | `kontofux-fints-formats` | MT940, camt, pain |
| to find a bank's FinTS address from a Bankleitzahl, BIC or name | `kontofux-fints-banks` | lookup only |
| the HTTPS transport to the bank | `kontofux-fints-http` | `HttpsTransport::new(&url)?`; or your own transport |
| the driver to store its state in files | `kontofux-fints-store-fs` | optional; or two functions over your own database |
| a key file (RAH-10) instead of PIN/TAN, where the bank offers it | `kontofux-fints-keys` | the keys, their cryptography and the passphrase-protected file |

Whatever the level, four things stay with the application because only it or its user has them:
the setup data, the choice of a TAN method, the answers to challenges, and storage.

`blocking` and `client` (async) are twins in both `kontofux-fints` and `kontofux-fints-banking`. The examples use
whichever keeps them short; the other is the same code with or without `.await`. The async API
needs no particular runtime. `kontofux-fints-banking` is the stable application API; every call is
documented, with a runnable example, on its `blocking::Bank`. Its examples run their whole flows
offline against the mock bank of `kontofux-fints-testkit`.

## Setup, starting from the bank's name

`kontofux-fints-banking/examples/setup.rs` (feature `directory`); the calls are documented on
[`blocking::Bank`](https://docs.rs/kontofux-fints-banking/latest/kontofux_fints_banking/blocking/struct.Bank.html).

The directory turns what the user knows into what the library needs. It suggests; the user
confirms. A real application uses the embedded data, derived from the FinTS institute list
(`Directory::embedded()`), with `directory::endpoint`. The example uses the sample of banks that
do not exist (`Directory::sample()`), which `endpoint` refuses (`LookupError::SampleData`) and
only `sample_endpoint` accepts, for examples and tests.

```rust
let directory = Directory::sample();
ui.show(&format!("bank data of {}", directory.info().date()));
let endpoint = directory::sample_endpoint(&directory, "000 000 01")?;
// The directory suggests; the user confirms (and may correct the address).
if !ui.confirm(&format!("{} at {}?", endpoint.name, endpoint.url)) {
    return Ok(());
}
```

Setup and transport then take explicit values (a real application passes
`HttpsTransport::new(&endpoint.url)?` of `kontofux-fints-http`; the example passes the mock bank).
A first-time setup synchronises once (system id, parameter data, the TAN methods allowed for the
user) and lets the user choose how to authorise, a decision on the state without I/O:

```rust
let setup = support::setup(endpoint.bank, "example-user")?;
let mut bank = Bank::builder(setup, mock.clone()).clock(support::demo_clock()).build();

// 3. Synchronise once: system id, parameter data, TAN methods.
let credentials = Credentials::from(ui.pin());
let mut step = bank.synchronize(&credentials)?;
while let Step::Challenge(challenge) = step {
    step = bank.resume(&credentials, ui.answer(challenge))?;
}

// 4. The user chooses how to authorise. No I/O. A bank without strong
//    authentication over FinTS (one-step, ING) needs no method.
if bank.tan_method_required() {
    let method = bank.tan_methods().first().ok_or("the bank allows no TAN method")?;
    ui.show(&format!("using {}", method.name()));
    bank.select_tan_method(method.id())?;
}

// 5. Keep the state: `state_bytes()` when `state_changed()`, or build
//    the bank with a store (`.store(FileStore::open(dir)?).load()?`).
if bank.state_changed() {
    ui.show(&format!("{} bytes of state to keep", bank.state_bytes().len()));
}
```

Some banks (Sparkassen) refuse the first synchronisation without a TAN method (9075) and list the
methods allowed for the user (3920). With exactly one, the library chooses it and synchronises again
on its own; with several, `synchronize` fails with `Remedy::ChooseTanMethod` and the methods are
learned: **synchronise, choose a method, synchronise again.** A method that needs a medium the user
has not chosen (Sparkasse pushTAN, Deutsche Bank BestSign) fails with
`Error::Setup(SetupRequired::TanMedium)` before anything is sent: list the media
(`tan_media`), or let the user type the name (Sparkassen: "Alle Geräte" or the device name; Deutsche
Bank: `SO:<name>`), select it, synchronise again. Never retry a login or synchronisation on the
application's own: an answer that cannot be read (`Remedy::RetryWithUser`) may have refused the PIN.

The login returns what the bank says to the user (`Reply::bank_messages`: show them; banks announce
the end of a TAN method this way). Where the bank refuses the system id (9391), the facade
synchronises once and logs in again; a refused PIN in that synchronisation is reported as such.

Bank data goes out of date; an application can load a newer data file at run time
(`Directory::from_bytes`, `Directory::overlay`) and should always let the user correct an address.

## Reading: accounts, balance, transactions

### In banking terms

`kontofux-fints-banking/examples/read.rs`. The bank access owns its one dialog: `login`, any number
of calls, `logout`. Every call that talks to the bank returns a `Step`: done, or a challenge. One
helper, written once, answers challenges until a call is done; it works for every call because
`resume` continues whatever returned the challenge, the login included. While a challenge waits,
every other call is `Error::Busy`, before anything is sent.

```rust
/// Application code, written once: answer challenges until a call is done.
/// It works for every call, because `resume` continues whatever returned
/// the challenge.
fn finish<T: Transport, S: Store, O: Request>(
    bank: &mut Bank<T, S>,
    credentials: &Credentials,
    ui: &Ui,
    mut step: Step<Reply<O::Value>, O>,
) -> Result<Reply<O::Value>, Error> {
    loop {
        match step {
            Step::Done(reply) => return Ok(reply),
            Step::Challenge(challenge) => step = bank.resume(credentials, ui.answer(challenge))?,
        }
    }
}
```

A result is complete or an error: an entry the readers could not read, statements that contradict
themselves (balances that do not add up, `Gap::Inconsistent`), accounts the library cannot
represent, or an answer the bank cut without a continuation point make it `Error::Incomplete`,
which carries what was read (`Incomplete::into_partial`). A statement answer without data and
without 3010 "no entries" is an error, not an empty period. `booked()` holds the booked entries
only; the part of the bank's answer decides for MT940/MT942 ("gebuchte" / "nicht gebuchte
Umsätze"), a camt entry by its own status, or by its part of the answer where it has none (in the
pending part also where the status is unknown). The bank's retention period can move the start of the
period asked for: `Transactions::period()` says which period was read and
`Transactions::shortened()` whether it is shorter than asked; show it. "Today" is the bank's
(German civil time of `SystemClock`).

```rust
let accounts = bank.accounts(&credentials)?;
let accounts = finish(&mut bank, &credentials, ui, accounts)?;
let account = accounts.value().first().ok_or("the user has no account")?;

let balance = bank.balance(&credentials, account)?;
let balance = finish(&mut bank, &credentials, ui, balance)?;
ui.show(&format!("booked: {}", balance.value().booked().amount()));
// Every return code of the bank is still there.
balance.feedback().warnings().for_each(|warning| ui.show(&format!("bank: {warning}")));

// Typed entries: the facade pages, joins and reads; complete, or
// `Error::Incomplete` with what was read inside.
let since = Period::since(fixtures::date(1, 1));
let transactions = match bank.transactions(&credentials, account, since) {
    Err(Error::Incomplete(incomplete)) => {
        ui.show(&format!("not all the bank holds: {incomplete}"));
        return Ok(());
    }
    other => other?,
};
let transactions = finish(&mut bank, &credentials, ui, transactions)?;
```

**Transactions not booked yet.** Some banks name them in the answer with the booked ones, some
only in a list of their own (`HKVMK`), some both ways, some not at all.
`transactions_with_pending` asks for the list where the answer named none and the bank offers it
for the account; `pending()` has them either way, never twice: what the statement names wins.
`pending_is_complete()` says whether a pending transaction the application kept and that is missing
now is gone; `pending_list()` says why:

| `PendingList` | Meaning | A pending transaction kept from before that is missing now |
|---|---|---|
| `InStatement` | the statement named them; or its pending document names none, and the bank does not give its list (not offered, not permitted, only with a TAN, or refused for reasons of its own: `pending_feedback()`) | is gone |
| `Listed` | the bank's list; also "asked, none there" | is gone |
| `NotOffered` | the bank has no list, and its answer named none | as with `transactions`: the application's own rule |
| `NotRequested` | the call was `transactions`, and its answer named none | the same |
| `NotPermitted` | the bank has the list, not for this account | stays |
| `TanRequired` | the bank may ask for a TAN or an approval with it: it was not asked | stays; `pending_transactions` asks |
| `Incomplete` | what could be read is there | stays |
| `Failed` | lost, unreadable or refused; where the statement's document names none, a refusal only if it ended the dialog, is about the login, or is for maintenance or technical reasons | stays; look at `remedy()` and `dialog()` |

`pending_is_complete()` is never `true` for a period that ends in the past: what was booked since is
not in such an answer. A bank sends "sämtliche Vormerkposten des Tages" [Messages C.2.1.1.5] and may
take that literally, so `Listed` is what it sent, not a promise about earlier days. An application
should not remove entries it got from the bank's list because of an `InStatement` with none pending,
but on the next `Listed`, when they are booked, or after an age limit of its own.

No failure of the list is an error of the call: the transactions are there, and the bank's return
codes on the list are in `pending_feedback()`, not among those of the reply. A failure can have
ended the dialog all the same: check `is_logged_in()` after each account, log in again for the
rest, and call `transactions` instead for the remainder of the session, or the same answer may end
every dialog. A PIN the bank refused with the list must not be sent again. The list is never asked
for in a way that could make the bank ask the user: `HIPINS` "TAN erforderlich" `J` covers a bank's
exemptions too, so a bank that would have given it without a TAN is left out as well, until the
application calls `pending_transactions`. Where such a
bank's statement says "none" (`InStatement`), what the user fetched with a TAN is missing in the next
`transactions_with_pending`: offer the list wherever `capabilities()` has
`Service::PendingTransactions`, not only with `TanRequired`.

```rust
// The transactions not booked yet, also where the bank names them only
// in a list of its own.
let current = bank.transactions_with_pending(&credentials, account, since)?;
let current = finish(&mut bank, &credentials, ui, current)?.into_value();
match current.pending_list() {
    // All there are, also none: they replace what the application kept.
    _ if current.pending_is_complete() => ui.show(&format!("{} pending", current.pending().count())),
    // The bank may ask for a TAN: only with the user there to answer.
    PendingList::TanRequired => {
        let listed = bank.pending_transactions(&credentials, account)?;
        let listed = finish(&mut bank, &credentials, ui, listed)?;
        ui.show(&format!("{} pending", listed.value().pending().count()));
    }
    // Not all, or not known: what the application kept stays.
    list => ui.show(&format!("pending transactions unknown: {list:?}")),
}
```

Each transaction says more than its amount, parties and purpose where the bank does; all of it is
absent otherwise (`statement` in `kontofux-fints-banking`):

| Question | Where |
|---|---|
| what was paid in another currency, at which rate | `original_amount()`, `exchange_rates()`, `counter_value()` |
| which fees and interest are in it | `charges()`, `charge_records()`, `interest()`; for a batch also on the `Entry` |
| when and with which card | `dates()`, `card()` (the number is masked), `Entry::booked_at()` |
| which invoices it settles | `remittance().structured()` |
| who is behind it | `Party::ultimate_name()`, `own_party()`, `initiating_party()`, `Party::address()`, `Party::bank_name()` |
| why it came back | `return_reason()`, `return_details()` |
| what to quote to the bank | `references()`: `uetr()`, `transaction_id()`, `clearing_system()`, `others()` |
| what else the bank wrote | `additional_information()`, `other_fields()`; of an entry left out `Unreadable::content()` |

In camt, where the statement names its account by IBAN, the counterparty is never that account: a
booking that names only the account's own side has none, and names that side in `own_party()` if its
IBAN or the holder's name shows whose it is. In MT940 the counterparty is what the bank writes into
the fields for it, also where that is the account itself. MT940 does not say where a reference or a
name ends either: text a bank puts behind one without a keyword is read as a part of it. Everything a person wrote or is named by is personal
data: it is not in `Debug` output and belongs in no log.

What the facade has no call of its own for runs in its dialog with `execute`; a challenge of it goes
to `resume_execute` (`kontofux-fints-banking/examples/services.rs`):

```rust
let mut step = bank.execute(&credentials, Balance::of(&account))?;
let balances = loop {
    match step {
        Step::Done(reply) => break reply.into_value(),
        Step::Challenge(challenge) => step = bank.resume_execute(&credentials, ui.answer(challenge))?,
    }
};
```

### With the core

`kontofux-fints/examples/statement.rs`.

One level down, the same task shows what the facade does: a statement is a paged operation, the
bank decides where a response is cut, MT940 fragments are joined before anything parses them, and
camt pages carry complete documents that are read one by one. A camt request names the versions
the application can read.

```rust
let Step::Done(accounts) = access.execute(&credentials, Accounts::all())? else {
    return Err("listing accounts needs no authorisation".into());
};
let account = accounts.value().first().ok_or("the user has no account")?;

let Step::Done(balance) = access.execute(&credentials, Balance::of(account))? else {
    return Err("this application does not authorise balance requests".into());
};
ui.show(&format!("booked balance: {:?}", balance.value().booked().amount()));
balance.feedback().warnings().for_each(|warning| ui.show_feedback(warning)); // nothing is swallowed

// The bank decides where a response is cut. camt needs the versions the application reads;
// the collector joins MT940 fragments and keeps camt documents apart.
let since = Date::new(2026, 1, 1)?;
let request =
    Statement::of(account).since(since).prefer(StatementFormat::Camt).camt_schemas(formats::camt052::schemas());
let mut statement = StatementCollector::new(MAX_STATEMENT_BYTES);
let mut pages = access.pages(&credentials, request);
let mut next = pages.next();
while let Some(page) = next {
    next = match page? {
        Step::Done(reply) => {
            statement.push(reply.into_value())?;
            pages.next()
        }
        // Banks ask for a TAN for older transactions; answer and go on.
        Step::Challenge(challenge) => Some(pages.resume(answer(ui, challenge))),
    };
}
access.end(&credentials)?;

if access.state().revision() != saved_revision {
    store.save_state(&access.state().to_bytes())?;
}
for document in statement.finish().booked() {
    let entries = formats::camt052::parse(document.bytes())?; // companion crate, optional
    ui.show(&format!("{} booked transactions", entries.len()));
}
```

The pages end after the first error, and asking for the next page while a challenge is unanswered
yields one `Error::Busy`: a loop over the pages always terminates.

## Challenges: showing and answering them

`kontofux-fints/examples/challenges.rs`.

Any call that reaches the bank can come back with a demand on the user. The library returns it as a
value and stops; there is no callback. The application shows it, collects the reaction and resumes,
whenever it likes. The same code serves `kontofux-fints` and `kontofux-fints-banking`, which re-exports these types.

One function turns any challenge into its answer:

```rust
/// One function for every operation: a challenge in, its answer out.
fn answer<O: Operation>(ui: &Ui, challenge: Challenge<O>) -> Resume<O> {
    if let Some(error) = challenge.not_sent() {
        // The previous answer never left the machine. Nothing is lost: say
        // so and answer again.
        ui.show(&format!("not sent ({error}), trying again"));
    }
    match challenge {
        Challenge::Tan(challenge) => answer_tan(ui, challenge),
        Challenge::Decoupled(challenge) => answer_decoupled(ui, challenge),
        Challenge::Payee(challenge) => answer_payee(ui, challenge),
        // A kind this application does not know yet: abandon the order.
        other => other.cancel(),
    }
}
```

**A TAN.** Show the bank's text unaltered: it is how the user checks what the TAN authorises. The
library hands over the challenge data; drawing a flicker code or showing an image is the
application's part. `hhd_uc()` is "Challenge HHD_UC" exactly as the bank sent it: one binary element
(PINTAN D). For chipTAN it is the data from which the flicker code (or the digits for manual entry)
is derived; for photoTAN and QR-TAN it holds the image, which `MatrixCode::decode` reads from the
container banks use (a de-facto format, see RESEARCH.md). The image is untrusted input for whatever
decodes it.

How the chosen method presents its challenge is `TanMethod::presentation()`, the bank's class of the
method in `HITANS` ("DK TAN-Verfahren": `ChipTan`, `ChipTanOptical`, `ChipTanCoupled`, `MobileTan`,
`App`, `Decoupled`, `DecoupledPush`, any other value as `Other`, none as `Unclassified`), with
`presentation_version()` (for chipTAN the HHD version) and `challenge_is_structured()` (the text may
hold `<br>`, `<b>`, `<ul>`, … to render). Never decide by the method's name, which is for display.
The parameters do not say whether a `ChipTan` generator reads the flicker code or the user types the
details in (it may do either), nor whether a challenge holds an image: the challenge data tell.

```rust
/// A TAN: show the bank's text unaltered, hand the challenge data to
/// whatever renders it, read the TAN.
fn answer_tan<O: Operation>(ui: &Ui, challenge: TanChallenge<O>) -> Resume<O> {
    let prompt = challenge.prompt();
    ui.show(prompt.text());
    if let Some(medium) = prompt.medium() {
        ui.show(&format!("use the TAN medium \"{medium}\""));
    }
    if let Some(hhd_uc) = prompt.hhd_uc() {
        match MatrixCode::decode(hhd_uc) {
            // photoTAN, QR-TAN: an image file. Untrusted input for the decoder.
            Some(code) => ui.show(&format!("image to display: {} ({} bytes)", code.mime_type(), code.image().len())),
            // chipTAN: the data from which the application derives the
            // flicker code (or the digits for manual entry).
            None => ui.show(&format!("flicker code data: {} bytes for the renderer", hhd_uc.len())),
        }
    }
    if let Some(check) = prompt.payee() {
        // A payee check that needs no confirmation of its own.
        ui.show(&format!("payee check: {:?}", check.status()));
    }
    let tan: Tan = ui.ask_tan_blocking(prompt);
    challenge.answer(tan)
}
```

**An approval on another device (decoupled).** Show the instructions, wait as long as the bank
asks, then ask the bank. The library never sleeps: waiting is the application's timer, and a
graphical application returns to its main loop instead of blocking. The answer to a poll is the
finished operation or the same kind of challenge again. Respect `polls_left()`: a bank may treat
one request too many like a wrong TAN. It is `None` when the bank sets no limit, also when its
parameters say `0`, which means "unlimited" [PINTAN D].

```rust
/// Decoupled: show the instructions, wait as long as the bank asks, then
/// ask the bank whether the user approved.
fn answer_decoupled<O: Operation>(ui: &Ui, challenge: DecoupledChallenge<O>) -> Resume<O> {
    let prompt = challenge.prompt();
    ui.show_approval_request(prompt);
    if prompt.polls_left() == Some(0) {
        // The bank allows no further status request: asking again could
        // count as a wrong TAN. Give up instead.
        return challenge.cancel();
    }
    if prompt.wait_for_push() {
        ui.show("the bank will notify the banking app first");
    }
    // The application's timer, not the library's. A graphical application
    // returns to its main loop here and polls from a timeout.
    wait(prompt.wait());
    challenge.poll()
}
```

**A payee check (Verification of Payee).** The bank compared the payee's name with the account.
Show the result and the bank's notice unaltered and let the user decide. Confirming usually leads
to the next challenge (a TAN or an approval); cancelling abandons the order, for example to correct
the name. A result that is still being computed is asked for again. Some banks report a result
before the check is over: it is in `check.interim()` while the status is `Pending`. Show a warning
from it and keep it, because later answers may not repeat it. Only a final status that names a
result (`Match`, `CloseMatch`, `NoMatch`, `NotApplicable`) or a final report that can be read
replaces the warning. If the last answer names no result (`SeeReport` without a report,
`NoDeviationReported`), the warning still stands. Only a final `Match` counts as a match.

```rust
/// Verification of Payee: show the result and the bank's notice, let the
/// user decide. A result that is still being computed is asked for again.
fn answer_payee<O: Operation>(ui: &Ui, challenge: PayeeChallenge<O>) -> Resume<O> {
    let check = challenge.check();
    match check.status() {
        PayeeStatus::Pending { wait: delay } => {
            wait(*delay);
            return challenge.poll();
        }
        PayeeStatus::CloseMatch { actual_name: Some(name) } => {
            ui.show(&format!("the account belongs to \"{name}\""));
        }
        other => ui.show(&format!("payee check: {other:?}")),
    }
    // The notice must be shown unaltered before the user confirms.
    if ui.confirm_payee_blocking(check) { challenge.confirm() } else { challenge.cancel() }
}
```

With that, running an operation to its end is a loop:

```rust
/// Runs an operation in the open dialog and answers challenges until it is done.
fn authorise<T: Transport, S: Store, O: Operation>(
    access: &mut Access<T, S>,
    credentials: &Credentials,
    ui: &Ui,
    op: O,
) -> Result<Reply<O::Output>, kontofux_fints::Error> {
    let mut step = access.execute(credentials, op)?;
    loop {
        match step {
            Step::Done(reply) => return Ok(reply),
            // `Error::Cancelled` when the user declined; the dialog stays open.
            Step::Challenge(challenge) => step = access.resume(credentials, answer(ui, challenge))?,
        }
    }
}
```

A login can end in a challenge too; `resume` completes it like any other call:

```rust
/// A login can end in a challenge too. It is answered with the same
/// function; `resume` completes the login like any other call.
fn login<T: Transport, S: Store>(
    access: &mut Access<T, S>,
    credentials: &Credentials,
    ui: &Ui,
) -> Result<Reply<()>, kontofux_fints::Error> {
    let mut step = access.open(credentials)?;
    loop {
        match step {
            Step::Done(opening) => return Ok(opening),
            Step::Challenge(challenge) => {
                step = access.resume(credentials, answer(ui, challenge))?;
            }
        }
    }
}
```

Three rules worth knowing:

- **Cancelling** sends nothing: a TAN challenge's order is simply never authorised. `resume`
  then reports `Error::Cancelled` and the dialog stays open. Cancelling a **decoupled**
  approval only stops asking: the user may have approved on the other device already, and a bank
  may execute on that approval alone. The order is therefore in doubt: `resume` reports
  `Error::InDoubt` (`DoubtReason::ChallengeDropped`, not `Error::Cancelled`) and lists it in
  `orders_in_doubt`, as when the challenge is discarded or replaced by the next one.
- **A refused PIN** is `Error::WrongPin`, a locked PIN or access `Error::AccessLocked`, wherever
  the bank puts its code. The library never tries again with the same credentials, not at login,
  not when resuming, not in a new dialog: every attempt counts towards the bank's lock. Ask the
  user. **A refused TAN** is `Error::WrongTan`: the order was not executed.
- **An answer that never left the machine** (no connection, or the store could not record it)
  comes back as the same challenge, with the reason in `not_sent()`. Nothing is lost; tell the
  user and answer again, as `answer` above does.
- **Keep a wildcard arm.** New kinds of challenge can appear in a later version.

## Paying

### From plain fields

`kontofux-fints-banking/examples/transfer.rs` (async) and `examples/scheduled.rs`. Every order is
two steps (API.md §3.5): `prepare_*` does every check that needs no I/O and
writes the payment document in a schema the bank accepts, nothing sent; the prepared order shows
what will be sent; `submit` sends exactly that.

Payment documents allow the DK character set: the basic SEPA characters plus `ä ö ü Ä Ö Ü ß & * $ %`.
Names are sent as written, because the payee's bank compares them with the account holder's
name; a character outside the set is an error naming the party (`Error::Field`), never replaced.
The ordering party's name is the account holder's from the bank's data, converted where it is
outside the set (and listed), or `Transfer::ordering_name`. The purpose is converted to the basic
SEPA characters by default (`ü` to `ue`, `é` to `e`, `&` to `+`), and every replacement is part of
the prepared order (`PreparedOrder::conversions`); `keep_purpose` sends it as written.

```rust
let payee = Iban::parse("DE02 1203 0000 0000 2020 51")?;
let transfer = Transfer::new("Müller & Söhne GmbH", payee, Amount::eur("12.50")?).purpose("Rechnung 42 für März");

// Every check, nothing sent: show the user what will be sent.
let order = match bank.prepare_transfer(&account, &transfer, Speed::Standard) {
    Ok(order) => order,
    Err(Error::Field(problem)) => return Err(format!("please correct the transfer: {problem}").into()),
    Err(other) => return Err(other.into()),
};
for conversion in order.conversions() {
    ui.show(&format!("{:?} is sent as \"{}\"", conversion.field(), conversion.sent()));
}
```

The summary (`order.summary()`) is everything that will be sent, so the user reviews the order
itself: the kind (`instant()`), the document's id (`message_id()`), the account and the ordering
name, every payment with name, IBAN, BIC, amount, purpose as sent, end-to-end id and, for a debit,
its mandate; the execution date; a standing order's `schedule()`; the `held_order_id()` a change
replaces; a batch's `single_bookings()` and `without_payee_verification()`; a collection's creditor
id, scheme and sequence (`collection()`). The document and the operation are made from the
summary, so they cannot say anything else. A batch transaction without an end-to-end id gets one
generated (shown in the summary), so the bank's per-transaction reports can be matched.

The usual result of `submit` is a chain of challenges (payee check, then TAN or approval), answered
in a loop. One outcome needs its own arm:

```rust
let mut step = bank.submit(&credentials, order).await?;
let receipt = loop {
    match step {
        Step::Done(receipt) => break receipt,
        Step::Challenge(challenge) => match bank.resume(&credentials, ui.answer(challenge)).await {
            Ok(next) => step = next,
            // The one outcome no software can settle. Do not submit again.
            Err(Error::InDoubt(_)) => {
                ui.show("The connection broke. The transfer may or may not have been executed: check the account.");
                return Ok(());
            }
            // The user declined; the dialog is still open.
            Err(Error::Cancelled) => {
                ui.show("not transferred");
                bank.logout(&credentials).await?;
                return Ok(());
            }
            Err(other) => return Err(other.into()),
        },
    }
};
ui.show(&format!("accepted: {:?}", receipt.value().processing_reference()));
// After the application stored the receipt: out of the record.
if let Some(id) = receipt.intent() {
    bank.acknowledge(id).await?;
}
```

Every accepted order stays in the record (`accepted_orders`) until the application acknowledges it,
every order in doubt (`orders_in_doubt`) until it resolves it; when the record is full
(`Limits::max_order_records`), `prepare_*` and `submit` refuse with `Error::OrdersUnsettled` before
anything is sent. A scheduled transfer's date must lie within the bank's lead days
(`Error::DateOutOfRange` names them); an instant payment that is not final is asked about
(`instant_status`); what the bank holds is listed, changed and deleted:

```rust
let order = match bank.prepare_scheduled_transfer(&account, &rent, fixtures::date(2, 1)) {
    Err(Error::DateOutOfRange { earliest, latest }) => {
        return Err(format!("the bank accepts dates from {earliest} to {latest:?}").into());
    }
    other => other?,
};
let submitted = bank.submit(&credentials, order)?;
finish(&mut bank, &credentials, ui, submitted)?;
// What the bank holds can be listed, changed and deleted.
let listed = bank.scheduled_transfers(&credentials, &account)?;
let listed = finish(&mut bank, &credentials, ui, listed)?;
for pending in listed.value() {
    // What the bank holds, read from the document it lists it with.
    if let Some(payment) = pending.payment() {
        ui.show(&format!("{} to {} on {:?}", payment.amount(), payment.name(), pending.execution_date()));
    }
    // A deletion is an order like any other: prepared, reviewed, submitted.
    let deletion = bank.prepare_delete_scheduled(pending.order(), None)?;
    let deleted = bank.submit(&credentials, deletion)?;
    finish(&mut bank, &credentials, ui, deleted)?;
}
```

Listed held orders come as `Listed`: the order (`order()`, with the bank's id, the schedule and the
raw document) and what it pays (`payment()`: payee, IBAN, BIC, amount, purpose, end-to-end id;
`execution_date()`), read from the listed pain.001. `to_transfer()` gives the payment back as a
`Transfer` to change the order with. An order whose document cannot be read stays in the list with
`problem()` and no payment.

An application that reads these lists on its own, with every synchronisation for example, uses
`standing_orders_without_tan` and `scheduled_transfers_without_tan`: they never return a challenge,
so that no message and no approval nobody asked for reaches the user's phone.

```rust
// A list nobody asked for, as with a synchronisation in the background:
// never a TAN, never a message on the user's phone.
match bank.standing_orders_without_tan(&credentials, &account) {
    Ok(reply) => ui.show(&format!("{} standing orders", reply.value().len())),
    // Only with a TAN or an approval: `standing_orders`, when the user
    // is there. What the application has of the list stays.
    Err(Error::NotOffered(NotOffered::AuthenticationRequired { .. })) => ui.show("standing orders: ask the user"),
    // Not at this bank, or not for this account.
    Err(Error::NotOffered(_)) => ui.show("no list of standing orders"),
    Err(error) => return Err(error.into()),
}
```

| Result | Meaning | Orders kept from before that are missing now |
|---|---|---|
| `Ok(reply)` | the whole list; `reply.feedback()` has the bank's codes. Empty: the bank has none; most say so with 3010 (`ReturnCode::NO_ENTRIES`), some with a success code alone | are gone |
| `Err(Error::NotOffered(NotOffered::AuthenticationRequired { .. }))` | the bank gives the list only with a TAN or an approval: it was not asked, or answered 9075 and is not asked again by these calls | stay; ask with `standing_orders` or `scheduled_transfers` |
| `Err(Error::NotOffered(_))` | the bank does not offer the list, or not for this account | stay |
| `Err(Error::Incomplete(_))` | what could be read is inside (`into_partial`); `Gap::EntriesLeftOut` also counts orders in a segment version the library does not know, so "not understood" is never an empty list; `Gap::CutWithoutContinuation`: the bank has more than it sent | stay |
| any other error | nothing of the list; `dialog()` and `remedy()` say how to go on. `Error::Rejected` also where the bank sent no order and neither 3010 nor a success code, only a warning (an approval is open): the dialog stays open | stay |

`HIPINS` "TAN erforderlich" `J` covers a bank's exemptions too: a bank that would have given the list
without a TAN is not asked either, until the application calls the ordinary list with the user there.

`instant_status_without_tan` asks in the same way, never with a challenge, where an instant payment
stands: for an application that asks again in a later synchronisation. An error of it, also
`NotOffered::AuthenticationRequired`, says nothing about the payment: keep the status as it was, and
offer `instant_status` when the user is there.

A held order the application knows by its id (from the receipt, `OrderReceipt::order_id`) needs
no listing: `PendingTransfer::from_order_id(account, id)` and `StandingOrder::from_order_id(account,
id, schedule)` are changed like listed ones, and deleted where the bank does not ask for the
order's data ("Senden der Auftragsdaten erforderlich"; otherwise `Error::NotOffered` when the
deletion is prepared: list the orders then, or keep the listed document and give it back with
`with_document`).

A prepared order can be kept or handed to another process: `order.to_bytes()`, later
`PreparedOrder::<CreditTransfer>::from_bytes(&bytes)?` without the bank. Reading it writes the
document again from what was kept, so summary, conversions and document are those that were shown;
damaged bytes, another kind of order or another version are `Error::State`, and `submit` still
refuses an order of other parameter data (`Error::Stale`).

A call can be cancelled from another thread: give the bank a `CancelToken`
(`Bank::builder(..).cancel_token(token.clone())` or `bank.set_cancel_token`) and call
`token.cancel()`. Nothing more is sent, the HTTPS transport gives up connecting or waiting for the
answer at once, and an order whose request may have left is `Error::InDoubt`
(`DoubtReason::Interrupted`), never "not sent". A token stays cancelled: set a new one before the
next call (`logout` included).

**Between the user's own accounts.** Many banks have a transaction of its own for transfers to the
accounts they keep as recipients for an account ("SEPA-Übertrag", `HKCUB` and `HKCUM`
[Messages C.10.2.8.2]), usually the user's own at the same bank, and often ask for no TAN with it.
Whether the bank has it for the account, and what its parameters say about a TAN, is
`capabilities().service(Service::InternalTransfer, Some(&account))`; where it is `NotOffered`, the
same transfer is an ordinary one (`kontofux-fints-banking/examples/internal.rs`):

```rust
// The accounts the bank accepts, now: the list can change elsewhere.
let mut step = bank.recipient_accounts(&credentials, &account)?;
let recipients = loop {
    match step {
        Step::Done(reply) => break reply.into_value(),
        Step::Challenge(challenge) => step = bank.resume(&credentials, ui.answer(challenge))?,
    }
};
let savings = recipients.first().ok_or("the bank keeps no recipient for this account")?;
let transfer = Transfer::to_recipient(savings, Amount::eur("200.00")?)?.purpose("Rücklage");

// From here on an order like any other: shown, submitted, recorded.
let order = bank.prepare_internal_transfer(&account, &transfer)?;
let mut step = bank.submit(&credentials, order)?;
```

The bank wants its list fetched before a transfer, because it can change on other ways. So `submit`
sends the transfer only if the bank named the payee's IBAN (and BIC, where the transfer has one) in
this dialog: in the list the application read since `login`, or in one `submit` fetches first. An
account that is not in it is `Error::Field` with `FieldProblem::NotListed`, nothing sent
(`FieldProblem::ListIncomplete` where the list had entries that could not be read, so that the
account may be one of them). An application that prepares an order in one process and submits it in
another therefore need not hand the list over. A bank that gives the list only with a TAN is the
exception: `capabilities().segment_tan_need(..)` for the segment `HKCUB` says so beforehand
(`Service::InternalTransfer` names the need of the transfer only), and `submit` refuses with
`NotOffered::AuthenticationRequired`, also where the bank demands the TAN against its parameters.
Match that before looking at `remedy()`, which for everything not offered says to contact the bank:
call `recipient_accounts` in the same dialog, answer its challenge, and submit the order again (from
its `to_bytes`). The last list read in the dialog counts, also one with unreadable entries. The
transfer has no execution date and is no instant payment; the payee is checked (Verification of
Payee) only where the bank lists `HKCUM` among the orders that need it.

Do not turn an internal transfer into an ordinary one on your own after an error: only an error whose
`order_fate()` is `NotExecuted` allows a new attempt of any kind.

Batches (`prepare_batch`), standing orders (`prepare_standing_order`, `standing_orders`,
`prepare_change_standing_order`, `prepare_suspend_standing_order`, `prepare_delete_standing_order`)
and direct debits (`prepare_debit`, `prepare_debits`, `scheduled_debits`, `debit_batches`,
`cancel_debit`, `cancel_debit_batch`) work the same way. A change or deletion of a standing order
applies from the next execution (`Effective::Now`) or, where the bank allows it, from an execution
date (`Effective::From(date)`, within its lead days). Every `prepare_*` checks the order against
the bank's parameters as sending it would (a rhythm or day the bank does not allow for a standing
order is `Error::NotOffered` before the user reviews it). A Verification of Payee that the bank reports only in a
payment status report (Atruvia, Commerzbank; every bank for batches) is read with
`PayeeReport::read`: the worst result wins.

### Returning a direct debit

`kontofux-fints-banking/examples/returned.rs`. The payer can return a SEPA core debit
("Lastschriftwiderspruch", `HKDSB` and `HKDSW` [Messages C.10.2.5.2, C.10.2.5.3]). The bank lists what
it takes back, also debits it only announces so far; the return is an order like any other.

```rust
// The user picks one that was not returned yet.
let debit = debits.iter().find(|debit| !debit.is_returned()).ok_or("nothing to return")?;

let order = bank.prepare_debit_return(debit, Some(ReturnReason::Disputed), None)?;
if let Some(returned) = order.summary().debit_return() {
    let (debit, price) = (returned.debit(), returned.price());
    ui.show(&format!("{} to {:?} on {}", debit.amount(), debit.creditor_name(), debit.booked()));
    ui.show(&format!("the bank charges {price:?}; the creditor usually pays a fee"));
}
```

`capabilities().debit_returns()` says what the bank wants. Where `order_data_required` is set, it
identifies a debit by its data, and one known only from a statement can be returned too: put it
together with `ReturnableDebit::new` and everything the statement says; the creditor's name, IBAN and
BIC are needed. A BIC neither the statement nor the bank's list names is the application's to supply
(`with_creditor`): the order carries no IBAN without one, and the library does not derive it.
Otherwise only its list gives the id it wants. `retention_days` is how far back the list goes, not a
deadline: the parameters name none. A debit covered by a mandate can be returned for eight weeks, one
without a mandate for thirteen months (SEPA core rulebook, EPC016-06); whether a return is still
possible is the bank's to say, as `Error::Rejected` with its text. B2B debits cannot be returned.

A return in doubt (`Error::InDoubt`) may have reached the bank: let the user look at the account and
read the list again. `is_returned()` settles the doubt; its absence proves nothing, because the bank
may have received the return and not carried it out yet. Never submit it again on your own.

### Trusted payees

`kontofux-fints-banking/examples/trusted.rs`. A bank may execute payments to a payee the user trusts
without asking for a TAN ("PSD2 Whitelist", `HKPWB`, `HKPWE`, `HKPWA`, `HKPWL` [Messages C.11.4]). The
application can list the payees and add, change or remove one; each of these is an order like any other.

```rust
let landlord = TrustedPayeeDetails::new("Max Vermieter", fixtures::iban(fixtures::PAYEE_IBAN)).called("Rent");
let order = bank.prepare_add_trusted_payee(&account, &landlord, None)?;
if let Some(details) = order.summary().trusted_payee().and_then(|trusted| trusted.details()) {
    ui.show(&format!("{} {}", details.name(), details.iban().as_str()));
    ui.show("payments to this account may then need no TAN");
}
```

An entry weakens the protection of later payments. Add or change one only on the user's explicit wish,
never as a side effect of a transfer, show the name and the account as for a transfer, and say what
follows from it. The bank does not have to waive the TAN for a trusted payee, so the application never
promises that: it handles the challenge that comes or does not come, as for every payment.

The list belongs to the user, not to an account: `Service::TrustedPayees` and its siblings
(`AddTrustedPayee`, `ChangeTrustedPayee`, `RemoveTrustedPayee`) say whether the bank offers each of the
orders, and the account passed is named only to a bank that asks for one. The bank can change the list
on other ways: read it again before changing or removing an entry. An entry counts only for the login
that listed it: a bank may count its ids `1`, `2`, and with another login the same id is another entry,
so an application with several logins keeps the entries apart. Where the list was read in the open
dialog, `submit` refuses a change or removal of an entry the last list does not have unchanged
(`Field::TrustedPayee`, `FieldProblem::NotListed`); without a list in the dialog nothing is compared.
An order on an entry uses it up: before the next one, also after a refusal or a wrong TAN, read the list
again. A change replaces the whole entry: carry the user's name for it over with `called(..)`, or it
gets the payee's name. Some banks let only a part of an entry be changed
(`capabilities().trusted_payee_changes()`); removing it and adding it again does the same.
After `Error::InDoubt` a list that shows the change settles the doubt; an unchanged one proves nothing,
because the bank may carry the order out later. Never submit it again on your own.

### Exemption orders

`kontofux-fints-banking/examples/exemption.rs`. With an exemption order ("Freistellungsauftrag",
`HKFRD`, `HKFRA`, `HKFRN`, `HKFRL` [Messages C.9.1]) the bank pays investment income up to an amount per
year without withholding tax. The application can list the orders and submit, change or delete one; each
of these is an order like any other.

```rust
let mut details = ExemptionOrderDetails::new(amount, order.valid_from(), status);
if let Some(end) = order.valid_to() {
    details = details.until(end);
}
if status.is_joint() && ui.confirm("do you act with your partner's agreement?") {
    details = details.with_partner_consent();
}
let order = bank.prepare_change_exemption_order(&account, order, &details, None)?;
let shown = order.summary().exemption_order().ok_or("no exemption order")?;
let until = |end: Option<Date>| end.map_or("revoked".to_owned(), |date| date.to_string());
if let Some(old) = shown.order() {
    let (amount, from, status) = (old.amount(), old.valid_from(), old.marital_status());
    ui.show(&format!("so far: {amount:?} a year from {from} until {}, {status:?}", until(old.valid_to())));
}
if let Some(new) = shown.details() {
    let (amount, from, status) = (new.amount(), new.valid_from(), new.marital_status());
    ui.show(&format!("from now on: {amount:?} a year from {from} until {}, {status:?}", until(new.valid_to())));
}
if shown.partner_consent() {
    ui.show("you declare that your partner agrees");
}
ui.show("all exemption orders at all banks together must keep to your allowance");
```

It is a declaration to the tax office, so the user must see and confirm all of it, for a change beside
what held so far: the amount, the period, the marital status and, for a joint order of a married
couple, that the user acts with the partner's agreement. That agreement comes only from a control the
user actively sets, never from a default (`Field::PartnerConsent` otherwise). The library checks no legal limit. Tell the user that the
orders at all banks together must keep to the allowance, and compare a new amount with what was already
used (`used()`): the bank refuses less.

The orders hold for all accounts of the user at the bank; the account passed only says which bank. One
that holds for several years can be listed once for each: the entries share an id, and changing or
deleting one of them affects the whole order. A certificate of the tax office
(`ExemptionKind::Certificate`) is in the list, too, but cannot be changed or deleted. Where the bank
listed no marital status, ask the user and add it with `with_marital_status(..)` before a deletion.
`ExemptionAccounts` says for which accounts an order holds or, with other banks, for which it does
**not**: never show one as the other.

An order at a bank that answers for several institutions can be changed or deleted only if the bank says
which one holds it (`bank_is_unclear()`). With an older version of the request a bank may cut the list
and leave no way to ask for the rest: `Error::Incomplete` with `Gap::CutWithoutContinuation` then has the
orders that came, and asking for fewer years may bring the others.

As for trusted payees, an entry counts only for the login that listed it, and `submit` refuses a change
or deletion of an order the last list read in the dialog does not have unchanged
(`Field::ExemptionOrder`): read the years it is valid in last. Without a list in the dialog nothing is
compared here either, and an order on an entry uses it up. A change replaces the amount, the period and
the status: carry over what stays, the last day (`until(..)`) above all, or the order holds until it is
revoked. After `Error::InDoubt` a list that shows the change settles the doubt; an unchanged one proves
nothing. Never submit it again on your own. All of this is tax data: keep it out of logs, as the library
does.

The checks at `submit` differ on purpose. An internal transfer pays into the account it names, so
`submit` reads the bank's recipients itself if the dialog has no list of them. A trusted payee or an
exemption order is compared only with a list the application read, because the entry it shows came from
one. The return of a direct debit is compared with nothing: the order names its account and the debit's
data.

### With the core

`kontofux-fints/examples/transfer.rs`. The application supplies the pain.001 document (from `kontofux-fints-formats`
or anywhere else) and runs the `CreditTransfer` operation; the challenge loop is the same.

```rust
let Step::Done(_) = access.open(&credentials).await? else {
    return Err("login challenge: handled like the challenges below, see examples/setup.rs".into());
};
// The application's own name for this payment. It is never sent to the bank; it is how the
// order is recognised again after a lost answer or a restart (examples/store.rs).
let order = CreditTransfer::new(&account, document).with_reference(OrderRef::new("payment-000042")?);
let mut step = access.execute(&credentials, order).await?;
let receipt = loop {
    let resume = match step {
        Step::Done(reply) => break reply,
        Step::Challenge(Challenge::Payee(c)) => {
            // Name mismatch or no result: the user decides. The bank's notice must be shown unaltered.
            if ui.confirm_payee(c.check()).await { c.confirm() } else { c.cancel() }
        }
        Step::Challenge(Challenge::Decoupled(c)) => {
            store.save_pending(&c.to_bytes())?; // survives a crash or restart, see examples/resume.rs
            ui.show_approval_request(c.prompt()); // carries a matching payee result, if any
            sleep(c.prompt().wait()).await; // the application's timer, not the library's
            c.poll()
        }
        Step::Challenge(Challenge::Tan(c)) => {
            let tan = ui.ask_tan(c.prompt()).await;
            c.answer(tan)
        }
        Step::Challenge(other) => other.cancel(),
    };
    // A cancelled order ends as `Error::Cancelled`; an order that may have been executed
    // as `Error::InDoubt`: tell the user to check the account instead of sending again.
    step = access.resume(&credentials, resume).await?;
};
store.clear_pending()?;
access.end(&credentials).await?;
ui.show_receipt(receipt.value(), receipt.feedback());
```

## Securities

A depot is not a SEPA account: it is in the user parameter data only, as the account that permits
the depot statement (`HKWPD`), named by its national number. Holdings (MT 535), transactions
(MT 536) and the states of orders are read; orders, changes and cancellations are orders with a
TAN, like payments [Messages C.4].

### In banking terms

`Bank::depots` lists the depots (nothing is sent); `capabilities().service(Service::Securities, …)`
and `Service::SecuritiesTransactions` say whether holdings and transactions need a TAN at the bank;
`holdings`, `depot_transactions` and
`securities_orders` follow the touchdown points, join the fragments of all pages and read them, so a
challenge on any page is answered with `resume` as everywhere else; a statement with an unreadable
item is `Error::Incomplete`. The order states come with a copy of each order where the bank allows
it (an MT 502 with `:23G:NEWM/COPY`) and with their execution notices and settlements.

The facade places no orders from plain fields. A securities order depends on the security's
master data and the bank's parameters (exchange, limits, validity), and the law puts the user in
the loop where one call cannot: the key information document before the TAN, and the bank's
"important information" or appropriateness warning, which the user must read and confirm before
the order goes out again. The application writes the order with `kontofux-fints-formats`
(`securities::Order`, `mt502::write`; `bridge::securities_order` makes the operation with the same
depot) and runs it in the facade's dialog with `execute`, or with the core, below.

### With the core

`kontofux-fints/examples/securities.rs`. The holdings are a paged operation whose fragments are
joined before anything reads them:

```rust
// A depot is an account of the user parameter data that permits the depot statement.
let user = access.state().user().ok_or("the access is not set up")?;
let depot = user.accounts().iter().find(|account| account.permits(SegmentId::from_static("HKWPD")));
let depot = depot.ok_or("the user has no depot")?.reference().clone();

// The bank may cut the MT 535 anywhere: join the fragments before reading them.
let mut holdings = Collector::new(MAX_HOLDINGS_BYTES);
let mut pages = access.pages(&credentials, DepotStatement::of(depot.clone()));
```

An order is authorised like a payment. The bank checks it once it is authorised, and may then
hold it back: return code 3060 ("Zunächst Wertpapierinformationen lesen und dann ggf. den Auftrag
erneut senden"), "Erneutes Senden erforderlich", or new important information. The receipt says
so with `confirmation_required`; nothing is executed yet. The library never confirms on the
user's behalf: the application shows the reason (`information`) and the notices, and only if the
user confirms does it send the same order again with the receipt's id and the notices it showed.
The confirmation is a new order with its own TAN.

```rust
let order = SecuritiesOrder::new(depot.clone(), MT502.to_vec()).with_reference(OrderRef::new("depot-order-1")?);
let receipt = submit(&mut access, &credentials, ui, order)?;
// 3060, "Erneutes Senden erforderlich" or new important information: the bank holds the order
// back. Show what it says; only the user confirms, by sending the order again.
if receipt.confirmation_required() {
    if !ui.confirm_important_information(&receipt) {
        access.end(&credentials)?;
        return Err("the user did not confirm the order".into());
    }
    let seen = receipt.important_information().iter().map(|notice| notice.reference().clone());
    let confirmation = SecuritiesOrder::new(depot, MT502.to_vec()).confirming(&receipt).acknowledging(seen);
    let confirmed = submit(&mut access, &credentials, ui, confirmation)?;
    ui.show(&format!("order {:?}: {:?}", confirmed.order_id(), confirmed.status()));
}
```

`SecuritiesOrders` lists the states of the orders (and is how an application that kept no ids
learns them); `ChangeSecuritiesOrder` sends only what changes, and only what the bank lists as
changeable; `CancelSecuritiesOrder` cancels as far as the order was not executed meanwhile. A
receipt's state 1 or 2 means accepted, not executed: a later listing says what happened.

## Electronic statements and the PIN

The bank's statements of an account come as documents (PDF, or MT940 and camt.053 where the bank
offers them), with their number, period and file name [Messages C.2.1.1.3, C.2.5]. Where the bank's
parameters say "Quittierung benötigt", each answer's statements are acknowledged (`HKQTG`) in the
very next message of the same dialog: "Die Quittung bezieht sich immer auf die unmittelbar
vorangegangene Kreditinstitutsantwortnachricht" [Messages C.9.4]. The library refuses a receipt
anywhere else before anything is sent.

A PIN change needs a TAN [PINTAN C.1.1]. Every message up to the bank's confirmation, the TAN
included, is signed with the old PIN; the dialog is ended right after the confirmation, signed with
the new one [PINTAN B.4.3.1.1]. The library never keeps a PIN: the challenge of a change holds
none, in memory or in its bytes, so the application keeps the new PIN until it has the bank's
answer and then replaces its credentials. An answer that is lost leaves the change in doubt
(`Error::InDoubt`), and so does one that says nothing but 9800 "Dialog abgebrochen": the bank may
have changed the PIN before it ended the dialog. Keep both PINs and let the next login tell, when
the user starts it: **try the new PIN first, once**. If the bank accepts it, the change was made:
store the new PIN. If it refuses it (`Error::WrongPin`), the old one most likely still holds: try
that once as well, and after a second refusal none, because every refused attempt counts towards
the bank's lock. Then resolve the entry in `orders_in_doubt`. The library itself sends nothing more with the
old PIN once the change is in doubt: no dialog end, and no second try of the TAN in a new dialog.

The same goes for a lock (`LockPin`), also a confirmed one. After a lock in doubt, take the access
for locked until a login the user starts says otherwise, and try the PIN only once.

### In banking terms

`kontofux-fints-banking/examples/read.rs` and `examples/services.rs`. `statement_documents` asks for
the new statements as PDF and follows the touchdown points until an answer needs an
acknowledgement; the application stores the documents and then calls `acknowledge_documents`, the
very next call (else `Error::Stale`, nothing sent). Statements never acknowledged come again:
nothing is lost between the bank and the application. A statement the application could not store
is left out with `Documents::leave_at_bank(index)`: the others are acknowledged (one receipt each),
and the bank delivers that one again.

```rust
let documents = bank.statement_documents(&credentials, account)?;
let documents = finish(&mut bank, &credentials, ui, documents)?;
for statement in documents.value().statements() {
    let name = statement.safe_file_name().unwrap_or_else(|| "statement.pdf".to_owned());
    ui.save(&name, statement.document().bytes());
}
bank.acknowledge_documents(&credentials, documents.value())?;
```

`change_pin` keeps the new PIN while the change waits for its TAN, ends the dialog with it and
returns the credentials to use from then on; logged out, it runs in a dialog of its own. Keep your
own copy of the new PIN until the change is settled: a confirmation the facade can no longer hand
back (a challenge resumed after a restart) is `Error::PinChanged`, and the change stands: its
`order_fate()` is `Executed` and its `remedy()` `UpdateLoginData`, so store the new PIN. If
`is_logged_in()` still says yes then, the change ran in the dialog of a login: log out with the new
credentials. `lock_pin` locks the access at the bank; nothing is sent after it. `unlock_pin` lifts a
lock with the right PIN and a TAN, where the bank offers it (`Service::PinUnlock`): only logged
out, and never repeated by the library, because banks usually allow a single attempt. Cancelled or
in doubt, it sends nothing more either: the PIN may still be locked.

Logged out, both run in a dialog of their own, which some banks authenticate only with a TAN. That
is `NotOffered::AuthenticationRequired`, and a promise: the change or lock was not sent, the
record holds nothing of it, and the same call may be made again after `login`.

```rust
let mut step = bank.change_pin(&credentials, ui.new_pin())?;
let new_credentials = loop {
    match step {
        Step::Done(reply) => break reply.into_value(),
        Step::Challenge(challenge) => match bank.resume(&credentials, ui.answer(challenge)) {
            Ok(next) => step = next,
            Err(Error::InDoubt(_)) => {
                ui.show("the bank may or may not have the new PIN: try the new one first");
                return Ok(());
            }
            Err(other) => return Err(other.into()),
        },
    }
};
```

### With the core

`kontofux-fints/examples/services.rs`. The application drives the pages itself, so that each
page's acknowledgement goes in between:

```rust
// The receipt refers to the answer right before it: store each page,
// then acknowledge it before the next request.
let mut request = ElectronicStatements::pdf(account);
for _ in 0..MAX_PAGES {
    let step = access.execute(&credentials, request.clone())?;
    let page = complete(&mut access, &credentials, ui, step)?;
    for statement in page.value() {
        ui.save(statement.file_name().unwrap_or("statement.pdf"), statement.document().bytes());
    }
    if let Some(acknowledge) = AcknowledgeStatements::of(page.value()) {
        let step = access.execute(&credentials, acknowledge)?;
        complete(&mut access, &credentials, ui, step)?;
    }
    match page.touchdown() {
        Some(touchdown) => request = request.continue_from(touchdown.clone()),
        None => break,
    }
}

// The PIN: the change and its TAN are signed with the old PIN, the dialog end with the new one.
let new_pin = ui.new_pin();
let step = access.execute(&credentials, ChangePin::new(&new_pin))?;
complete(&mut access, &credentials, ui, step)?;
let credentials = Credentials::from(new_pin);
access.end(&credentials)?;
```

Some management transactions must work when an ordinary dialog does not: a PIN the bank forces to
be changed (3916 at the login, which opens a dialog that admits nothing else), a locked PIN, a TAN
generator out of step, a lock with the TAN device lost [PINTAN B.4.3.1]. `Access::manage` runs the
transaction alone in a dialog of its own whose initialisation names it, and ends that dialog;
after a PIN change without a challenge it signs the end with the new PIN itself. A bank that wants
strong customer authentication for that initialisation does not admit the transaction this way
(`NotOffered::AuthenticationRequired`): run it in the ordinary dialog (`execute`).

```rust
match access.manage(&credentials, ChangePin::new(&next_pin))? {
    // Ended by `manage`, signed with the new PIN.
    Step::Done(reply) => reply.feedback().iter().for_each(|feedback| ui.show_feedback(feedback)),
    // Answered with `resume`, which ends the dialog with the new PIN too.
    Step::Challenge(challenge) => {
        let Step::Done(_) = access.resume(&credentials, answer(ui, challenge))? else {
            return Err("a second challenge: answered like the first".into());
        };
    }
}
```

The other management transactions are operations like any other: `LockPin`, `UnlockPin`,
`RegisterMobile` (answered with 3939 when the phone must be activated with the code the bank sent
by SMS: `ActivateMobile`), `ChangeMobile`, `RemoveTanMedium`, `ActivateTanGenerator`,
`SynchronizeTanGenerator`; `StatementOverview` lists the statements the bank holds. Warnings at the
login name what the bank wants first (`Known::PinChangeForced`, `PinChangeRequired`,
`LockedUnlockable`, `AccessLockedForNow`); they are warnings, the dialog is open.

## Key files (RAH-10)

Some banks offer, next to PIN/TAN, security with a key file: the user's own RSA keys in a
passphrase-protected file, RAH-10 [HBCI B.1.5]. Every message is signed with the user's key and
encrypted for the bank; there is no TAN, the signature authenticates every message, orders
included [HBCI B.1.1]. The core speaks the protocol; `kontofux-fints-keys` holds the keys and the
cryptography and makes the file. Everything else is the same API as with a PIN:
`UnlockedKeyFile::credentials()` goes wherever `&Credentials` is taken.

`kontofux-fints-keys/examples/keyfile.rs` runs the whole life of a key file against the mock bank.

**First-time setup** [HBCI B.3.1.1.2, Abbildung 4]. The bank's public keys come in a dialog of
their own, neither signed nor encrypted, so they are **not trusted** until the user compares their
hash value with the INI letter the bank sent by post (the hash of its signing key, or of its
encryption key if it does not sign). Only verified keys go onto a medium:

```rust
let fetched = access.fetch_bank_keys()?.into_value();
println!("Compare with the bank's letter: {}", fetched.hash(&crypto)?);
let letter = rah.letter_hash()?; // what the user reads from the letter
let verified = fetched.verify(&letter, &crypto)?;
```

`KeyFile::create` makes two key pairs as long as the bank's key, always from the operating
system's randomness. Write the file before the keys leave the machine, then submit them; if the
bank answers 3310 "Ini-Brief erforderlich", print the user's INI letter for a hand-written signature [Abbildung 5]. Once the bank activated the keys
(at once, or after the letter arrived), synchronise the system id, as with PIN/TAN but without a
TAN [B.3.1.1.2 step 4]:

```rust
let file = KeyFile::create(owner, verified, &passphrase, KdfParams::default())?;
let mut saved = (file.revision(), file.to_bytes()?);
let credentials = file.credentials();

// Submit the public keys; print the INI letter if the bank asks for it.
let submitted = access.submit_keys(&credentials)?.into_value();
if submitted.letter_required == Some(true) {
    println!("{}", file.ini_letter(fixtures::now())?.to_text());
}
// Once the bank activated the keys: synchronise, as with PIN/TAN, but without a TAN.
let Step::Done(_) = access.synchronize(&credentials)? else {
    return Err("RAH-10 needs no TAN".into());
};
```

**Normal use.** The dialog, operations and the drivers work as with a PIN; there is no TAN method to
choose and no challenge. The medium counts the signatures (the bank refuses a signature id twice,
HBCI B.4), so its revision changes in every dialog: write the file whenever
`UnlockedKeyFile::revision` changed, as you write the state.

```rust
let Step::Done(_) = access.open(&credentials)? else {
    return Err("RAH-10 needs no TAN".into());
};
let balance = access.execute(&credentials, Balance::of(fixtures::account()))?;
access.end(&credentials)?;
```

**After a restart** the file is unlocked with its passphrase (`KeyFile::unlock`). The file keeps a
reserve of signature ids above the counter (`SecurityMedium::signature_id_to_store`), so a process
that crashed after its last write skips ids instead of reusing them: the bank refuses repeats, not
gaps [HBCI B.4]. A file restored from an older copy still reuses signature ids, and the bank
refuses the next message as a double submission (`Error::Rejected` with 3390 or 9390):
`access.synchronize_signature_id(&credentials)` asks the bank for its highest id (`None` if it has
seen none) and puts the counter above it [Formals C.8].

**Key change** [HBCI B.6.2.1]. New keys are staged on the medium and the file is written **before**
the change is sent: the bank answers already with the new keys, which only the new private keys
open. `change_keys` makes them current when the bank confirms; write the file again.

A staged key is never replaced (`MediumError::AlreadyStaged`; `begin_key_change` refuses while
anything is staged): the change may have reached the bank although its answer did not arrive.
**Whenever `change_keys` failed, and whenever a file is unlocked with staged keys, call
`change_keys` again** before anything else. It completes a change the bank took already
[HBCI B.6.2.1 Hinweis: "einen neuen Dialog auf Basis eines der Schlüsselpaare … ein erneuter
Versuch auf Basis eines anderen Schlüsselpaares"]: a bank that refuses the current keys is asked
again in a dialog signed with the staged key, and a bank that answers for the staged encryption key
took the change too. The staged keys then become current without the change being sent again
(`KeysChanged::already_in_effect`). A change that never reached the bank is simply sent.
`discard_staged` only drops a change that was never sent or that the bank refused; once the bank
answered for the staged key it refuses (`MediumError::StagedInUse`).

```rust
file.begin_key_change(&KeyRole::ALL)?;
save(&file, &mut saved)?;
let changed = access.change_keys(&credentials)?.into_value();
```

**Credentials fit the dialog.** A dialog keeps the security procedure of its initialisation: key
credentials cannot continue a PIN/TAN dialog and vice versa, and the transactions of the PIN/TAN
procedure (PIN change, lock and unlock, TAN media and generators [PINTAN C.1–C.3]) need PIN
credentials. Both are refused before sending with `NotOffered::WrongCredentials`. An order whose
refusal arrives in clear text without the bank's signature stays `Error::InDoubt`, whatever
the codes say; `InDoubt::security_hint` names `BankKeysOutdated` for an unsigned 9030.

**Lock** [HBCI B.6.2.4, B.3.2]: `access.lock_keys(&credentials, reason)` locks all the user's keys.
After the bank's confirmation the medium signs nothing more; only a new first initialisation, with
new keys and a new letter, unlocks the user.

**The bank's keys change too** [HBCI B.3.1.1.3]. A bank that signs announces a new key in the answer
to a dialog initialisation; the library adopts it from an answer signed with the key the user
verified, and the medium's revision changes. A bank that no longer holds the key the medium knows
answers 9030 "Fehler bei Entschlüsselung" (`SecurityError::BankKeysOutdated`): fetch its keys
again, verify them with its new letter and put them on the medium
(`SecurityMedium::trust_bank_keys`).

## Storage

The library needs three things kept between runs: the access state, a challenge the user has not
answered yet, and, for payments, the fact that an order is about to be sent. There are two ways.

**By hand.** Without a store the access keeps its record in memory (`store::MemoryStore`): for
the life of the process it lists orders in doubt, accepted orders and the pending challenge as
with any store. What must survive a restart the application keeps as bytes:
`access.state().to_bytes()` when `revision()` changed, `challenge.to_bytes()` before showing a
challenge (and deleting it once answered). The examples above do this. What cannot be done by
hand is the write-ahead record of an order, because only the driver knows the moment between
"built" and "sent"; without a store it is lost with the process.

**With a store.** Give the access a store and the driver persists by itself: the state after every
answer, a challenge before it is handed out, a write-ahead record before an order goes out, and
the fact that the bank accepted an order until the application has taken note of it. A
store is two functions, a compare-and-swap per access. This one keeps records in memory
(`kontofux-fints/examples/support/mod.rs`); a real one is a table in the application's database, or the
file store below.

```rust
impl kontofux_fints::blocking::Store for MemoryStore {
    fn load(&mut self, access: &AccessId) -> Result<Option<Record>, store::Error> {
        Ok(self.records.borrow().get(&access.to_bytes()).cloned())
    }

    fn replace(
        &mut self,
        access: &AccessId,
        expected: Option<Generation>,
        record: &Record,
        _durability: Durability,
    ) -> Result<(), store::Error> {
        let mut records = self.records.borrow_mut();
        // Compare-and-swap: a writer with an outdated copy fails.
        if records.get(&access.to_bytes()).map(Record::generation) != expected {
            return Err(store::Error::new(store::Kind::Conflict));
        }
        records.insert(access.to_bytes(), record.clone());
        Ok(())
    }
}
```

`kontofux-fints-store-fs` is that for files: one file per access, replaced atomically, with a lock (crate
documentation of `kontofux-fints-store-fs`):

```rust
use kontofux_fints::blocking::Access;
use kontofux_fints_store_fs::FileStore;

// A directory that belongs to the application, never a shared one.
let store = FileStore::open("/path/to/app-data/bank").map_err(kontofux_fints::Error::Store)?;
let access = Access::builder(setup, transport).store(store).load()?;
```

Each write names its `store::Durability`: `Required` for the write-ahead record before an order
and for what the application asks for (`save`, `acknowledge`, `resolve`), `BestEffort` for the rest.
A store that writes to a database it flushes rarely may make only the `Required` writes durable at
once; losing a best-effort write in a crash leaves an order in doubt rather than lost, and state is
fetched again. Making every write durable, as the examples and the file store do, is always right.

It does not encrypt. A record holds no PIN and no TAN, but it holds account data and possibly a
pending order: an application that encrypts its other data implements `Store` on that storage
instead. For the async driver, implement `kontofux_fints::client::Store`, or wrap a blocking store in
`kontofux_fints::client::BlockingStore` on a thread that may block.

If the store fails, the rule is simple. *Before* an order: the order is not sent and the dialog
stays open; `execute` fails with `Error::Store`, and the answer to a challenge comes back as the
same challenge with the reason in `not_sent()`. *After* an answer arrived: the answer is delivered
anyway, `access.unsaved()` says the store is behind, and `access.save()` tries again. If a write
fails with `store::Kind::Conflict`, another process has written the record (or an earlier write of
this one failed half-way): build the access again with `load()`.

**Give every order a reference.** The record names no payee and no amount. The application
recognises its order by the `OrderRef` it gave the operation (`with_reference`, shown under
"Paying"): its own database key or a UUID, new for every order, never sent to the bank. The same
reference is on the order in doubt, on the pending challenge and on the accepted order.

**The record never drops an order.** An accepted order stays until the application acknowledges
it (the reply of the accepted order names its entry: `Reply::intent`, so
`access.acknowledge(id)` needs no search), an order in doubt until it is resolved. Once there are `Limits::max_order_records` (32) of
them together, a new order is refused before anything is sent (`Error::OrdersUnsettled`, remedy
`Settle`): acknowledge what the application has booked, let the user resolve the rest, then
submit again. Reads are never refused.

## After a restart

`kontofux-fints/examples/store.rs`.

With a store, a new process starts by loading the access and looking at what the last run left.
Nothing is sent to the bank by this.

```rust
/// Start of every run: load the access and look at what the last run left.
fn start<T: Transport, S: Store>(transport: T, store: S, ui: &Ui) -> Result<Access<T, S>, AppError> {
    // The state, a pending challenge and unfinished orders come from the
    // store. Nothing is sent to the bank.
    let mut access = Access::builder(support::setup()?, transport).store(store).load()?;

    // 1. Orders whose outcome nobody knows: a previous run sent one, or was
    //    about to, and no definite answer was stored. Never send it again
    //    on the strength of this alone.
    let in_doubt: Vec<_> = access.orders_in_doubt().to_vec();
    for intent in in_doubt {
        let order = intent.order();
        ui.show(&format!(
            "The order {} ({:?}, {:?}) from {} {} may or may not have been executed. Please check the account.",
            payment(intent.reference()),
            order.kind(),
            order.stage(),
            intent.recorded_at().date(),
            intent.recorded_at().time(),
        ));
        // Once the user has looked (here: at once), the entry is resolved.
        access.resolve(intent.id())?;
    }

    // 2. Orders the bank accepted while the last run could not note it any
    //    more (it ended between the bank's answer and its own bookkeeping).
    let accepted: Vec<_> = access.accepted_orders().to_vec();
    for intent in accepted {
        ui.show(&format!("The order {} was accepted by the bank.", payment(intent.reference())));
        // Only after the application has stored that fact in its own data.
        access.acknowledge(intent.id())?;
    }

    // 3. A challenge the user has not answered yet. It is in the store from
    //    before it was shown until its answer goes out.
    if let Some(pending) = access.pending_challenge() {
        ui.show(&format!(
            "The order {} ({:?}) is waiting for the user.",
            payment(pending.reference().as_ref()),
            pending.kind()
        ));
    }
    // A payment the application had begun and that is in none of the three
    // was not executed: never sent, declined or cancelled.
    Ok(access)
}

/// The application's own name of an order: the reference it gave the
/// operation (`CreditTransfer::with_reference`, examples/transfer.rs).
fn payment(reference: Option<&OrderRef>) -> &str {
    reference.map_or("without a reference", OrderRef::as_str)
}
```

For each payment the application had begun and not finished, the record gives one of four
answers, by reference: in doubt (the user checks the account), accepted (book it, then
`acknowledge`), waiting for the user (resume it), or none of these, which means it was not
executed and may be submitted again.

A pending challenge whose stored bytes are damaged cannot be shown or answered, but its order may
already be approved (decoupled, on the other device). Loading does not drop it: the challenge of an
order becomes an order in doubt (stage `Authorisation`, recorded at load time, with its reference
if that is still readable), and `access.damaged_challenge()` says what happened (kind, dialog, the
`StateError`, the id of the new intent). Tell the user; the repair is written with the next write.

A pending challenge is resumed like any other. The store already holds the next challenge if the
user has still not approved, and has dropped the answered one, so it cannot be answered twice.

```rust
/// Continues the transfer that was waiting for an approval when the last
/// run ended.
fn resume_transfer<T: Transport, S: Store>(
    access: &mut Access<T, S>,
    credentials: &Credentials,
    ui: &Ui,
) -> Result<(), AppError> {
    let Some(pending) = access.pending_challenge() else { return Ok(()) };
    if pending.kind() != OperationKind::CreditTransfer {
        return Ok(());
    }
    let reference = pending.reference(); // the application's name of the order
    let Ok(challenge) = pending.downcast::<CreditTransfer>() else {
        // Written by a newer version, or damaged: the order behind it is
        // never authorised, so dropping the challenge is safe.
        access.discard_challenge()?;
        return Ok(());
    };
    let resume = match challenge {
        Challenge::Decoupled(challenge) => challenge.poll(),
        // A TAN or payee challenge is shown again; see examples/challenges.rs.
        other => other.cancel(),
    };
    match access.resume(credentials, resume) {
        Ok(Step::Done(receipt)) => {
            access.end(credentials)?;
            ui.show_receipt(receipt.value(), receipt.feedback());
            // The receipt is valid even if the store could not be written.
            if receipt.diagnostics().iter().any(|diagnostic| matches!(diagnostic, Diagnostic::NotSaved(_))) {
                ui.show("could not save; will try again");
            }
            // The application has booked this order: the record need not keep it.
            let accepted = access.accepted_orders().iter().find(|order| order.reference() == reference.as_ref());
            if let Some(id) = accepted.map(|order| order.id()) {
                access.acknowledge(id)?;
            }
        }
        Ok(Step::Challenge(challenge)) => match challenge.not_sent() {
            // The answer did not leave the machine (no connection, or the
            // store could not record the intent first). Nothing is lost:
            // the same challenge is answered again.
            Some(reason) => ui.show(&format!("nothing was sent: {reason}")),
            // Still waiting: the new challenge is already in the store.
            None => ui.show("not approved yet"),
        },
        // The bank no longer knew the dialog and nothing was authorised.
        Err(Error::DialogGone(_)) => ui.offer_resubmit(),
        // The order may or may not have been executed. It is now listed in
        // `orders_in_doubt`, in this run and in every later one.
        Err(Error::InDoubt(_)) => ui.show("check the account before trying again"),
        Err(error) => return Err(error.into()),
    }
    Ok(())
}
```

Without a store the same is done with bytes the application kept (`kontofux-fints/examples/resume.rs`):

```rust
match Challenge::<CreditTransfer>::from_bytes(&store.load_pending()?)? {
    Challenge::Decoupled(c) => match access.resume(&credentials, c.poll()).await {
        Ok(Step::Done(receipt)) => {
            store.clear_pending()?;
            access.end(&credentials).await?;
            ui.show_receipt(receipt.value(), receipt.feedback());
        }
        // Still waiting for the approval: keep the new challenge.
        Ok(Step::Challenge(c)) => store.save_pending(&c.to_bytes())?,
        // The bank forgot the dialog; the user may have approved all the same.
        Err(Error::InDoubt(_)) => {
            store.clear_pending()?;
            ui.show("check the account before submitting again");
        }
        Err(error) => return Err(error.into()),
    },
    // The prompt is part of the stored bytes: show it again and go on as in examples/transfer.rs.
    other => ui.show(&format!("pending: {other:?}")),
}
```

A continuation is only as durable as the bank makes it. If the bank refused the answer to a TAN as
a whole, resuming fails with `Error::DialogGone`: nothing was authorised (a PIN change or a lock is
`Error::InDoubt` after 9800 alone, see "Electronic statements and the PIN"). Only where the codes
prove that the bank forgot the dialog and say nothing else (9800 alone, `DialogGone::dialog_unknown`)
do the drivers give the same answer in a new dialog, and only where the bank allows that; never
after 9000 "Status indifferent", which keeps the order in doubt, and never for a PIN change or a
lock, whose new dialog would open with a PIN the bank may no longer accept, or for lifting a lock,
whose PIN is locked. The
status request of a decoupled approval is different: the user approves on the other device, and
the order may have been executed meanwhile, so every outcome but its acceptance is
`Error::InDoubt` (`DoubtReason::StatusUnknown`).

## An order in doubt

One rule answers "what happened to my order" (`kontofux_fints::outcome::order_outcome`): `Ok(Done)`
is accepted, `Ok(Challenge)` awaits the user, `Err(Error::InDoubt(_))` may or may not have been
executed, and every other error means it was not executed (`Error::order_fate`).

When the connection breaks after an order (or the TAN for it, or the status request of an
approval) may have left, nobody knows whether the bank executed it. The call fails with
`Error::InDoubt` (`DoubtReason::NoAnswer`). **Do not send the order again.** There is no request
that finds out; the user checks the account. A call of the async driver whose future is dropped
while the order is on its way leaves the same: the order is listed with
`DoubtReason::Interrupted`.

The bank's answer can leave the same question open: 9000 "Status indifferent", no return code
that accepts the order, an answer that cannot be read, or a refused status request of an approval
the user may have given. The call fails with `Error::InDoubt` as well; `InDoubt::reason` and
`InDoubt::cause` say why, and the same rule applies. An order the bank refused as a whole, with
the message that carried it, was not executed: that is `Error::Rejected`, whose `dialog_ended()`
says that the dialog went with it. (A PIN change or a lock refused with nothing but 9800 is in
doubt: the bank may have executed it before it ended the dialog.) A refused TAN is
`Error::WrongTan` (`TanProblem`), a refused PIN `Error::WrongPin`, a locked access (also 3938 at
the login) `Error::AccessLocked`, and new login data (3072) `Error::NewLoginData`: never try the
same PIN again. `Error::remedy` names what the user interface should do for every error. An order in doubt can come with a refused PIN as well
(a refused status request, or the login of the new dialog a status request was repeated in):
`InDoubt::credentials_refusal` names it, `remedy()` is then that refusal's (`AskForPin`), and
`order_fate()` still says `InDoubt`: ask for the PIN **and** settle the order. So check
`order_fate()` first and `remedy()` second; matching on the remedy alone hides the order in doubt.

Every such order is listed in `orders_in_doubt` with the reason (`Intent::doubt`), with or
without a store. With a store this survives a crash as well: the driver wrote its intent before
sending, and whatever happened afterwards, the next run lists it. From `start` above:

```rust
// 1. Orders whose outcome nobody knows: a previous run sent one, or was
//    about to, and no definite answer was stored. Never send it again
//    on the strength of this alone.
let in_doubt: Vec<_> = access.orders_in_doubt().to_vec();
for intent in in_doubt {
    let order = intent.order();
    ui.show(&format!(
        "The order {} ({:?}, {:?}) from {} {} may or may not have been executed. Please check the account.",
        payment(intent.reference()),
        order.kind(),
        order.stage(),
        intent.recorded_at().date(),
        intent.recorded_at().time(),
    ));
    // Once the user has looked (here: at once), the entry is resolved.
    access.resolve(intent.id())?;
}
```

An entry can be a false alarm on the safe side (the process died before the request left, or
after the answer arrived but before it was stored). It is never the other way round: an order that
may have been executed is always listed, and one the bank accepted stays listed
(`accepted_orders`) until the application acknowledges it, so a crash right after the bank's
answer does not lose it either. [ARCHITECTURE.md §11.1](ARCHITECTURE.md) has the full table of
what is stored when and what a restart shows.

## Bank specifics

The library cannot be tested against real banks. What other implementations report about them is
built in where a general mechanism covers it, or as a rule of the quirk table
(`QuirkTable::builtin()`, ARCHITECTURE §14.2); the rest is for the application. Sources are other
projects' issues and documentation, read for behaviour only; dates are those of the report.

| Bank | Behaviour | What to do | Source |
|---|---|---|---|
| ING (50010517) | Read-only over FinTS with the PIN alone: 3920 names method 900, which only `HITANS` 1 describes; no `HKTAN` from version 6. Server `https://fints.ing.de/fints/` since 2024-07-13. | Nothing: `AccessState::uses_one_step()` is `true` after the synchronisation and every dialog runs with function 999 without `HKTAN`; no TAN method is chosen. | python-fints #108, PR #182 (2025-01-07); ING help page "FinTS/HBCI" (seen 2026-12-06) |
| ING | Refuses the anonymous dialog (9800, 9400). | Built-in rule `NoAnonymousDialog`: `fetch_bank_parameters` fails with `NotOffered::AnonymousDialog`; synchronise directly. | phpFinTS #567 (2026-06-14) |
| Consorsbank (76030080) | Balance and statements without `HKTAN` get 9075 although `HIPINS` exempts them. The user id is the account number plus a three-digit holder number; the short form gets 9942. | Built-in rule `AuthoriseAlways` for `HKSAL`, `HKKAZ`, `HKCAZ`. Any other bank that answers so is learned: the read is sent once more with `HKTAN`, and later ones carry it at once (`ObservedBehaviour::refused_without_authorisation`). | fints-client `docs/banks/consorsbank.md` (live 2026-11-16), GiroCrab |
| HypoVereinsbank | `HIPINS` of the anonymous dialog differs from the authenticated one; its web firewall filters on the User-Agent. | Learned as above; set a product-like User-Agent in `kontofux-fints-http`. | fints4k `FinTsJobExecutor.kt`; python-fints #213 |
| Sparkassen | Device recognition since 2024-10-07: 9391 "Neue Kundensystem-ID holen". | The engine forgets the system id; `Error::remedy()` is `Resynchronize`: synchronise, then log in again. | phpFinTS #458, python-fints #173; also sporadic at `HKIDN` (GiroCrab #1120, 2026-11-19) |
| Sparkassen (pushTAN 922/923, `HKTAN` 7) | The TAN medium name is required; a placeholder or unknown name is refused on `HKVVB` with 9050, 9800, 9955 "Die Gerätebezeichnung ist unbekannt"; "Alle Geräte" works in ISO 8859-1. | The engine forgets the refused medium; `Error::remedy()` is `ChooseTanMethod`: list the media, choose one, log in again. Names are sent in ISO 8859-1. | haben PR #1583 (2026-11-20), kontor PR #10 (2026-11-08), hbci4java #92 (2025-03), python-fints #173 (2024-10) |
| Sparkassen | Decoupled approval: `HITANS` 7 allows 180 status requests 1 s apart; 3956 while pending; the approved answer carries no 0030. | Nothing: the `HITANS` values bound the polling, an answer without 3956 ends it. | phpFinTS #412 (2024-04), GiroCrab #1641 (2026-11-27) |
| Sparkassen | VoP inline: 3091 with `HIVPP` holding the VoP-ID only, the push already started; one Sparkasse answers asynchronously (polling id, 3040 with touchdown, 3093). | 3091 or 0025 without a result is `PayeeStatus::NoDeviationReported` with the bank's text, not a verified match [Codes B.1, B.3]; the approval is polled; an asynchronous check is polled with polling id and touchdown. | GiroCrab #1120, #1507 (2026-11), python-fints #220 (2026-08), PR #223 (2026-12-06) |
| Sparkassen | A transfer without `HKVPP` (parameter data from before `HIVPPS`) gets 9050, 9076 "Namensabgleich erforderlich". | The engine asks for fresh parameter data with the next login; `Error::remedy()` is `Resynchronize`. | phpFinTS #477 (2025-10-06), #510 (2025-11-03) |
| Sparkassen | `HKKAZ` with more than 100 pending entries: two 3040 without touchdown ("zu viele vorgemerkte Umsätze"). | The reply carries `Diagnostic::Incomplete(CutWithoutContinuation)`; no paging. The facade's `pending_list()` is `Incomplete` where the answer named some. | phpFinTS #478 (2025-05) |
| Sparkassen | Statements reaching back beyond about 90 days need an approval (3955 on `HKKAZ`/`HKCAZ`, `HIPINS` J); `HICAZS` 1 keeps 450 days, `HIKAZS` 360. | Nothing: the read returns a challenge like an order. | phpFinTS #412 (2023, 2024-04), hbci4java `bpd-vop.txt` |
| Sparkassen | A one-step dialog (999) is refused with 9075 "Banking-Programm nicht PSD2-fähig"; `HKTAB` in the synchronisation gets 9010. | Nothing: TAN media are listed in a dialog of their own with `HKTAN` process 4 for `HKTAB`. | kontor PR #11 (2026-11-08), lib-fints PR #55 (2026-12-05), haben PR #1583 |
| Postbank, Deutsche Bank | No personalised dialog with function 999, so no 3920 before a method is chosen. | `AccessState::tan_methods()` lists the methods of the BPD, unconfirmed (`TanMethod::is_confirmed`); choose one, then synchronise. | hbci4java `AbstractPinTanPassport` |
| Deutsche Bank (BestSign) | `HKTAB` may be refused without a medium; devices are named `SO:<name>`. | Let the user type the medium name (`TanMediumName::new`). | GiroCrab, phpFinTS #488, python-fints #89 |
| comdirect | Eight bank codes; the wrong one gives 9210 with 9340, which looks like a wrong PIN. Lists `camt.052.001.02` and answers with `.08`. | Name both versions in `Statement::camt_schemas`. | fints-client `comdirect.md` (live 2026-11-17) |
| comdirect | `HISALS`/`HIKAZS` 5 only, `HICAZS` lists camt.052.001.02 twice; `HISPAS` national accounts `N`: national elements in `kti` get 3010. An explicit end date gets the warning 3010. | Nothing: version 5 is sent, `kti` carries IBAN and BIC only (an account needs its BIC: take it from `Accounts`), one camt version is named. | lib-fints PR #36 (2026-08), GiroCrab #807, fints-client `comdirect.md` |
| ING | `HISALS`/`HIKAZS` 5, `HIWPDS` 5 and 6; `HICAZS` since BPD 9 (2026-09). | Nothing: the versions are negotiated. | toolbox-for-firefly-iii #34 (2026-02), fints-rs #7 (2026-09) |
| Deutsche Bank, Postbank, norisbank, Consorsbank | `kti` with IBAN and BIC alone gets 9210/9010 "Angaben zur nationalen Kontoverbindung erforderlich"; Deutsche Bank offers `HICDBS`/`HICDLS` 2 only and `HITABS` 2 and 4. | Nothing where `HISPAS` allows national accounts: `kti` carries both forms. `HKCDB`/`HKCDL` 2 and `HKTAB` 4 are sent. | python-fints PR #229 (2026-10), GiroCrab PR #1972, #399 (2026-11), phpFinTS #488 (2025-08) |
| Kreissparkasse (one report) | `HKEKA` with Kontoauszugsformat 3 (PDF) is refused with 9010. | Nothing built in: `ElectronicStatements::pdf` sends `HKEKP` where the bank offers it and `HKEKA` format 3 only otherwise, so the refusal is `Error::Rejected`; offer `ElectronicStatements::mt940` or `camt` where the bank lists them. Unverified beyond the single report. | GiroCrab #2575 |
| Sparkassen | `HIWDUS` 4, `HIKAZS` 4/5, `HITABS` 2 to 4, `HITAUS`/`HIMTFS`/`HITMLS` 1 only. | Nothing: the versions are negotiated; `HKTAU` 1 sends no card kind (refused), account or validity, `HKMTF` 1 takes an activation code of at most 8 characters. | hbci4java `bpd-vop.txt` (2025-10), GiroCrab #2084 (2026-11) |
| every bank | "Speicherzeitraum": an older start is cut (Consorsbank 3997) or refused (Deutsche Bank 9210); an end of today cuts entries of the next business day. | The facade's `transactions` keeps the start within `Capabilities::statement_retention_days` and leaves the end open (`Period::within`, `Transactions::period`), unless it is named on purpose (`Period::through`); with the core, do the same. | GiroCrab #1570, #1627; phpFinTS #488 |
| Atruvia, Deutsche Bank | pain.001: a real date in `ReqdExctnDt` of a plain transfer and an agent `Othr/NOTPROVIDED` are refused; Hamburger Sparkasse may confirm a transfer with 0010 alone. | Give the debtor's real BIC. An order sent with `HKTAN` whose answer accepts neither the order's segment nor the `HKTAN` is in doubt (`DoubtReason::AnswerOpen`): the user checks the account. | python-fints #220, phpFinTS #562 |

Also for every bank: show `Reply::bank_messages` (`HIKIM`) of a login, where banks announce the end
of a TAN method; parameter data older than `Setup::max_parameter_age_days` (7) are fetched again,
and `refresh_parameters()` asks for them at once; a challenge text that starts with `CHLGUC` carries
HHD 1.3 data (`sca::EmbeddedChallenge::split`). `kontofux-fints-http` sends
`text/plain; charset=US-ASCII` where other clients send `text/plain`; no bank is known to mind.

## Your own transport or store

An async application writes its transport on its HTTP client, and an application with a database
its store. The library cannot check either from above, so both have a contract (`transport` and
`store` module docs) and a check in `kontofux-fints-testkit` to run in the implementation's own
tests:

- A transport sends each request **at most once** (switch off the client's retries, also on a
  reset pooled connection and for HTTP/2 or 0-RTT), follows **no redirect** (a 3xx is
  `Kind::Status`), uses `https` only with certificate validation and **no proxy from the
  environment** (with `reqwest`: `.redirect(Policy::none())`, `.no_proxy()`, `.https_only(true)`),
  reports `Delivery::NotSent` only when no byte of the request left, and bounds time and size.
  `contract::transport_contract(make)` (blocking) or `transport_contract_async(make)` (await it in
  your runtime), feature `transport-contract`: `make` builds your transport for the given
  `Endpoint`, trusting its test root certificate only.
- A store is a compare-and-swap register per access, atomic, and durable as each write's
  `store::Durability` asks (`Required` before an order and for what the application asks for;
  `BestEffort` may be lost in a crash, which leaves an order in doubt rather than lost).
  `contract::store_contract(open)` or `store_contract_async(open)`: every `open()` must reach the
  same backing storage (a temporary directory, a test database).
- A blocking transport that can be interrupted overrides `Transport::round_trip_cancellable` and
  reports `Kind::Cancelled` with the delivery rule above (the default only refuses to start once
  the token is cancelled).

Both return the first broken rule as a `Violation`.

## Where to go from here

- `cargo doc --open` in any of the crates: the contract of every public item.
- [ARCHITECTURE.md](ARCHITECTURE.md): the design rationale; §10 challenges, §11.1 storage, §12.2 the
  drivers, §14 deviations and quirks, §16.1 the crates, §19 what is built and what is open.
- [API.md](API.md): which parts of the crates are stable API and the target application
  interface.
- Every example runs its whole flow offline against the mock bank and prints what happened:
  `cargo run -p kontofux-fints --example challenges` (also `setup`, `statement`, `transfer`,
  `resume`, `store`, `securities`, `services`),
  `cargo run -p kontofux-fints-banking --example banking-read`,
  `cargo run -p kontofux-fints-banking --features directory --example banking-setup`,
  `cargo run -p kontofux-fints-keys --example keyfile` (a key file against the mock bank).

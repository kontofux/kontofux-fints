//! Return codes with their scope and text, and what they say about an order.

use std::fmt;

use super::{Class, ReturnCode};
use crate::types::ElementRef;

/// What a return code refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Scope {
    /// The whole message (`HIRMG`).
    Message,
    /// One segment of the customer message (`HIRMS`).
    Segment {
        /// The number of that segment in the customer message.
        number: u16,
    },
}

/// **Unstable:** not covered by semver (docs/API.md §2).
///
/// What the return codes of one bank message say about one segment of the
/// customer message (Formals B.7.5.2 "Reaktionsvorschriften").
///
/// The rules, in this order:
///
/// 1. 9000 ("Status indifferent") for the segment or for the whole message:
///    [`Verdict::Indeterminate`]. The order may have been executed and must
///    not be sent again (Formals B.7.5.2).
/// 2. A class-9 code for the segment: [`Verdict::Rejected`].
/// 3. A class-9 code for the whole message other than 9050 ("Teilweise
///    fehlerhaft", Codes B.4): the message was rejected, and every segment
///    with it ([`Verdict::Rejected`]). 9050 only says that some segment
///    failed; the segments' own codes tell which.
/// 4. 9050 for the whole message and no code for the segment:
///    [`Verdict::Indeterminate`]. The bank said that some order failed
///    without saying which; guessing either way could hide a failed payment
///    or invite a duplicate.
/// 5. Otherwise [`Verdict::Accepted`]: success and warning codes accept the
///    order (combinations 1 to 4 of the table), and a segment without codes
///    of its own takes those of the message ("Zu nachgeordneten
///    syntaktischen Einheiten brauchen keine Meldungen rückgemeldet werden,
///    falls deren Code derselbe ist wie der der übergeordneten").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Verdict {
    /// The bank accepted the order of the segment.
    Accepted,
    /// The bank rejected the order of the segment.
    Rejected,
    /// Whether the order was processed is unknown: the bank says so (9000),
    /// or it reported a failure without naming the segment (9050 alone).
    Indeterminate,
}

/// One return code with everything the bank sent along.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Feedback {
    code: ReturnCode,
    scope: Scope,
    element: Option<ElementRef>,
    text: String,
    parameters: Vec<String>,
}

impl Feedback {
    /// A return code with the bank's text.
    pub fn new(code: ReturnCode, scope: Scope, text: impl Into<String>) -> Self {
        Self { code, scope, element: None, text: text.into(), parameters: Vec::new() }
    }

    /// Adds the data element the code refers to ("Bezugsdatenelement").
    pub fn with_element(mut self, element: ElementRef) -> Self {
        self.element = Some(element);
        self
    }

    /// Adds the return parameters ("Rückmeldungsparameter").
    pub fn with_parameters(mut self, parameters: Vec<String>) -> Self {
        self.parameters = parameters;
        self
    }

    /// The code.
    pub fn code(&self) -> ReturnCode {
        self.code
    }

    /// Whether the code refers to the message or to one segment.
    pub fn scope(&self) -> Scope {
        self.scope
    }

    /// The data element the code refers to, if the bank named one.
    pub fn element(&self) -> Option<ElementRef> {
        self.element
    }

    /// The bank's wording. It is meant for the user and should be shown
    /// unaltered, together with the code.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The return parameters, for example a touchdown point for code 3040.
    pub fn parameters(&self) -> &[String] {
        &self.parameters
    }
}

impl fmt::Display for Feedback {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.code, self.text)
    }
}

/// All return codes of one bank message, in wire order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FeedbackSet {
    items: Vec<Feedback>,
}

impl FeedbackSet {
    /// No return codes.
    pub fn new() -> Self {
        Self::default()
    }

    /// Every return code, in the order the bank sent them.
    pub fn iter(&self) -> std::slice::Iter<'_, Feedback> {
        self.items.iter()
    }

    /// The number of return codes.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Whether the bank sent no return code at all.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The return codes of class [`Class::Error`].
    pub fn errors(&self) -> impl Iterator<Item = &Feedback> {
        self.of_class(Class::Error)
    }

    /// The return codes of class [`Class::Warning`].
    pub fn warnings(&self) -> impl Iterator<Item = &Feedback> {
        self.of_class(Class::Warning)
    }

    /// The return codes of one class.
    pub fn of_class(&self, class: Class) -> impl Iterator<Item = &Feedback> {
        self.items.iter().filter(move |feedback| feedback.code.class() == class)
    }

    /// The return codes that refer to the customer segment with this number.
    pub fn for_segment(&self, number: u16) -> impl Iterator<Item = &Feedback> {
        self.items.iter().filter(move |feedback| feedback.scope == Scope::Segment { number })
    }

    /// The first occurrence of `code`.
    pub fn find(&self, code: ReturnCode) -> Option<&Feedback> {
        self.items.iter().find(|feedback| feedback.code == code)
    }

    /// Whether `code` occurs.
    pub fn contains(&self, code: ReturnCode) -> bool {
        self.find(code).is_some()
    }

    /// Whether any return code is an error.
    pub fn has_errors(&self) -> bool {
        self.errors().next().is_some()
    }

    protocol_fn! {
        /// **Unstable:** not covered by semver (docs/API.md §2).
        ///
        /// What the codes say about the customer segment with this number, by
        /// the rules of [`Verdict`] (Formals B.7.5.2), in their order.
        fn verdict(&self, segment: u16) -> Verdict {
            let codes = Codes::of(self, segment);
            if codes.indeterminate() {
                Verdict::Indeterminate
            } else if codes.own_class(Class::Error) || codes.message_refused() {
                Verdict::Rejected
            } else if codes.own.is_empty() && codes.partly_faulty() {
                Verdict::Indeterminate
            } else {
                Verdict::Accepted
            }
        }
    }

    protocol_fn! {
        /// **Unstable:** not covered by semver (docs/API.md §2).
        ///
        /// What the codes say about the order of the customer segment with this
        /// number, by the rules of [`Verdict`] made strict where an order would
        /// otherwise count as executed without the bank saying so
        /// (Formals B.7.5.2: "Pro Auftrag (Segment) muss im Erfolgsfall genau
        /// eine Erfolgsmeldung ... eingestellt werden"; a warning alone leaves
        /// the status "nicht eindeutig bestimmbar"):
        ///
        /// 1. 9000 for the segment or the message: [`Verdict::Indeterminate`].
        /// 2. A class-9 code for the segment: [`Verdict::Rejected`].
        /// 3. A success or warning code for the segment: [`Verdict::Accepted`],
        ///    unless a refusal of the whole message (rule 4) contradicts it
        ///    ([`Verdict::Indeterminate`]). The codes that ask for an
        ///    authorisation or void one never accept an order: 0030, 3955,
        ///    3956 and 3945 [PINTAN B.6.1; Codes B.1, B.3]; nor do those of
        ///    the payee check (0025, 3090 to 3095 [VOP E.8.1]) and 3040.
        /// 4. No code for the segment: a class-9 code for the message, without
        ///    9050 "Teilweise fehlerhaft" (which says that some part was
        ///    processed), rejected the message with the order
        ///    ([`Verdict::Rejected`]); a success code for a message without any
        ///    error is the order's too ("Zu nachgeordneten syntaktischen
        ///    Einheiten brauchen keine Meldungen rückgemeldet werden");
        ///    anything else, 9050 or warnings alone or no code at all, is
        ///    [`Verdict::Indeterminate`].
        fn order_verdict(&self, segment: u16) -> Verdict {
            let codes = Codes::of(self, segment);
            if codes.indeterminate() {
                Verdict::Indeterminate
            } else if codes.own_class(Class::Error) {
                Verdict::Rejected
            } else if codes.own_acceptance() {
                if codes.message_refused() { Verdict::Indeterminate } else { Verdict::Accepted }
            } else if codes.message_refused() {
                Verdict::Rejected
            } else if codes.message_class(Class::Success) && !self.has_errors() {
                Verdict::Accepted
            } else {
                Verdict::Indeterminate
            }
        }
    }

    /// Whether the codes of the customer segment `segment` itself accept its
    /// order: a success or warning code other than those that ask for an
    /// authorisation or void one (rule 3 of
    /// [`FeedbackSet::order_verdict`]).
    pub(crate) fn accepts(&self, segment: u16) -> bool {
        Codes::of(self, segment).own_acceptance()
    }

    /// Whether one success code (class 0) for `segment` accepts it: the
    /// acceptance of [`FeedbackSet::accepts`] without warnings, which alone
    /// accept nothing beside `HKTAN` [Formals B.7.5.2].
    pub(crate) fn succeeds(&self, segment: u16) -> bool {
        self.for_segment(segment).any(|item| item.code.class() == Class::Success && !never_accepts(item.code))
    }

    /// Whether one success code for `segment` is about the order itself: as
    /// [`FeedbackSet::succeeds`], but the TAN, the approval or the PIN being
    /// valid says nothing of the order (0090, 0900, 0901 [Codes B.2]).
    pub(crate) fn order_succeeds(&self, segment: u16) -> bool {
        let of_order = |code: ReturnCode| !never_accepts(code) && !matches!(code.get(), 90 | 900 | 901);
        self.for_segment(segment).any(|item| item.code.class() == Class::Success && of_order(item.code))
    }

    /// Whether an answer to `segments` that lists nothing, and does not say
    /// 3010, says by its success that there is nothing: a success code of
    /// one of them ([`FeedbackSet::order_succeeds`]) without a warning
    /// beside it that only a part was done (3000), that there is more (3080)
    /// or that an approval is open or void; or, where the bank has no code for any of them, one
    /// for the message without such a code anywhere. A warning alone never
    /// says it.
    pub(crate) fn lists_none(&self, segments: &[u16]) -> bool {
        let approval = [ReturnCode::DECOUPLED_REQUESTED, ReturnCode::DECOUPLED_PENDING, ReturnCode::APPROVAL_VOID];
        let open = |item: &Feedback| not_all(item.code) || approval.contains(&item.code);
        if segments.iter().any(|number| self.for_segment(*number).next().is_some()) {
            return segments.iter().any(|number| self.order_succeeds(*number) && !self.for_segment(*number).any(open));
        }
        let received = |item: &Feedback| item.scope == Scope::Message && item.code.class() == Class::Success;
        self.iter().any(received) && !self.iter().any(|item| not_all(item.code) || item.code.is_about_authorisation())
    }

    /// Whether the bank says, for one of `segments` or for the message, that
    /// its answer is not all there is ([`not_all`]).
    pub(crate) fn says_not_all(&self, segments: &[u16]) -> bool {
        let ours = |scope: Scope| match scope {
            Scope::Segment { number } => segments.contains(&number),
            Scope::Message => true,
        };
        self.iter().any(|item| not_all(item.code) && ours(item.scope))
    }

    /// Appends one return code.
    pub fn push(&mut self, feedback: Feedback) {
        self.items.push(feedback);
    }
}

impl FromIterator<Feedback> for FeedbackSet {
    fn from_iter<I: IntoIterator<Item = Feedback>>(iter: I) -> Self {
        Self { items: iter.into_iter().collect() }
    }
}

impl<'a> IntoIterator for &'a FeedbackSet {
    type Item = &'a Feedback;
    type IntoIter = std::slice::Iter<'a, Feedback>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl IntoIterator for FeedbackSet {
    type Item = Feedback;
    type IntoIter = std::vec::IntoIter<Feedback>;

    fn into_iter(self) -> Self::IntoIter {
        self.items.into_iter()
    }
}

/// The codes for one segment and for the message, as the verdicts read them.
struct Codes<'a> {
    own: Vec<&'a Feedback>,
    message: Vec<&'a Feedback>,
}

impl<'a> Codes<'a> {
    fn of(set: &'a FeedbackSet, segment: u16) -> Self {
        Self {
            own: set.for_segment(segment).collect(),
            message: set.items.iter().filter(|feedback| feedback.scope == Scope::Message).collect(),
        }
    }

    /// Rule 1: 9000 for the segment or the message.
    fn indeterminate(&self) -> bool {
        self.own.iter().chain(&self.message).any(|feedback| feedback.code == ReturnCode::STATUS_INDETERMINATE)
    }

    fn own_class(&self, class: Class) -> bool {
        self.own.iter().any(|feedback| feedback.code.class() == class)
    }

    fn message_class(&self, class: Class) -> bool {
        self.message.iter().any(|feedback| feedback.code.class() == class)
    }

    /// 9050 for the message: some part of it was processed.
    fn partly_faulty(&self) -> bool {
        self.message.iter().any(|feedback| feedback.code == ReturnCode::PARTLY_FAULTY)
    }

    /// A class-9 code for the message other than 9050, which then only says
    /// that some order failed: the message was refused as a whole.
    fn message_refused(&self) -> bool {
        !self.partly_faulty() && self.message_class(Class::Error)
    }

    /// Rule 3 of `order_verdict`: a success or warning code of the segment
    /// that is not about an authorisation, a payee check or a continuation.
    fn own_acceptance(&self) -> bool {
        self.own.iter().any(|feedback| {
            matches!(feedback.code.class(), Class::Success | Class::Warning) && !never_accepts(feedback.code)
        })
    }
}

/// The warnings that an answer is not all there is, without a point to
/// continue from: 3000 "Auftrag nur teilweise ausgeführt" and 3080 "Es
/// liegen weitere Informationen vor" [Codes B.3]. (3040 names the point;
/// 3060 only says that a part of the message has warnings.)
fn not_all(code: ReturnCode) -> bool {
    matches!(code.get(), 3000 | 3080)
}

/// The codes that never accept an order, wherever the bank puts them: those
/// that ask for an authorisation or void one (0030, 3955, 3956, 3945
/// [PINTAN B.6.1; Codes B.1, B.3]), the payee check's (0025, 3090–3095
/// [VOP E.8.1]; banks misplace codes) and the
/// continuation 3040 [Formals B.6.3].
fn never_accepts(code: ReturnCode) -> bool {
    let payee = (ReturnCode::PAYEE_RESULT.get()..=ReturnCode::NO_PAYEE_RESULT.get()).contains(&code.get());
    code.is_about_authorisation() || payee || code == ReturnCode::PAYEE_MATCH || code == ReturnCode::TOUCHDOWN
}

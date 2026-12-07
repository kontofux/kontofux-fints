//! Return codes: everything a bank says about a message and its segments.
//!
//! Every entry of every `HIRMG` (codes for the whole message) and `HIRMS`
//! (codes for one segment) is kept and reachable (Formals B.7.2, B.7.3).
//! Nothing is filtered, merged or reduced to a boolean: a [`Reply`] and an
//! error both carry the complete [`FeedbackSet`]. The standard asks customer
//! products to show the bank's text in full, together with the numeric code.

mod code;
mod reply;
mod set;

pub use self::code::{Class, Known, ReturnCode};
pub use self::reply::{BankMessage, Diagnostic, EndFailure, Incomplete, Rejection, Reply};
#[cfg(feature = "unstable-protocol")]
#[cfg_attr(docsrs, doc(cfg(feature = "unstable-protocol")))]
pub use self::set::Verdict;
#[cfg(not(feature = "unstable-protocol"))]
pub(crate) use self::set::Verdict;
pub use self::set::{Feedback, FeedbackSet, Scope};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ElementRef;

    fn code(value: u16) -> ReturnCode {
        ReturnCode::new(value).unwrap()
    }

    #[test]
    fn the_first_digit_gives_the_class() {
        let cases = [
            (10, Class::Success),
            (999, Class::Success),
            (1040, Class::Info),
            (3040, Class::Warning),
            (3999, Class::Warning),
            (9000, Class::Error),
            (9999, Class::Error),
            (2000, Class::Unknown),
            (4711, Class::Unknown),
        ];
        for (value, class) in cases {
            assert_eq!(code(value).class(), class, "{value}");
        }
        assert!(ReturnCode::new(10_000).is_err());
    }

    #[test]
    fn codes_print_with_four_digits() {
        assert_eq!(ReturnCode::SCA_REQUIRED.to_string(), "0030");
        assert_eq!(ReturnCode::TAN_METHODS.to_string(), "3920");
    }

    #[test]
    fn well_known_codes_have_a_typed_meaning_and_others_do_not() {
        assert_eq!(code(3040).known(), Some(Known::Touchdown));
        assert_eq!(code(30).known(), Some(Known::ScaRequired));
        assert_eq!(code(3956).known(), Some(Known::DecoupledPending));
        assert_eq!(code(3945).known(), Some(Known::ApprovalVoid));
        assert_eq!(code(9210).known(), None);
    }

    fn sample() -> FeedbackSet {
        [
            Feedback::new(code(3060), Scope::Message, "Teilweise liegen Warnungen vor"),
            Feedback::new(code(20), Scope::Segment { number: 3 }, "Auftrag ausgeführt"),
            Feedback::new(code(3040), Scope::Segment { number: 4 }, "Es liegen weitere Informationen vor")
                .with_parameters(vec!["AUFSETZ1".to_owned()]),
            Feedback::new(code(9210), Scope::Segment { number: 5 }, "Auftrag abgelehnt")
                .with_element(ElementRef { element: 2, group_element: Some(1) }),
        ]
        .into_iter()
        .collect()
    }

    #[test]
    fn a_set_keeps_every_code_in_order_and_answers_queries() {
        let set = sample();
        assert_eq!(set.len(), 4);
        assert_eq!(set.iter().map(|f| f.code().get()).collect::<Vec<_>>(), [3060, 20, 3040, 9210]);
        assert_eq!(set.warnings().count(), 2);
        assert_eq!(set.errors().map(Feedback::text).collect::<Vec<_>>(), ["Auftrag abgelehnt"]);
        assert!(set.has_errors());
        assert_eq!(set.for_segment(4).count(), 1);
        assert_eq!(set.find(ReturnCode::TOUCHDOWN).unwrap().parameters(), ["AUFSETZ1"]);
        assert_eq!(set.find(code(9210)).unwrap().element(), Some(ElementRef { element: 2, group_element: Some(1) }));
        assert!(!set.contains(ReturnCode::SCA_REQUIRED));
        assert!(FeedbackSet::new().is_empty());
    }

    #[test]
    fn a_rejection_names_the_errors() {
        let rejection = Rejection::new(sample(), Vec::new());
        assert_eq!(rejection.to_string(), "the bank rejected the order: 9210 Auftrag abgelehnt");
    }

    #[test]
    fn mapping_a_reply_keeps_what_the_bank_said() {
        let reply = Reply::new(2).with_feedback(sample()).map(|n| n * 21);
        assert_eq!(reply.value, 42);
        assert_eq!(reply.feedback.len(), 4);
        assert!(reply.touchdown.is_none());
    }
}

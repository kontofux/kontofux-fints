//! What becomes of an instant payment at the mock bank
//! [Messages C.10.2.9].

/// How the mock bank settles an instant payment (`HKIPZ`, `HKIPM`) once it
/// is authorised.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum InstantOutcome {
    /// The money is available to the payee at once: `HIIPZ` with status 7.
    Executed,
    /// The payment is not final when the bank answers: `HIIPZ` with status
    /// 3 and return code 3045 ("query the status"); the first `queries`
    /// status queries (`HKIPS`) answer the same, the next one status 7
    /// [Messages C.10.2.9.2].
    Pending {
        /// How many status queries answer "in process".
        queries: u32,
    },
    /// The payee's bank takes no instant payments. If the request allows
    /// conversion ("Umwandlung nach SEPA-Überweisung zulässig" = J) the bank
    /// executes a standard credit transfer and answers 3270; otherwise it
    /// declines with 9210 and executes nothing [Messages C.10.2.9.1.2].
    NotReachable,
}

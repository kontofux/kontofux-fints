//! The pain.002 reader (ISO 20022 payment status report, with the results of
//! Verification of Payee): never panics, its diagnostics stay within
//! `Limits`, and every status gives back the code it was read from.
#![no_main]

use kontofux_fints_formats::pain002::{self, Status};
use kontofux_fints_fuzz::formats::{check_diagnostics, limits};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let limits = limits();
    if let Ok(read) = pain002::read(data, &limits) {
        check_diagnostics(&read, &limits);
        let report = &read.value;
        let blocks = report.payment_information();
        let numbers = blocks.iter().flat_map(|block| block.transactions_per_status());
        let numbers = report.transactions_per_status().iter().chain(numbers).map(|(status, _)| status);
        let statuses = report.group_status().into_iter().chain(report.transactions().iter().map(|item| item.status()));
        let statuses = statuses.chain(numbers);
        for status in statuses {
            assert_eq!(&Status::from_code(status.code()), status, "a status does not keep its code");
        }
        assert!(!(report.has_doubtful_numbers() && read.is_clean()), "a doubtful number is not reported");
    }
});

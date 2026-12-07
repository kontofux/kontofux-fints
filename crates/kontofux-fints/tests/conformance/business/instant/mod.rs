//! [Messages C.10.2.9.1] SEPA-Instant Payment Zahlung (HKIPZ, HIIPZ,
//! HIIPZS) and [C.10.3.5.1] SEPA-Instant Payment Sammelzahlung (HKIPM,
//! HIIPM, HIIPMS), versions 1 and 2: the identifier table, the code lists
//! and the families here, each transaction in its own module.

mod batch;
mod single;
mod status;

use kontofux_fints::v3::segment::business::instant::{
    CancellationCode, HiipmV1, HiipmV2, HiipmsV1, HiipmsV2, HiipzV1, HiipzV2, HiipzsV1, HiipzsV2, HkipmV1, HkipmV2,
    HkipzV1, HkipzV2, SepaOrderStatus,
};
use kontofux_fints::v3::segment::business::instant::{Hiipm, Hiipms, Hiipz, Hiipzs, Hkipm, Hkipz};
use kontofux_fints::v3::segment::{Family, Role, Segment};

use super::transfer::payments::assert_rows;
use super::values::segment_row;

#[test]
fn the_segments_have_the_identifier_version_and_kind_of_their_tables() {
    // [Messages C.10.2.9.1.1, C.10.2.9.1.2, C.10.3.5.1.1, C.10.3.5.1.2]
    // "Kennung", "Version", "Sender".
    assert_rows(&[
        (segment_row::<HkipzV1>(), "HKIPZ", 1, Role::Request),
        (segment_row::<HiipzV1>(), "HIIPZ", 1, Role::Response),
        (segment_row::<HiipzsV1>(), "HIIPZS", 1, Role::Parameter),
        (segment_row::<HkipzV2>(), "HKIPZ", 2, Role::Request),
        (segment_row::<HiipzV2>(), "HIIPZ", 2, Role::Response),
        (segment_row::<HiipzsV2>(), "HIIPZS", 2, Role::Parameter),
        (segment_row::<HkipmV1>(), "HKIPM", 1, Role::Request),
        (segment_row::<HiipmV1>(), "HIIPM", 1, Role::Response),
        (segment_row::<HiipmsV1>(), "HIIPMS", 1, Role::Parameter),
        (segment_row::<HkipmV2>(), "HKIPM", 2, Role::Request),
        (segment_row::<HiipmV2>(), "HIIPM", 2, Role::Response),
        (segment_row::<HiipmsV2>(), "HIIPMS", 2, Role::Parameter),
    ]);
}

#[test]
fn the_sepa_c_code_has_the_values_of_its_version_2() {
    // [Messages D "SEPA-C-Code", version 2] 1 Reversal, 2 Revocation,
    // 3 Delete, 4 Recall.
    use CancellationCode::{Delete, Recall, Reversal, Revocation};
    assert_eq!(CancellationCode::CODES, [(Reversal, "1"), (Revocation, "2"), (Delete, "3"), (Recall, "4")]);
}

#[test]
fn the_order_status_has_the_values_of_its_version_2() {
    // [Messages D "Status SEPA-Auftrag", version 2] 1 to 9.
    use SepaOrderStatus::{
        Executed, Failed, InProgress, ProcessedByCreditor, RTransaction, RejectedByFirstAgent, RejectedByPayeeBank,
        RejectedByPayerBank, Scheduled,
    };
    let expected = [
        (Scheduled, "1"),
        (RejectedByFirstAgent, "2"),
        (InProgress, "3"),
        (ProcessedByCreditor, "4"),
        (RTransaction, "5"),
        (Failed, "6"),
        (Executed, "7"),
        (RejectedByPayerBank, "8"),
        (RejectedByPayeeBank, "9"),
    ];
    assert_eq!(SepaOrderStatus::CODES, expected);
}

#[test]
fn the_families_name_the_implemented_versions() {
    // [Messages E.1] versions 1 and 2 of all six segments.
    assert_eq!((Hkipz::ID, Hkipz::IMPLEMENTED), (HkipzV2::ID, [1, 2].as_slice()));
    assert_eq!((Hiipz::ID, Hiipz::IMPLEMENTED), (HiipzV2::ID, [1, 2].as_slice()));
    assert_eq!((Hiipzs::ID, Hiipzs::IMPLEMENTED), (HiipzsV2::ID, [1, 2].as_slice()));
    assert_eq!((Hkipm::ID, Hkipm::IMPLEMENTED), (HkipmV2::ID, [1, 2].as_slice()));
    assert_eq!((Hiipm::ID, Hiipm::IMPLEMENTED), (HiipmV2::ID, [1, 2].as_slice()));
    assert_eq!((Hiipms::ID, Hiipms::IMPLEMENTED), (HiipmsV2::ID, [1, 2].as_slice()));
}

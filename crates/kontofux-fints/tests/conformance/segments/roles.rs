//! Identifier, version and kind of every segment type, as in the "Format"
//! block of its specification ("Kennung", "Version", "Segmentart").

use kontofux_fints::v3::segment::{
    HibpaV3, HikimV2, HikomV4, HipinsV1, HirmgV2, HirmsV2, HishvV3, HisynV4, HitabV5, HitabsV5, HitanV6, HitanV7,
    HitansV6, HitansV7, HiupaV4, HiupdV6, HkendV1, HkidnV2, HksynV3, HktabV5, HktanV6, HktanV7, HkvvbV3, HnhbkV3,
    HnhbsV1, HnshaV2, HnshkV4, HnvsdV1, HnvskV3, Role, Segment,
};

fn row<S: Segment>() -> (String, u16, Role) {
    (S::ID.as_str().to_owned(), S::VERSION, S::ROLE)
}

#[test]
fn every_segment_has_the_identifier_version_and_kind_of_its_table() {
    let rows = [
        (row::<HnhbkV3>(), "HNHBK", 3, Role::Admin),       // Formals B.5.2
        (row::<HnhbsV1>(), "HNHBS", 1, Role::Admin),       // Formals B.5.3
        (row::<HirmgV2>(), "HIRMG", 2, Role::Admin),       // Formals B.7.2
        (row::<HirmsV2>(), "HIRMS", 2, Role::Admin),       // Formals B.7.3
        (row::<HkidnV2>(), "HKIDN", 2, Role::Admin),       // Formals C.3.1.2
        (row::<HkvvbV3>(), "HKVVB", 3, Role::Admin),       // Formals C.3.1.3
        (row::<HkendV1>(), "HKEND", 1, Role::Admin),       // Formals C.4.2.2
        (row::<HksynV3>(), "HKSYN", 3, Role::Admin),       // Formals C.8.1.2
        (row::<HisynV4>(), "HISYN", 4, Role::Admin),       // Formals C.8.2.2
        (row::<HibpaV3>(), "HIBPA", 3, Role::Admin),       // Formals D.2
        (row::<HikomV4>(), "HIKOM", 4, Role::Admin),       // Formals D.3, I.5
        (row::<HiupaV4>(), "HIUPA", 4, Role::Admin),       // Formals E.2
        (row::<HiupdV6>(), "HIUPD", 6, Role::Admin),       // Formals E.3
        (row::<HnshkV4>(), "HNSHK", 4, Role::Admin),       // HBCI B.5.1
        (row::<HnshaV2>(), "HNSHA", 2, Role::Admin),       // HBCI B.5.2
        (row::<HnvskV3>(), "HNVSK", 3, Role::Admin),       // HBCI B.5.3
        (row::<HnvsdV1>(), "HNVSD", 1, Role::Admin),       // HBCI B.5.4
        (row::<HipinsV1>(), "HIPINS", 1, Role::Parameter), // PINTAN B.8.1
        (row::<HktanV6>(), "HKTAN", 6, Role::Request),     // PINTAN B.5.1 a)
        (row::<HitanV6>(), "HITAN", 6, Role::Response),    // PINTAN B.5.1 b)
        (row::<HitansV6>(), "HITANS", 6, Role::Parameter), // PINTAN B.5.1 c)
        (row::<HktanV7>(), "HKTAN", 7, Role::Request),     // PINTAN B.5.2 a)
        (row::<HitanV7>(), "HITAN", 7, Role::Response),    // PINTAN B.5.2 b)
        (row::<HitansV7>(), "HITANS", 7, Role::Parameter), // PINTAN B.5.2 c)
        (row::<HktabV5>(), "HKTAB", 5, Role::Request),     // PINTAN C.3.1.1 a)
        (row::<HitabV5>(), "HITAB", 5, Role::Response),    // PINTAN C.3.1.1 b)
        (row::<HitabsV5>(), "HITABS", 5, Role::Parameter), // PINTAN C.3.1.1 c)
        (row::<HishvV3>(), "HISHV", 3, Role::Admin),       // Formals D.4
        (row::<HikimV2>(), "HIKIM", 2, Role::Admin),       // Formals C.3.2.5
    ];
    for ((id, version, role), expected_id, expected_version, expected_role) in rows {
        assert_eq!((id.as_str(), version, role), (expected_id, expected_version, expected_role));
    }
}

//! SEPA-Daueraufträge (SEPA standing orders) [Messages C.10.2.3]: create,
//! change, list and delete a standing order the bank runs.
//!
//! | Module | Transaction | Segments | Source |
//! |---|---|---|---|
//! | [`create`] | SEPA-Dauerauftragseinrichtung | HKCDE, HICDE, HICDES | Messages C.10.2.3.1 |
//! | [`modify`] | SEPA-Dauerauftragsänderung | HKCDN, HICDN, HICDNS | Messages C.10.2.3.2 |
//! | [`list`] | SEPA-Dauerauftragsbestand abrufen | HKCDB, HICDB, HICDBS | Messages C.10.2.3.4, CR0540 A.1.1.1.4 |
//! | [`suspend`] | SEPA-Dauerauftragsaussetzung | HKCDU, HICDU, HICDUS | Messages C.10.2.3.3 |
//! | [`delete`] | SEPA-Dauerauftragslöschung | HKCDL, HICDLS (no HICDL) | Messages C.10.2.3.6, CR0540 A.1.1.1.6 |
//! | [`details`] | the groups Dauerauftragdetails and Aussetzung | | Messages D |
//! | [`allowed`] | the schedules a bank allows (Turnus, Ausführungstage) | | Messages D |
//!
//! # Versions
//!
//! The 2022 document has every segment in version 1 only [Messages E.1].
//! The change request for instant standing orders (\[CR0540\] Anlage 1,
//! A.1.1.1.4 and A.1.1.1.6) adds HKCDB, HICDB, HICDBS, HKCDL and HICDLS in
//! version 2, which Deutsche Bank offers instead of version 1: they are
//! implemented too, with Dauerauftragdetails in group version 4
//! ([`StandingOrderDetailsV4`], an execution time added) and the parameter
//! groups in version 2. Otherwise the groups are those of the version 1
//! tables: Dauerauftragdetails and Aussetzung in group version 3, the
//! parameter groups in version 1.
//!
//! # Not implemented
//!
//! SEPA-Dauerauftragsänderungsvormerkungen (HKCDA, HICDA, HICDAS, C.10.2.3.5)
//! and version 2 of HKCDU (\[CR0540\]) are not implemented. Both are
//! optional for banks and clients.
//!
//! # Conditions
//!
//! Most conditional elements depend on the bank's parameters (HICDNS,
//! HICDBS, HICDLS) or on whether the bank assigned an order id. The segment
//! codec cannot see those; the operation checks them before writing. The
//! codec enforces what a segment shows by itself: the value ranges of
//! [`StandingOrderDetails`], the exclusive ends of a [`Suspension`],
//! "Ausführungstage pro Woche" only with "Turnus in Wochen", and
//! "Maximale Anzahl Einträge" `> 0`.

pub mod allowed;
pub mod create;
pub mod delete;
pub mod details;
pub mod list;
pub mod modify;
pub mod suspend;

pub use self::allowed::{
    MonthDay, MonthDays, MonthlyRhythm, MonthlyRhythms, ScheduleKind, ScheduleList, Weekday, Weekdays, WeeklyRhythm,
    WeeklyRhythms,
};
pub use self::create::{CreateParameters, Hicde, HicdeV1, Hicdes, HicdesV1, Hkcde, HkcdeV1};
pub use self::delete::{DeleteParameters, DeleteParametersV2, Hicdls, HicdlsV1, HicdlsV2, Hkcdl, HkcdlV1, HkcdlV2};
pub use self::details::{StandingOrderDetails, StandingOrderDetailsV4, Suspension, SuspensionEnd, TimeUnit};
pub use self::list::{
    Hicdb, HicdbV1, HicdbV2, Hicdbs, HicdbsV1, HicdbsV2, Hkcdb, HkcdbV1, HkcdbV2, ListParameters, ListParametersV2,
    SupportedPainMessages,
};
pub use self::modify::{Hicdn, HicdnV1, Hicdns, HicdnsV1, Hkcdn, HkcdnV1, ModifyParameters};
pub use self::suspend::{
    Hicdu, HicduV1, HicduV2, Hicdus, HicdusV1, HicdusV2, Hkcdu, HkcduV1, HkcduV2, SuspendParameters,
    SuspendParametersV2,
};

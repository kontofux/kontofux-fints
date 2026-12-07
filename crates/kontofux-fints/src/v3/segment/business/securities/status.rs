//! Orderstatus: HKWSO, HIWSO and HIWSOS in version 5
//! [Messages C.4.2.2.3].
//!
//! "Mit diesem Geschäftsvorfall kann der Kunde die Stati aller Order zu
//! seinen Depots, für die er legitimiert ist, abfragen": of one depot or of
//! all, narrowed by order, period and state, paged by touchdown points
//! [Formals B.6.3]. It is also how a client that keeps no identifiers
//! learns the Auftragsidentifikation or Ordernummer it needs to change or
//! cancel an order. One HIWSO per order and per partial execution; a split
//! order is reported in its parts ("Ordersplitt").
//!
//! Return codes [Messages C.4.2.2.3]: 9010 "Referenznummer falsch", 9220
//! "Es liegen keine Informationen für Order vor".

use super::{OrderDisplay, OrderFilter, OrderStatus, family, one_identifier};
use crate::types::{Date, Touchdown};
use crate::v3::segment::business::OrderId;
use crate::v3::segment::element::{Bytes, Num};
use crate::v3::segment::field::{Direction, Violation};
use crate::v3::segment::group::{Ktv, Tsp};

crate::group! {
    /// Parameter Orderstatus, group version 3 [Messages D].
    #[derive(Clone, PartialEq, Eq)]
    pub struct OrderStatusParameters {
        /// Nur selbst erteilte Aufträge wählbar (`jn`, M).
        own_orders_selectable: bool [M],
        /// Orderauskunft gewünscht erlaubt (`jn`, M): whether HKWSO may ask
        /// for the order copy (Orderanzeigeinformation).
        details_allowed: bool [M],
        /// Längster zurückliegender Zeitpunkt (`num ..3`, O, > 1): days back.
        lookback_days: Option<Num<3>> [O],
        /// Zulässige Abfragen (`num ..2`, C, up to 99): the states that may
        /// be asked for; empty: no restriction.
        allowed_queries: Vec<Num<2>> [C *99],
    }
}

crate::segment! {
    /// Orderstatus anfordern, version 5: Messages C.4.2.2.3 "Kundenauftrag".
    pub struct HkwsoV5: "HKWSO" version 5, Request {
        /// Depot (`ktv`, M): for all depots any valid depot of the customer.
        depot: Ktv [M personal],
        /// Alle Depots (`jn`, M).
        all_depots: bool [M],
        /// Orderauskunft gewünscht (`jn`, C): M if "Orderauskunft gewünscht
        /// erlaubt" (BPD) = `J`, N otherwise.
        details_wanted: Option<bool> [C],
        /// Weitere Informationen gewünscht (`jn`, M).
        more_information: bool [M],
        /// Nur selbst erteilte Aufträge (`jn`, M).
        own_orders_only: bool [M],
        /// Auftragsidentifikation (`an ..99`, O).
        order_id: Option<OrderId> [O],
        /// Ordernummer (`an ..99`, O).
        order_number: Option<OrderId> [O],
        /// Zeitraum von (`dat`, O).
        from: Option<Date> [O],
        /// Zeitraum bis (`dat`, O).
        to: Option<Date> [O],
        /// Auftragsfilter_V4 (DEG version 4, O).
        filter: Option<OrderFilter> [O],
        /// Maximale Anzahl Einträge (`num ..4`, O, > 0).
        max_entries: Option<Num<4>> [O nonzero],
        /// Aufsetzpunkt (`an ..35`, C): M if the bank returned a touchdown
        /// point, N otherwise.
        touchdown: Option<Touchdown> [C],
    }
}

crate::segment! {
    /// Orderstatus, version 5: Messages C.4.2.2.3
    /// "Kreditinstitutsrückmeldung". One per order and partial execution.
    pub struct HiwsoV5: "HIWSO" version 5, Response, check = hiwso_rules {
        /// Depot (`ktv`, M).
        depot: Ktv [M personal],
        /// Wertpapierorderstatus (`code ..2`, element version 3, M: 0 to 17).
        status: OrderStatus [M],
        /// Ordersplitt (`jn`, M).
        split: bool [M],
        /// Order änderbar (`jn`, M).
        changeable: bool [M],
        /// Auftragsidentifikation (`an ..99`, C): M if "Ordernummer" is
        /// empty, O otherwise.
        order_id: Option<OrderId> [C],
        /// Ordernummer (`an ..99`, C): M if "Auftragsidentifikation" is
        /// empty, O otherwise.
        order_number: Option<OrderId> [C],
        /// Vormerkungszeitpunkt (`tsp`, O).
        recorded: Option<Tsp> [O],
        /// Gültigkeitszeitpunkt (`tsp`, O).
        valid_until: Option<Tsp> [O],
        /// Orderanzeigeinformation (DEG version 2, C): M if "Orderauskunft
        /// gewünscht" = `J`, N otherwise.
        display: Option<OrderDisplay> [C],
        /// Ausführungsanzeige (`bin ..`, C): MT 513, where executed.
        execution_notice: Option<Bytes> [C personal],
        /// Wertpapierabrechnung (`bin ..`, C): MT 515, where settled.
        settlement: Option<Bytes> [C personal],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// Orderstatus Parameter, version 5: Messages C.4.2.2.3
    /// "Bankparameterdaten".
    HiwsosV5: "HIWSOS" version 5, OrderStatusParameters
}

family!(
    /// HKWSO, all implemented versions.
    Hkwso: "HKWSO", V5(HkwsoV5) = 5
);
family!(
    /// HIWSO, all implemented versions.
    Hiwso: "HIWSO", V5(HiwsoV5) = 5
);
family!(
    /// HIWSOS, all implemented versions.
    Hiwsos: "HIWSOS", V5(HiwsosV5) = 5
);

/// [Messages C.4.2.2.3] each state names its order by at least one
/// identifier.
fn hiwso_rules(hiwso: &HiwsoV5, _: Direction) -> Result<(), Violation> {
    one_identifier(hiwso.order_id.as_ref(), hiwso.order_number.as_ref())
}

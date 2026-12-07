//! The table macros: [`segment!`](crate::segment) and
//! [`group!`](crate::group) (docs/ARCHITECTURE.md §5.2).
//!
//! The row grammar is documented with [`segment!`](crate::segment).

pub(crate) mod helpers;
#[cfg(test)]
mod tests;

/// **Unstable:** not covered by semver (docs/API.md §2); feature `unstable-protocol`.
///
/// Defines a segment version as a table that mirrors its specification.
///
/// ```
/// use kontofux_fints::types::Touchdown;
/// use kontofux_fints::v3::segment::element::{An, Num};
///
/// kontofux_fints::segment! {
///     /// Saldenabfrage, Messages C.2.1.2.2 (abridged for the example).
///     pub struct ExampleBalanceRequest: "HKSAL" version 7, Request {
///         /// Alle Konten.
///         all_accounts: bool [M],
///         /// Maximale Anzahl Einträge.
///         max_entries: Option<Num<4>> [C nonzero],
///         /// Aufsetzpunkt.
///         touchdown: Option<Touchdown> [C],
///         /// Not part of HKSAL; shows a sensitivity marker.
///         note: Option<An<35>> [O personal],
///     }
/// }
///
/// use kontofux_fints::v3::segment::{Segment, codec};
/// assert_eq!(ExampleBalanceRequest::ID.as_str(), "HKSAL");
/// let request = ExampleBalanceRequest { all_accounts: false, max_entries: None, touchdown: None, note: None };
/// assert_eq!(codec::to_bytes(&request, 3, None).unwrap(), b"HKSAL:3:7+N'");
/// ```
///
/// `struct Name: "ID" version N, Role [, check = path] { row, … }`; `Role`
/// is a variant of [`Role`](crate::v3::segment::Role).
///
/// # Row grammar
///
/// `field: Type [Status Repeat? Marker*]`
///
/// - `Status` is `M` (mandatory), `C` (conditional) or `O` (optional), the
///   "Status" column of the specification. `Type` says how absence is
///   represented: `T` is always required, `Option<T>` never, `Vec<T>` needs
///   at least one item exactly when the status is `M`.
/// - `Repeat` is `*N` for a repeated field (`Vec<T>`): its maximum number of
///   repetitions, the "Anzahl" column. Without it a repeated field reads
///   everything that follows and must be the last one of its level.
/// - Markers: `secret` (PIN, TAN: never shown), `personal` (identifiers,
///   names, purposes: replaced in traces), `nonzero` (a number `> 0`),
///   `range(low..=high)` (a number within the bounds of the "Restriktionen"
///   column),
///   `truncate` (a text read beyond its maximum length is cut to it, where
///   the standard says so; the deviation is reported all the same),
///   `tolerated` (on an `Option<T>` row with status `M`: a value the table
///   makes mandatory but the specification's own rules call optional; its
///   absence is [`SegmentError::Missing`](crate::v3::segment::SegmentError::Missing)
///   in `Strict` mode and a
///   [`MissingMandatory`](crate::compat::DeviationKind::MissingMandatory)
///   deviation when reading tolerantly).
///
/// An optional `check = path` after the role (segments) or the name
/// (groups) names a function `fn(&Self, Direction) -> Result<(), Violation>`
/// with the conditional rules of the table (status `C`), applied after
/// reading and before writing.
///
/// The macro generates the struct with public fields, a redacting `Debug`,
/// `Clone`, `PartialEq` and the [`Segment`](crate::v3::segment::Segment)
/// implementation, whose decoding and encoding are one walk over the rows
/// ([`field`](crate::v3::segment::field)).
#[cfg_attr(feature = "unstable-protocol", macro_export)]
macro_rules! segment {
    (
        $(#[$meta:meta])*
        $vis:vis struct $name:ident : $id:literal version $version:literal, $role:ident $(, check = $check:path)? {
            $(
                $(#[$field_meta:meta])*
                $field:ident : $type:ty [$status:ident $(* $repeat:literal)? $($marker:ident $(($($argument:tt)*))?)*]
            ),* $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Clone, PartialEq)]
        $vis struct $name {
            $(
                $(#[$field_meta])*
                pub $field: $type,
            )*
        }

        $crate::__segment_rules!($name, [$($check)?], $( $field [$($marker $(($($argument)*))?)*] ),*);
        $crate::__table_common!($name, $( $field : $type [$status $(* $repeat)? $($marker $(($($argument)*))?)*] ),*);

        impl $name {
            /// Reads the rows in table order and applies the table's rules.
            fn __read_fields(
                reader: &mut $crate::v3::segment::field::Reader<'_, '_>,
            ) -> ::core::result::Result<Self, $crate::v3::segment::SegmentError> {
                use $crate::v3::segment::field::Direction;
                $(
                    reader.field(stringify!($field));
                    reader.row($crate::__segment_row!([$($marker $(($($argument)*))?)*]));
                    let $field = <$type as $crate::v3::segment::field::Slot>::take(
                        reader,
                        $crate::__segment_repeat!($($repeat)?),
                        $crate::__segment_status!($status),
                    )?;
                    $crate::__segment_adjust!(reader, $field, [$($marker $(($($argument)*))?)*]);
                )*
                reader.finish()?;
                let value = Self { $($field),* };
                reader.rules(|direction: Direction| Self::__table_rules(&value, direction))?;
                ::core::result::Result::Ok(value)
            }
        }

        impl $crate::v3::segment::Segment for $name {
            const ID: $crate::types::SegmentId = $crate::types::SegmentId::from_static($id);
            const VERSION: u16 = $version;
            const ROLE: $crate::v3::segment::Role = $crate::v3::segment::Role::$role;

            fn decode(
                raw: &$crate::v3::wire::RawSegment<'_, '_>,
                cx: &mut $crate::v3::segment::DecodeCx<'_>,
            ) -> ::core::result::Result<Self, $crate::v3::segment::SegmentError> {
                use $crate::v3::segment::field::Reader;
                if raw.head().id != <Self as $crate::v3::segment::Segment>::ID
                    || raw.head().version != <Self as $crate::v3::segment::Segment>::VERSION
                {
                    return ::core::result::Result::Err($crate::v3::segment::SegmentError::WrongSegment);
                }
                let reader = &mut Reader::new(*raw, cx, <Self as $crate::v3::segment::Segment>::ROLE);
                let result = Self::__read_fields(reader);
                reader.outcome(result)
            }

            fn encode(
                &self,
                writer: &mut $crate::v3::segment::SegmentWriter<'_>,
            ) -> ::core::result::Result<(), $crate::v3::segment::EncodeError> {
                use $crate::v3::segment::field::Direction;
                let _ = &writer;
                Self::__table_rules(self, Direction::Encode)
                    .map_err($crate::v3::segment::field::Violation::to_encode_error)?;
                $(
                    writer.field(stringify!($field));
                    $crate::v3::segment::field::Slot::write(
                        &self.$field,
                        writer,
                        $crate::__segment_repeat!($($repeat)?),
                        $crate::__segment_status!($status),
                    )?;
                )*
                ::core::result::Result::Ok(())
            }
        }
    };
}

/// **Unstable:** not covered by semver (docs/API.md §2); feature `unstable-protocol`.
///
/// Defines a data element group as a table: a struct whose fields occupy
/// consecutive group elements (Formals H.1.2).
///
/// `struct Name [: may_be_empty] [, check = path] { row, … }` with the rows
/// of [`segment!`](crate::segment), or `struct Name(pub Vec<Item>) [Status *N];`
/// for a group that is a list of up to `N` items. `may_be_empty` marks a
/// group of optional elements only that is present even with all of them
/// empty (a mandatory parameter group a bank sends nothing for, Formals
/// H.1.5). Derives are the caller's;
/// the macro implements [`Field`](crate::v3::segment::field::Field). A
/// group's rules and errors are reported under the name of the segment
/// field that holds it.
#[cfg_attr(feature = "unstable-protocol", macro_export)]
macro_rules! group {
    (
        $(#[$meta:meta])*
        $vis:vis struct $name:ident $(: $may_be_empty:ident)? $(, check = $check:path)? {
            $(
                $(#[$field_meta:meta])*
                $field:ident : $type:ty [$status:ident $(* $repeat:literal)? $($marker:ident $(($($argument:tt)*))?)*]
            ),* $(,)?
        }
    ) => {
        $(#[$meta])*
        $vis struct $name {
            $(
                $(#[$field_meta])*
                pub $field: $type,
            )*
        }

        $crate::__segment_rules!($name, [$($check)?], $( $field [$($marker $(($($argument)*))?)*] ),*);
        $crate::__table_common!($name, $( $field : $type [$status $(* $repeat)? $($marker $(($($argument)*))?)*] ),*);

        impl $crate::v3::segment::field::Field for $name {
            fn read(
                reader: &mut $crate::v3::segment::field::Reader<'_, '_>,
            ) -> ::core::result::Result<::core::option::Option<Self>, $crate::v3::segment::SegmentError> {
                use $crate::v3::segment::field::{Direction, Violation};
                reader.group(|reader| {
                    $(
                        reader.row($crate::__segment_row!([$($marker $(($($argument)*))?)*]));
                        let $field = <$type as $crate::v3::segment::field::Slot>::read(reader, $crate::__segment_repeat!($($repeat)?))?;
                    )*
                    if !(false $( || <$type as $crate::v3::segment::field::Slot>::is_present(&$field) )*) {
                        return ::core::result::Result::Ok(::core::option::Option::None);
                    }
                    $( $crate::__segment_adjust!(reader, $field, [$($marker $(($($argument)*))?)*]); )*
                    let value = Self {
                        $(
                            $field: <$type as $crate::v3::segment::field::Slot>::complete($field, $crate::__segment_status!($status))
                                .ok_or_else(|| reader.missing())?,
                        )*
                    };
                    let outer = reader.field_name();
                    reader.rules(|direction: Direction| {
                        Self::__table_rules(&value, direction).map_err(|violation: Violation| violation.renamed(outer))
                    })?;
                    ::core::result::Result::Ok(::core::option::Option::Some(value))
                })
            }

            fn write(
                &self,
                writer: &mut $crate::v3::segment::SegmentWriter<'_>,
            ) -> ::core::result::Result<(), $crate::v3::segment::EncodeError> {
                use $crate::v3::segment::field::{Direction, Violation};
                let outer = writer.field_name();
                Self::__table_rules(self, Direction::Encode)
                    .map_err(|violation: Violation| violation.renamed(outer).to_encode_error())?;
                writer.group(|writer| {
                    $(
                        $crate::v3::segment::field::Slot::write(
                            &self.$field,
                            writer,
                            $crate::__segment_repeat!($($repeat)?),
                            $crate::__segment_status!($status),
                        )?;
                    )*
                    ::core::result::Result::Ok(())
                })
            }

            fn skip(
                writer: &mut $crate::v3::segment::SegmentWriter<'_>,
            ) -> ::core::result::Result<(), $crate::v3::segment::EncodeError> {
                writer.group(|writer| {
                    $( <$type as $crate::v3::segment::field::Slot>::skip(writer, $crate::__segment_repeat!($($repeat)?))?; )*
                    ::core::result::Result::Ok(())
                })
            }

            fn width() -> ::core::option::Option<u16> {
                let width: u16 = 0;
                $( let width = width.checked_add(<$type as $crate::v3::segment::field::Slot>::width($crate::__segment_repeat!($($repeat)?))?)?; )*
                ::core::option::Option::Some(width)
            }

            fn absent() -> ::core::option::Option<Self> {
                if !$crate::__group_may_be_empty!($($may_be_empty)?) {
                    return ::core::option::Option::None;
                }
                ::core::option::Option::Some(Self {
                    $(
                        $field: <$type as $crate::v3::segment::field::Slot>::complete(
                            <$type as $crate::v3::segment::field::Slot>::nothing(),
                            $crate::__segment_status!($status),
                        )?,
                    )*
                })
            }
        }
    };
    (
        $(#[$meta:meta])*
        $vis:vis struct $name:ident(pub Vec<$item:ty>) [$status:ident $(* $repeat:literal)?];
    ) => {
        $(#[$meta])*
        $vis struct $name(pub Vec<$item>);

        impl $crate::v3::segment::field::Field for $name {
            fn read(
                reader: &mut $crate::v3::segment::field::Reader<'_, '_>,
            ) -> ::core::result::Result<::core::option::Option<Self>, $crate::v3::segment::SegmentError> {
                reader.group(|reader| {
                    let items = <Vec<$item> as $crate::v3::segment::field::Slot>::read(reader, $crate::__segment_repeat!($($repeat)?))?;
                    ::core::result::Result::Ok((!items.is_empty()).then_some(Self(items)))
                })
            }

            /// An empty list is an absent group: missing where the group is
            /// mandatory.
            fn write(
                &self,
                writer: &mut $crate::v3::segment::SegmentWriter<'_>,
            ) -> ::core::result::Result<(), $crate::v3::segment::EncodeError> {
                if self.0.is_empty() {
                    return ::core::result::Result::Err($crate::v3::segment::EncodeError::Missing {
                        field: writer.field_name(),
                    });
                }
                writer.group(|writer| {
                    $crate::v3::segment::field::Slot::write(
                        &self.0,
                        writer,
                        $crate::__segment_repeat!($($repeat)?),
                        $crate::__segment_status!($status),
                    )
                })
            }

            fn skip(
                writer: &mut $crate::v3::segment::SegmentWriter<'_>,
            ) -> ::core::result::Result<(), $crate::v3::segment::EncodeError> {
                writer.group(|writer| <Vec<$item> as $crate::v3::segment::field::Slot>::skip(writer, $crate::__segment_repeat!($($repeat)?)))
            }

            fn width() -> ::core::option::Option<u16> {
                <Vec<$item> as $crate::v3::segment::field::Slot>::width($crate::__segment_repeat!($($repeat)?))
            }
        }

        #[cfg(test)]
        impl $crate::v3::segment::canary::Canary for $name {
            fn canary() -> Self {
                Self(<Vec<$item> as $crate::v3::segment::canary::Canary>::canary())
            }
        }
    };
}

// Without `unstable-protocol` the macros are not exported; the crate reaches
// them by path through these (and the root re-export in `lib.rs`).
#[cfg(not(feature = "unstable-protocol"))]
pub(crate) use {group, segment};

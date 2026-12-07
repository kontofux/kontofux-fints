//! The helper macros the table macros expand to. Hidden from the
//! documentation; not part of the API.

/// Checks a status marker of a table row: whether it is mandatory.
#[doc(hidden)]
#[cfg_attr(feature = "unstable-protocol", macro_export)]
macro_rules! __segment_status {
    (M) => {
        true
    };
    (C) => {
        false
    };
    (O) => {
        false
    };
    ($other:ident) => {
        compile_error!(concat!("unknown status `", stringify!($other), "`: expected M, C or O"))
    };
}

/// The repetition count of a table row.
#[doc(hidden)]
#[cfg_attr(feature = "unstable-protocol", macro_export)]
macro_rules! __segment_repeat {
    () => {
        $crate::v3::segment::field::UNBOUNDED
    };
    ($repeat:literal) => {
        $repeat
    };
}

/// Applies the markers of a table row that are rules (`nonzero`,
/// `range`, and `tolerated` when writing), and refuses unknown markers.
#[doc(hidden)]
#[cfg_attr(feature = "unstable-protocol", macro_export)]
macro_rules! __segment_markers {
    ($value:expr, $field:ident, $direction:ident, []) => {};
    ($value:expr, $field:ident, $direction:ident, [nonzero $($rest:tt)*]) => {
        if $crate::v3::segment::field::NonZero::is_zero($value) {
            return ::core::result::Result::Err($crate::v3::segment::field::Violation::invalid(stringify!($field)));
        }
        $crate::__segment_markers!($value, $field, $direction, [$($rest)*]);
    };
    ($value:expr, $field:ident, $direction:ident, [range($low:literal ..= $high:literal) $($rest:tt)*]) => {
        if !$crate::v3::segment::field::InRange::in_range($value, $low, $high) {
            return ::core::result::Result::Err($crate::v3::segment::field::Violation::invalid(stringify!($field)));
        }
        $crate::__segment_markers!($value, $field, $direction, [$($rest)*]);
    };
    ($value:expr, $field:ident, $direction:ident, [tolerated $($rest:tt)*]) => {
        // Tolerated when reading only: what the library sends is complete.
        if $direction == $crate::v3::segment::field::Direction::Encode && ($value).is_none() {
            return ::core::result::Result::Err($crate::v3::segment::field::Violation::missing(stringify!($field)));
        }
        $crate::__segment_markers!($value, $field, $direction, [$($rest)*]);
    };
    ($value:expr, $field:ident, $direction:ident, [$marker:ident $($rest:tt)*]) => {
        $crate::__segment_marker_known!($marker);
        $crate::__segment_markers!($value, $field, $direction, [$($rest)*]);
    };
}

/// Refuses a marker the table grammar does not know.
#[doc(hidden)]
#[cfg_attr(feature = "unstable-protocol", macro_export)]
macro_rules! __segment_marker_known {
    (secret) => {};
    (personal) => {};
    (public) => {};
    (truncate) => {};
    (compressible) => {};
    (skippable) => {};
    ($other:ident) => {
        compile_error!(concat!(
            "unknown marker `",
            stringify!($other),
            "`: expected secret, personal, public, nonzero, range(low..=high), truncate, tolerated, compressible or skippable"
        ));
    };
}

/// Applies the markers of a table row that change a value read
/// (`truncate`).
#[doc(hidden)]
#[cfg_attr(feature = "unstable-protocol", macro_export)]
macro_rules! __segment_adjust {
    ($reader:ident, $field:ident, []) => {};
    ($reader:ident, $field:ident, [truncate $($rest:tt)*]) => {
        let $field = $crate::v3::segment::field::Truncate::truncate($field);
        $crate::__segment_adjust!($reader, $field, [$($rest)*]);
    };
    ($reader:ident, $field:ident, [tolerated $($rest:tt)*]) => {
        if $field.is_none() {
            $crate::v3::segment::field::tolerate_missing($reader)?;
        }
        $crate::__segment_adjust!($reader, $field, [$($rest)*]);
    };
    ($reader:ident, $field:ident, [range($($argument:tt)*) $($rest:tt)*]) => {
        $crate::__segment_adjust!($reader, $field, [$($rest)*]);
    };
    ($reader:ident, $field:ident, [$other:ident $($rest:tt)*]) => {
        $crate::__segment_adjust!($reader, $field, [$($rest)*]);
    };
}

/// Adds one field to the redacting `Debug` of a table type: through the
/// type's own `Debug`, which prints free text and identifiers as their
/// length only, in clear for a `public` row, as a
/// placeholder for a `secret` or `personal` one.
#[doc(hidden)]
#[cfg_attr(feature = "unstable-protocol", macro_export)]
macro_rules! __segment_debug_field {
    ($builder:ident, $name:ident, $value:expr, []) => {
        $builder.field(stringify!($name), $value);
    };
    ($builder:ident, $name:ident, $value:expr, [public $($rest:tt)*]) => {
        $builder.field(stringify!($name), &$crate::v3::segment::field::Disclosed($value));
    };
    ($builder:ident, $name:ident, $value:expr, [secret $($rest:tt)*]) => {
        $builder.field(stringify!($name), &"<secret>");
    };
    ($builder:ident, $name:ident, $value:expr, [personal $($rest:tt)*]) => {
        $builder.field(stringify!($name), &"<personal>");
    };
    ($builder:ident, $name:ident, $value:expr, [range($($argument:tt)*) $($rest:tt)*]) => {
        $crate::__segment_debug_field!($builder, $name, $value, [$($rest)*]);
    };
    ($builder:ident, $name:ident, $value:expr, [$other:ident $($rest:tt)*]) => {
        $crate::__segment_debug_field!($builder, $name, $value, [$($rest)*]);
    };
}

/// The rules of a table type, the markers of its rows and its `check`, as
/// a private associated function `__table_rules`.
#[doc(hidden)]
#[cfg_attr(feature = "unstable-protocol", macro_export)]
macro_rules! __segment_rules {
    ($name:ident, [$($check:path)?], $( $field:ident [$($marker:tt)*] ),*) => {
        impl $name {
            fn __table_rules(
                value: &Self,
                direction: $crate::v3::segment::field::Direction,
            ) -> ::core::result::Result<(), $crate::v3::segment::field::Violation> {
                let _ = (value, direction);
                $( $crate::__segment_markers!(&value.$field, $field, direction, [$($marker)*]); )*
                $( $check(value, direction)?; )?
                ::core::result::Result::Ok(())
            }
        }
    };
}

/// Whether a group without any value is present (`may_be_empty`): returns
/// `None` from `Field::absent` unless the group says so.
#[doc(hidden)]
#[cfg_attr(feature = "unstable-protocol", macro_export)]
macro_rules! __group_may_be_empty {
    () => {
        false
    };
    (may_be_empty) => {
        true
    };
    ($other:ident) => {
        compile_error!(concat!("unknown group option `", stringify!($other), "`: expected may_be_empty"))
    };
}

/// The tolerances of a table row from its markers, as a
/// [`Row`](crate::v3::segment::field::Row).
#[doc(hidden)]
#[cfg_attr(feature = "unstable-protocol", macro_export)]
macro_rules! __segment_row {
    ([]) => {
        $crate::v3::segment::field::Row::PLAIN
    };
    ([compressible $($rest:tt)*]) => {
        $crate::__segment_row!([$($rest)*]).compressible()
    };
    ([skippable $($rest:tt)*]) => {
        $crate::__segment_row!([$($rest)*]).skippable()
    };
    ([range($($argument:tt)*) $($rest:tt)*]) => {
        $crate::__segment_row!([$($rest)*])
    };
    ([$other:ident $($rest:tt)*]) => {
        $crate::__segment_row!([$($rest)*])
    };
}

/// Whether a table row carries the `tolerated` marker.
#[doc(hidden)]
#[cfg_attr(feature = "unstable-protocol", macro_export)]
macro_rules! __segment_tolerated {
    ([]) => {
        false
    };
    ([tolerated $($rest:tt)*]) => {
        true
    };
    ([range($($argument:tt)*) $($rest:tt)*]) => {
        $crate::__segment_tolerated!([$($rest)*])
    };
    ([$other:ident $($rest:tt)*]) => {
        $crate::__segment_tolerated!([$($rest)*])
    };
}

/// What every table type gets: the redacting `Debug`, the checks of its
/// rows at compile time ([`check_rows`](crate::v3::segment::field::check_rows))
/// and, in the crate's tests, a value of canaries.
#[doc(hidden)]
#[cfg_attr(feature = "unstable-protocol", macro_export)]
macro_rules! __table_common {
    ($name:ident, $( $field:ident : $type:ty [$status:ident $(* $repeat:literal)? $($marker:ident $(($($argument:tt)*))?)*] ),*) => {
        impl ::core::fmt::Debug for $name {
            fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
                let mut builder = f.debug_struct(stringify!($name));
                $( $crate::__segment_debug_field!(builder, $field, &self.$field, [$($marker $(($($argument)*))?)*]); )*
                builder.finish()
            }
        }

        const _: () = $crate::v3::segment::field::check_rows(&[
            $(
                (
                    <$type as $crate::v3::segment::field::Slot>::SHAPE,
                    $crate::__segment_status!($status),
                    $crate::__segment_tolerated!([$($marker $(($($argument)*))?)*]),
                    $crate::__segment_repeat!($($repeat)?),
                ),
            )*
        ]);

        #[cfg(test)]
        impl $crate::v3::segment::canary::Canary for $name {
            fn canary() -> Self {
                Self {
                    $( $field: $crate::__segment_canary!($type, [$($marker $(($($argument)*))?)*]), )*
                }
            }
        }
    };
}

/// The canary value of one row: what a test may find in a rendered trace
/// for a `public` row only.
#[doc(hidden)]
#[cfg_attr(feature = "unstable-protocol", macro_export)]
macro_rules! __segment_canary {
    ($type:ty, []) => {
        <$type as $crate::v3::segment::canary::Canary>::canary()
    };
    ($type:ty, [public $($rest:tt)*]) => {
        <$type as $crate::v3::segment::canary::Canary>::shown()
    };
    ($type:ty, [range($($argument:tt)*) $($rest:tt)*]) => {
        $crate::__segment_canary!($type, [$($rest)*])
    };
    ($type:ty, [$other:ident $($rest:tt)*]) => {
        $crate::__segment_canary!($type, [$($rest)*])
    };
}

// Without `unstable-protocol` the macros are not exported; the crate reaches
// them by path through these (and the root re-export in `lib.rs`).
#[cfg(not(feature = "unstable-protocol"))]
pub(crate) use {
    __group_may_be_empty, __segment_adjust, __segment_canary, __segment_debug_field, __segment_marker_known,
    __segment_markers, __segment_repeat, __segment_row, __segment_rules, __segment_status, __segment_tolerated,
    __table_common,
};

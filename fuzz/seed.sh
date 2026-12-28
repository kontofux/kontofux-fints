#!/bin/sh
# Seeds the fuzz corpora (fuzz/corpus/<target>/) from the test vectors of the
# crates, so that no vector is kept twice in git. Run from anywhere; it only
# writes below fuzz/corpus/. See README.md.
set -eu

fuzz=$(cd "$(dirname "$0")" && pwd)
crates="$fuzz/../crates"
core="$crates/kontofux-fints/tests/vectors"
formats="$crates/kontofux-fints-formats/tests/vectors"
banking="$crates/kontofux-fints-banking/tests/vectors"
corpus="$fuzz/corpus"

# copy TARGET FILE...: each file into the corpus of TARGET.
copy() {
    target=$1
    shift
    mkdir -p "$corpus/$target"
    for file in "$@"; do
        [ -f "$file" ] || continue
        name=$(printf '%s' "${file#"$crates"/}" | tr '/' '_')
        cp "$file" "$corpus/$target/$name"
    done
}

# prefixed TARGET NAME BYTE [FILE]: one seed of a selector byte (octal),
# followed by FILE if given.
prefixed() {
    mkdir -p "$corpus/$1"
    {
        printf "\\$3"
        if [ $# -ge 4 ]; then cat "$4"; fi
    } > "$corpus/$1/$2"
}

fints=$(find "$core" -name '*.fints' | sort)
# shellcheck disable=SC2086 # word splitting of the file list is intended
copy wire_parse $fints
# shellcheck disable=SC2086
copy segments $fints
# shellcheck disable=SC2086
copy message_read $fints
# shellcheck disable=SC2086
copy segment_round_trip $fints

mkdir -p "$corpus/http_base64"
for file in $fints; do
    base64 -w 76 "$file" > "$corpus/http_base64/$(basename "$file").b64"
done

# engine_receive: the stages of kontofux_fints_fuzz::engine::Stage, in the
# order of Stage::ALL, each with its golden answer (raw mode) and as an
# empty patch of it (bit 7 set). Keep this list in step with
# Stage::golden_answer.
stage=0
for answer in \
    dialogs/anonymous/01-init dialogs/anonymous/02-end dialogs/sync/01-sync dialogs/sync/02-end \
    dialogs/login_tan/01-init dialogs/login_tan/02-tan dialogs/decoupled/01-init dialogs/decoupled/02-poll \
    business/tan-media/01-init business/bank/03-login business/accounts/02-spa business/balance/02-sal \
    business/statement-mt940/02-page business/statement-camt/02-page business/transfer/02-order \
    business/transfer/03-tan business/vop-close-match/02-order business/instant/02-order \
    business/scheduled/02-order business/batch/02-order business/standing-create/02-order \
    business/standing-delete/02-list business/statement-mt940/03-page \
    business/pending/02-page business/internal-list/02-page \
    business/return-list/02-list business/trust-list/02-list \
    business/exempt-list/02-list; do
    prefixed engine_receive "raw-$stage" "$(printf '%03o' "$stage")" "$core/$answer.response.fints"
    prefixed engine_receive "patch-$stage" "$(printf '%03o' $((stage + 128)))"
    stage=$((stage + 1))
done

# persisted: every kind of kontofux_fints_fuzz::persisted::Kind as an empty
# patch of its known-good value (computed by the target itself).
for kind in 0 1 2 3 4 5 6; do
    prefixed persisted "patch-$kind" "$(printf '%03o' $((kind + 128)))"
done

# rah_open: every stage of kontofux_fints_fuzz::rah::Stage as an empty patch
# of its well-formed answer (computed by the target itself).
for stage in 0 1 2; do
    prefixed rah_open "patch-$stage" "$(printf '%03o' $((stage + 128)))"
done

# matrix_code: a container of MIME type and image (RESEARCH R 43).
mkdir -p "$corpus/matrix_code"
printf '\000\011image/png\000\004\211PNG' > "$corpus/matrix_code/png"

copy mt940 "$formats"/mt940/* "$formats"/mt942/* "$banking"/mt942/*
copy camt "$formats"/camt/* "$banking"/camt/*
copy pain002 "$formats"/pain002/*
copy mt5xx "$formats"/mt535/* "$formats"/mt536/* "$formats"/mt502/* "$formats"/mt513/* "$formats"/mt515/*

# keyfile and rah_crypto: every part of
# kontofux_fints_fuzz::companions::{KeyFilePart, Decryption} as an empty
# patch of its known-good value (computed by the target itself).
for part in 0 1; do
    prefixed keyfile "patch-$part" "$(printf '%03o' $((part + 128)))"
    prefixed rah_crypto "patch-$part" "$(printf '%03o' $((part + 128)))"
done

# http_response: a body bound (in units of 64 bytes), then an answer with a
# length, in chunks, ended by closing, and after an informational answer.
mkdir -p "$corpus/http_response"
printf '\100HTTP/1.1 200 OK\r\nContent-Length: 8\r\n\r\nSE5IQks6' > "$corpus/http_response/length"
printf '\100HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nSE5I\r\n4;x=y\r\nQks6\r\n0\r\nTrailer: 1\r\n\r\n' \
    > "$corpus/http_response/chunked"
printf '\100HTTP/1.0 200 OK\r\n\r\nSE5IQks6' > "$corpus/http_response/close"
printf '\100HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 204 No Content\r\n\r\n' > "$corpus/http_response/informational"

# store_record: a record file of generation 7 holding "abc".
mkdir -p "$corpus/store_record"
printf 'HBFS\001\000\000\000\000\000\000\000\007\000\000\000\000\000\000\000\003abc' > "$corpus/store_record/record"

echo "seeded $(find "$corpus" -type f | wc -l) files below $corpus"

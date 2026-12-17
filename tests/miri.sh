#!/usr/bin/env bash
# Run only interpreter-compatible, in-memory tests. Keep Miri isolation enabled.
set -euo pipefail

nightly=nightly-2026-12-10
result=$(mktemp)
trap 'rm -f -- "$result"' EXIT
rustup toolchain install "$nightly" --profile minimal --component miri,rust-src
cargo "+$nightly" miri setup

run_tests() {
    local expected=$1
    shift
    cargo "+$nightly" miri test --locked "$@" | tee "$result"
    if ! grep -Eq "^test result: ok\\. $expected passed; 0 failed; 0 ignored;" "$result"; then
        echo "Expected exactly $expected passing tests in this Miri selection" >&2
        exit 1
    fi
}

run_tests 2 -p mooseoft-platform --lib -- --exact \
    tests::bounded_reads_accept_exact_limits_and_stop_at_the_first_excess_byte \
    tests::bounded_reads_keep_the_original_error_after_an_interruption
run_tests 3 -p mooseoft --test password_input -- --exact \
    edits_multibyte_input_and_stops_at_carriage_return \
    propagates_read_failure_mid_character \
    stops_on_a_short_prompt_write_before_reading_input

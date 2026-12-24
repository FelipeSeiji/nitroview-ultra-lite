#!/bin/sh
set -eu
cd "$(dirname "$0")"
RUSTFLAGS="-Zunstable-options -Cpanic=immediate-abort -Cforce-unwind-tables=no -Zfmt-debug=none" cargo +nightly build --release --locked -Z build-std=std,panic_abort -Z build-std-features=optimize_for_size --target x86_64-unknown-linux-gnu --target-dir target
install -m755 target/x86_64-unknown-linux-gnu/release/nitroview ./nitroview
strip --strip-section-headers nitroview

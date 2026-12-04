#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
python3 scripts/build-wake-tflite.py --sanitize

export GOODWIN_NATIVE_SANITIZERS=1
export ASAN_OPTIONS=detect_leaks=1
export UBSAN_OPTIONS=halt_on_error=1:print_stacktrace=1
export GOODWIN_TFLITE_MODEL=target/wake-tflite/native-sanitized/goodwin-micro-int8.tflite

features=wake-tflite,wasm-plugins
catalog=plugins::process::wasm::integration::provider_catalog_larger_than_esp_guest_memory_is_processed_incrementally
# The instrumented interpreter streams this catalog under a real HTTP deadline.
cargo test --locked -p goodwin --features "$features" -- --skip "$catalog"
cargo test --locked -p goodwin --features "$features" -- --exact "$catalog"
cargo test --locked -p goodwin --features "$features" tflite_reset_restores -- --ignored

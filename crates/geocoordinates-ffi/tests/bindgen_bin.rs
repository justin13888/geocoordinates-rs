//! The in-crate `uniffi-bindgen` binary runs UniFFI's generator: every binding
//! build (`mise run bindings`) goes through it.

use std::process::Command;

#[test]
fn the_bindgen_binary_runs_the_uniffi_generator() {
    let output = Command::new(env!("CARGO_BIN_EXE_uniffi-bindgen"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let help = String::from_utf8(output.stdout).unwrap();
    assert!(help.contains("generate"), "{help}");
}

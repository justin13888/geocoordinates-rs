//! The `geocoordinates-gazetteer` command line: a good invocation writes the
//! file and exits zero; a bad one writes nothing, names the problem and the
//! usage, and exits non-zero.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const CITIES: &str = "2988507\tParis\tParis\t\t48.85341\t2.3488\tP\tPPLC\tFR\t\t11\t75\t751\t75056\t2138551\t\t42\tEurope/Paris\t2024-01-01\n";

/// A fresh directory holding the three required dumps and an alternate-names one.
fn fixture(test: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("cities.txt"), CITIES).unwrap();
    std::fs::write(
        dir.join("admin1.txt"),
        "FR.11\tÎle-de-France\tIle-de-France\t1\n",
    )
    .unwrap();
    std::fs::write(dir.join("admin2.txt"), "").unwrap();
    std::fs::write(dir.join("alt.txt"), "1\t2988507\tja\tパリ\t\t\t\t\t\t\n").unwrap();
    dir
}

fn run(dir: &Path, extra: &[&str]) -> Output {
    let path = |name: &str| dir.join(name).to_str().unwrap().to_owned();
    let mut args = vec![
        "--cities".to_owned(),
        path("cities.txt"),
        "--admin1".to_owned(),
        path("admin1.txt"),
        "--admin2".to_owned(),
        path("admin2.txt"),
        "--source-date".to_owned(),
        "2026-11-03".to_owned(),
        "--out".to_owned(),
        path("out.gaz"),
    ];
    args.extend(extra.iter().map(|s| (*s).to_owned()));
    Command::new(env!("CARGO_BIN_EXE_geocoordinates-gazetteer"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn a_complete_invocation_writes_the_gazetteer() {
    let dir = fixture("complete");
    let output = run(&dir, &[]);
    assert!(output.status.success(), "{output:?}");
    let bytes = std::fs::read(dir.join("out.gaz")).unwrap();
    let payload = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
    assert_eq!(payload as usize, bytes.len() - 16);
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.contains(": 1 places, 1 admin1, 0 admin2, 0 languages"),
        "{stderr}"
    );

    let alt = dir.join("alt.txt");
    let output = run(
        &dir,
        &[
            "--alternate-names",
            alt.to_str().unwrap(),
            "--languages",
            "ja",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("1 languages"), "{stderr}");
}

#[test]
fn a_bad_invocation_fails_with_the_usage_and_writes_nothing() {
    let dir = fixture("bad");
    let alt = dir.join("alt.txt");
    let alt = alt.to_str().unwrap();
    for (extra, message) in [
        (
            &["--languages", "ja"][..],
            "--alternate-names and --languages go together",
        ),
        (
            &["--alternate-names", alt][..],
            "--alternate-names and --languages go together",
        ),
        (&["stray"][..], "unexpected argument `stray`"),
        (&["--languages"][..], "`--languages` needs a value"),
    ] {
        let output = run(&dir, extra);
        assert_eq!(output.status.code(), Some(1), "{extra:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(
            stderr.starts_with(&format!("geocoordinates-gazetteer: {message}\n")),
            "{stderr}"
        );
        assert!(
            stderr.contains("usage: geocoordinates-gazetteer --cities FILE"),
            "{stderr}"
        );
        assert!(!dir.join("out.gaz").exists(), "{extra:?} wrote the output");
    }
    let output = Command::new(env!("CARGO_BIN_EXE_geocoordinates-gazetteer"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("missing --cities")
    );
}

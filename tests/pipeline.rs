//! Test di integrazione.
//!
//! I file `*.expected.tex` sono stati generati con la pipeline originale
//! (`md-to-tex.sh` + filtro Lua) e confrontati con l'output Rust; l'unica
//! differenza voluta è la rimozione di `\usepackage[...]{...}` dal corpo.
//!
//! I test che usano Pandoc vengono saltati se manca o è troppo vecchio
//! (serve `--syntax-highlighting`, come per lo script originale).

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use obsidian_to_latex::convert::Converter;

fn manifest_dir() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn pandoc_is_recent() -> bool {
    Command::new("pandoc")
        .args(["--syntax-highlighting=idiomatic", "-t", "latex"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("o2l-test-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn golden(name: &str) {
    if !pandoc_is_recent() {
        eprintln!("pandoc recente non disponibile: test '{name}' saltato");
        return;
    }
    let fixtures = manifest_dir().join("tests/fixtures");
    let tmp = scratch(name);
    let out = tmp.join(format!("{name}.tex"));

    Converter::new(&manifest_dir().join("build"))
        .unwrap()
        .convert_file(&fixtures.join(format!("{name}.md")), &out)
        .unwrap();

    let got = fs::read_to_string(&out).unwrap();
    let expected = fs::read_to_string(fixtures.join(format!("{name}.expected.tex"))).unwrap();
    let _ = fs::remove_dir_all(&tmp);
    assert_eq!(
        got, expected,
        "output diverso da tests/fixtures/{name}.expected.tex"
    );
}

#[test]
fn complete_note_matches_original_pipeline() {
    golden("Complete");
}

#[test]
fn example_note_matches_original_pipeline() {
    golden("Example");
}

#[cfg(unix)]
#[test]
fn directory_conversion_follows_symlinks_and_sorts() {
    if !pandoc_is_recent() {
        eprintln!("pandoc recente non disponibile: test saltato");
        return;
    }
    let tmp = scratch("dir");
    let notes = tmp.join("vault");
    let links = tmp.join("chapters_md");
    let out = tmp.join("chapters");
    fs::create_dir_all(&notes).unwrap();
    fs::create_dir_all(&links).unwrap();

    fs::write(notes.join("Beta.md"), "# Beta\n\n> [!info] T\n> corpo\n").unwrap();
    fs::write(notes.join("Alfa.md"), "# Alfa\n\ntesto\n").unwrap();
    fs::write(notes.join("ignorato.txt"), "non è una nota").unwrap();
    std::os::unix::fs::symlink(notes.join("Beta.md"), links.join("Beta.md")).unwrap();
    std::os::unix::fs::symlink(notes.join("Alfa.md"), links.join("Alfa.md")).unwrap();
    fs::write(links.join("note.txt"), "ignorato").unwrap();

    Converter::new(&manifest_dir().join("build"))
        .unwrap()
        .convert_dir(&links, &out)
        .unwrap();

    let beta = fs::read_to_string(out.join("Beta.tex")).unwrap();
    assert!(beta.contains("\\begin{infobox}{T}"), "{beta}");
    assert!(beta.contains("\\end{infobox}"));
    assert!(fs::read_to_string(out.join("Alfa.tex"))
        .unwrap()
        .contains("\\chapter{Alfa}"));
    assert!(!out.join("note.tex").exists());
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn build_rejects_unknown_format_before_doing_anything() {
    let tmp = scratch("build");
    fs::write(tmp.join(".env"), "OBSIDIAN_NOTES_DIR=\"vault\"\n").unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_o2l"))
        .args(["-C"])
        .arg(&tmp)
        .args(["build", "Letter"])
        .output()
        .unwrap();

    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("formato \"Letter\" sconosciuto"),
        "{stderr}"
    );
    // nessun effetto collaterale: non è stata creata la cartella dei collegamenti
    assert!(!tmp.join("chapters_md").exists());
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn build_requires_env_file() {
    let tmp = scratch("noenv");
    let out = Command::new(env!("CARGO_BIN_EXE_o2l"))
        .args(["-C"])
        .arg(&tmp)
        .arg("build")
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains(".env"));
    let _ = fs::remove_dir_all(&tmp);
}

//! Test di integrazione.
//!
//! I file `*.expected.tex` di `Complete` ed `Example` sono stati confrontati con
//! l'output della pipeline originale (`md-to-tex.sh` + filtro Lua): l'unica
//! differenza voluta è la rimozione di `\usepackage[...]{...}` dal corpo.
//! `Layout` copre le estensioni del porting (`[!2colum]`, `[!aside]` solo testo).
//!
//! I test che usano Pandoc vengono saltati se manca o è troppo vecchio (serve
//! `--syntax-highlighting`, come per lo script originale). I test della build
//! usano un finto `lualatex` e un finto `mmdc`: non serve TeX.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    time::Duration,
};

use obsidian_to_latex::{
    cache::Manifest,
    convert::{ConvertOptions, Converter},
};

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

macro_rules! need_pandoc {
    () => {
        if !pandoc_is_recent() {
            eprintln!("pandoc recente non disponibile: test saltato");
            return;
        }
    };
}

fn converter() -> Converter {
    Converter::new(
        &manifest_dir().join("src/latex"),
        manifest_dir(),
        Duration::from_secs(120),
    )
    .unwrap()
}

fn golden(name: &str) {
    need_pandoc!();
    let fixtures = manifest_dir().join("tests/fixtures");
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join(format!("{name}.tex"));

    converter()
        .convert_file(&fixtures.join(format!("{name}.md")), &out)
        .unwrap();

    let got = fs::read_to_string(&out).unwrap();
    let expected = fs::read_to_string(fixtures.join(format!("{name}.expected.tex"))).unwrap();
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

#[test]
fn layout_note_matches_golden() {
    golden("Layout");
}

#[test]
fn layout_environments_are_balanced() {
    need_pandoc!();
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("Layout.tex");
    converter()
        .convert_file(&manifest_dir().join("tests/fixtures/Layout.md"), &out)
        .unwrap();
    let tex = fs::read_to_string(out).unwrap();
    for env in ["ubtwocol", "ubasidet"] {
        let begins = tex.matches(&format!("\\begin{{{env}}}")).count();
        assert!(begins > 0, "{env} assente");
        assert_eq!(
            begins,
            tex.matches(&format!("\\end{{{env}}}")).count(),
            "{env} non bilanciato"
        );
    }
    // un solo separatore per ogni coppia di colonne
    assert_eq!(
        tex.matches("\\ubtwocolsplit").count(),
        tex.matches("\\begin{ubtwocol}").count()
    );
    // nessuna figura flottante dentro minipage/box
    assert!(tex.contains("\\ubcolimg"));
}

// ============================================================
//  Conversione di cartelle: incrementale, parallela, robusta
// ============================================================

struct Dirs {
    _tmp: tempfile::TempDir,
    notes: PathBuf,
    out: PathBuf,
}

fn dirs() -> Dirs {
    let tmp = tempfile::tempdir().unwrap();
    let notes = tmp.path().join("notes");
    let out = tmp.path().join("chapters");
    fs::create_dir_all(&notes).unwrap();
    Dirs {
        notes,
        out,
        _tmp: tmp,
    }
}

fn convert_dir(
    d: &Dirs,
    manifest: &mut Manifest,
    opts: &ConvertOptions,
) -> obsidian_to_latex::convert::Report {
    converter()
        .convert_dir(&d.notes, &d.out, manifest, opts)
        .unwrap()
}

#[test]
fn second_run_converts_nothing_and_edit_converts_only_that_note() {
    need_pandoc!();
    let d = dirs();
    fs::write(d.notes.join("Alfa.md"), "# Alfa\n\ntesto\n").unwrap();
    fs::write(d.notes.join("Beta.md"), "# Beta\n\n> [!info] T\n> corpo\n").unwrap();
    let mut m = Manifest::default();
    let opts = ConvertOptions::default();

    let r = convert_dir(&d, &mut m, &opts);
    assert_eq!(r.converted, ["Alfa", "Beta"]);
    let beta = fs::read_to_string(d.out.join("Beta.tex")).unwrap();
    assert!(beta.contains("\\begin{infobox}{T}"), "{beta}");

    let r = convert_dir(&d, &mut m, &opts);
    assert!(r.converted.is_empty());
    assert_eq!(r.unchanged, ["Alfa", "Beta"]);

    fs::write(d.notes.join("Alfa.md"), "# Alfa\n\nnuovo testo\n").unwrap();
    let r = convert_dir(&d, &mut m, &opts);
    assert_eq!(r.converted, ["Alfa"]);
    assert_eq!(r.unchanged, ["Beta"]);

    let r = convert_dir(
        &d,
        &mut m,
        &ConvertOptions {
            force: true,
            ..opts
        },
    );
    assert_eq!(r.converted, ["Alfa", "Beta"]);
}

#[test]
fn deleted_chapter_file_is_regenerated_even_if_cached() {
    need_pandoc!();
    let d = dirs();
    fs::write(d.notes.join("A.md"), "# A\n").unwrap();
    let mut m = Manifest::default();
    convert_dir(&d, &mut m, &ConvertOptions::default());
    fs::remove_file(d.out.join("A.tex")).unwrap();
    let r = convert_dir(&d, &mut m, &ConvertOptions::default());
    assert_eq!(r.converted, ["A"]);
    assert!(d.out.join("A.tex").is_file());
}

#[test]
fn only_selects_notes_and_rejects_unknown_ones() {
    need_pandoc!();
    let d = dirs();
    fs::write(d.notes.join("A.md"), "# A\n").unwrap();
    fs::write(d.notes.join("B.md"), "# B\n").unwrap();
    let mut m = Manifest::default();

    let opts = ConvertOptions {
        only: vec!["B.md".into()],
        ..Default::default()
    };
    let r = convert_dir(&d, &mut m, &opts);
    assert_eq!(r.converted, ["B"]);
    assert!(!d.out.join("A.tex").exists());

    let opts = ConvertOptions {
        only: vec!["Zeta".into()],
        ..Default::default()
    };
    let err = converter()
        .convert_dir(&d.notes, &d.out, &mut m, &opts)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("nota \"Zeta\" non trovata") && err.contains("A, B"),
        "{err}"
    );
}

#[test]
fn removed_notes_lose_their_chapter_but_only_on_full_runs() {
    need_pandoc!();
    let d = dirs();
    fs::write(d.notes.join("A.md"), "# A\n").unwrap();
    fs::write(d.notes.join("B.md"), "# B\n").unwrap();
    let mut m = Manifest::default();
    convert_dir(&d, &mut m, &ConvertOptions::default());

    fs::remove_file(d.notes.join("B.md")).unwrap();
    let only = ConvertOptions {
        only: vec!["A".into()],
        ..Default::default()
    };
    convert_dir(&d, &mut m, &only);
    assert!(
        d.out.join("B.tex").exists(),
        "con --only non si rimuove nulla"
    );

    let r = convert_dir(&d, &mut m, &ConvertOptions::default());
    assert_eq!(r.removed, ["B"]);
    assert!(!d.out.join("B.tex").exists());
}

#[test]
fn failed_note_is_reported_and_keep_going_writes_placeholder() {
    need_pandoc!();
    let d = dirs();
    fs::write(d.notes.join("Buona.md"), "# Buona\n").unwrap();
    fs::write(d.notes.join("Rotta.md"), [0xff, 0xfe, 0xfd]).unwrap(); // non UTF-8
    let mut m = Manifest::default();

    let r = convert_dir(&d, &mut m, &ConvertOptions::default());
    assert_eq!(r.converted, ["Buona"]);
    assert_eq!(r.failed.len(), 1);
    assert_eq!(r.failed[0].0, "Rotta");
    assert!(!d.out.join("Rotta.tex").exists());

    let r = convert_dir(
        &d,
        &mut m,
        &ConvertOptions {
            keep_going: true,
            ..Default::default()
        },
    );
    assert_eq!(r.failed.len(), 1);
    let placeholder = fs::read_to_string(d.out.join("Rotta.tex")).unwrap();
    assert!(placeholder.contains("Conversione fallita"), "{placeholder}");
}

#[cfg(unix)]
#[test]
fn directory_conversion_follows_symlinks_and_sorts() {
    need_pandoc!();
    let tmp = tempfile::tempdir().unwrap();
    let vault = tmp.path().join("vault");
    let links = tmp.path().join(".o2l-cache/md");
    let out = tmp.path().join("chapters");
    fs::create_dir_all(&vault).unwrap();
    fs::create_dir_all(&links).unwrap();
    fs::write(vault.join("Beta.md"), "# Beta\n").unwrap();
    fs::write(vault.join("Alfa.md"), "# Alfa\n").unwrap();
    std::os::unix::fs::symlink(vault.join("Beta.md"), links.join("Beta.md")).unwrap();
    std::os::unix::fs::symlink(vault.join("Alfa.md"), links.join("Alfa.md")).unwrap();
    std::os::unix::fs::symlink(vault.join("sparita.md"), links.join("sparita.md")).unwrap();
    fs::write(links.join("note.txt"), "ignorato").unwrap();

    let mut m = Manifest::default();
    let r = converter()
        .convert_dir(&links, &out, &mut m, &ConvertOptions::default())
        .unwrap();
    assert_eq!(r.converted, ["Alfa", "Beta"]);
    assert!(fs::read_to_string(out.join("Alfa.tex"))
        .unwrap()
        .contains("\\chapter{Alfa}"));
    assert!(!out.join("note.tex").exists() && !out.join("sparita.tex").exists());
}

#[test]
fn dotted_note_names_keep_their_dots() {
    need_pandoc!();
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("Nota.v2.md");
    fs::write(&input, "# Nota\n").unwrap();
    let bin = env!("CARGO_BIN_EXE_o2l");
    let out = Command::new(bin)
        .arg("-C")
        .arg(tmp.path())
        .arg("md-to-tex")
        .arg(&input)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(tmp.path().join("Nota.v2.tex").is_file());
}

// ============================================================
//  CLI
// ============================================================

fn o2l(project: &Path, args: &[&str]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_o2l"));
    c.arg("-C").arg(project).args(args);
    c
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn build_rejects_unknown_format_before_doing_anything() {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(tmp.path().join(".env"), "OBSIDIAN_NOTES_DIR=\"vault\"\n").unwrap();
    let out = o2l(tmp.path(), &["build", "Letter"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stderr(&out).contains("formato \"Letter\" sconosciuto"),
        "{}",
        stderr(&out)
    );
    assert!(!tmp.path().join(".o2l-cache/md").exists());
}

#[test]
fn build_requires_env_file() {
    let tmp = tempfile::tempdir().unwrap();
    let out = o2l(tmp.path(), &["build"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains(".env"));
}

#[test]
fn bad_usage_exits_with_2() {
    let tmp = tempfile::tempdir().unwrap();
    let out = o2l(tmp.path(), &["build", "--non-esiste"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn check_sync_reports_drift_and_can_record() {
    let up = tempfile::tempdir().unwrap();
    let me = tempfile::tempdir().unwrap();
    // l'originale usa build/, il progetto o2l usa src/latex/
    fs::create_dir_all(up.path().join("build")).unwrap();
    fs::write(up.path().join("build/unina_doc_class.cls"), "cls").unwrap();
    fs::create_dir_all(me.path().join("src/latex")).unwrap();
    fs::write(me.path().join("src/latex/unina_doc_class.cls"), "cls").unwrap();
    let up_s = up.path().to_str().unwrap();

    assert_eq!(
        o2l(me.path(), &["check-sync", "--upstream", up_s, "--update"])
            .output()
            .unwrap()
            .status
            .code(),
        Some(0)
    );
    let ok = o2l(me.path(), &["check-sync", "--upstream", up_s])
        .output()
        .unwrap();
    assert!(ok.status.success());
    assert!(String::from_utf8_lossy(&ok.stdout).contains("Allineato"));

    fs::write(up.path().join("build/unina_doc_class.cls"), "cls nuova").unwrap();
    let bad = o2l(me.path(), &["check-sync", "--upstream", up_s])
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&bad.stdout)
        .contains("DIVERSO dall'originale: build/unina_doc_class.cls"));
}

// ============================================================
//  Build completa con finti lualatex/mmdc (nessun TeX necessario)
// ============================================================

#[cfg(unix)]
mod build {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    struct Project {
        tmp: tempfile::TempDir,
    }

    fn script(path: &Path, body: &str) {
        fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    impl Project {
        fn new(notes: &[(&str, &str)]) -> Project {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path();
            fs::create_dir_all(root.join("vault")).unwrap();
            fs::create_dir_all(root.join("shim")).unwrap();
            fs::create_dir_all(root.join("src/latex/node_modules/.bin")).unwrap();
            fs::write(root.join(".env"), "OBSIDIAN_NOTES_DIR=\"vault\"\n").unwrap();
            fs::write(
                root.join("main.tex"),
                "\\documentclass{article}\n\\begin{document}\n\\end{document}\n",
            )
            .unwrap();
            for (name, body) in notes {
                fs::write(root.join("vault").join(name), body).unwrap();
            }
            script(&root.join("src/latex/node_modules/.bin/mmdc"), "exit 0");
            // finto lualatex: registra le chiamate e produce pdf/aux/toc identici a ogni passata
            script(
                &root.join("shim/lualatex"),
                "out=\nfor a in \"$@\"; do case \"$a\" in -output-directory=*) out=${a#-output-directory=};; esac; done\n\
                 echo \"$*\" >> \"$O2L_COUNT\"\n\
                 echo pdf > \"$out/main.pdf\"; echo toc > \"$out/main.toc\"; echo aux > \"$out/main.aux\"\n\
                 [ -n \"$O2L_FAIL\" ] && { echo '! Undefined control sequence.' > \"$out/main.log\"; exit 1; }\n\
                 exit 0",
            );
            Project { tmp }
        }

        fn root(&self) -> &Path {
            self.tmp.path()
        }

        fn count(&self) -> usize {
            fs::read_to_string(self.root().join("calls.txt"))
                .map(|s| s.lines().count())
                .unwrap_or(0)
        }

        fn o2l(&self, args: &[&str]) -> Output {
            let path = format!(
                "{}:{}",
                self.root().join("shim").display(),
                std::env::var("PATH").unwrap_or_default()
            );
            o2l(self.root(), args)
                .env("PATH", path)
                .env("O2L_COUNT", self.root().join("calls.txt"))
                .output()
                .unwrap()
        }
    }

    #[test]
    fn full_build_then_incremental_rebuilds() {
        need_pandoc!();
        let p = Project::new(&[("Alfa.md", "# Alfa\n\ntesto\n"), ("Beta.md", "# Beta\n")]);

        let out = p.o2l(&["build"]);
        assert!(out.status.success(), "{}", stderr(&out));
        for f in ["main-A4.pdf", "main-Screen.pdf"] {
            assert!(p.root().join("pdf").join(f).is_file(), "{f}");
        }
        assert!(p.root().join("main.pdf").is_file());
        assert!(p.root().join("chapters/Alfa.tex").is_file());
        assert_eq!(
            p.count(),
            4,
            "2 passate per formato: aux stabile alla seconda"
        );
        let log = fs::read_to_string(p.root().join("calls.txt")).unwrap();
        assert!(
            log.contains("-output-directory=") && log.contains("o2l_layout.tex"),
            "{log}"
        );

        // niente è cambiato: nessuna chiamata a lualatex
        let out = p.o2l(&["build"]);
        assert!(out.status.success(), "{}", stderr(&out));
        assert_eq!(p.count(), 4);

        // una nota cambia: si ricompilano i formati
        fs::write(p.root().join("vault/Alfa.md"), "# Alfa\n\nmodificato\n").unwrap();
        assert!(p.o2l(&["build"]).status.success());
        assert_eq!(p.count(), 8);

        // --force ignora la cache
        assert!(p.o2l(&["build", "--force", "A4"]).status.success());
        assert_eq!(p.count(), 10);
    }

    #[test]
    fn single_format_and_requested_extra_format() {
        need_pandoc!();
        let p = Project::new(&[("A.md", "# A\n")]);
        assert!(p.o2l(&["build", "B5J"]).status.success());
        assert!(p.root().join("pdf/main-B5J.pdf").is_file());
        assert!(!p.root().join("pdf/main-A4.pdf").exists());
        assert_eq!(p.count(), 2);
    }

    #[test]
    fn deleted_vault_note_disappears_from_chapters() {
        need_pandoc!();
        let p = Project::new(&[("A.md", "# A\n"), ("B.md", "# B\n")]);
        assert!(p.o2l(&["build", "A4"]).status.success());
        assert!(p.root().join("chapters/B.tex").is_file());

        fs::remove_file(p.root().join("vault/B.md")).unwrap();
        assert!(p.o2l(&["build", "A4"]).status.success());
        assert!(!p.root().join("chapters/B.tex").exists());
        assert!(
            !p.root().join(".o2l-cache/md/B.md").exists(),
            "collegamento rotto rimosso"
        );
    }

    #[test]
    fn failed_note_stops_the_build_with_exit_3() {
        need_pandoc!();
        let p = Project::new(&[("Buona.md", "# Buona\n")]);
        fs::write(p.root().join("vault/Rotta.md"), [0xff, 0xfe]).unwrap();

        let out = p.o2l(&["build", "A4"]);
        assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
        assert!(stderr(&out).contains("Rotta"));
        assert_eq!(p.count(), 0, "nessuna compilazione LaTeX");
        assert!(
            p.root().join("chapters/Buona.tex").is_file(),
            "le note buone restano convertite"
        );
    }

    #[test]
    fn keep_going_builds_with_placeholder_and_still_exits_3() {
        need_pandoc!();
        let p = Project::new(&[("Buona.md", "# Buona\n")]);
        fs::write(p.root().join("vault/Rotta.md"), [0xff, 0xfe]).unwrap();

        let out = p.o2l(&["build", "A4", "--keep-going"]);
        assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
        assert!(
            p.root().join("pdf/main-A4.pdf").is_file(),
            "il PDF è stato prodotto"
        );
        let placeholder = fs::read_to_string(p.root().join("chapters/Rotta.tex")).unwrap();
        assert!(placeholder.contains("Conversione fallita"));
    }

    #[test]
    fn latex_failure_is_a_build_error_with_tex_message_and_no_stale_cache() {
        need_pandoc!();
        let p = Project::new(&[("A.md", "# A\n")]);
        let path = format!(
            "{}:{}",
            p.root().join("shim").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let out = o2l(p.root(), &["build", "A4"])
            .env("PATH", &path)
            .env("O2L_COUNT", p.root().join("calls.txt"))
            .env("O2L_FAIL", "1")
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert!(
            stderr(&out).contains("Undefined control sequence"),
            "{}",
            stderr(&out)
        );

        // dopo l'errore la build successiva ritenta (nessuna impronta "buona" salvata)
        let before = p.count();
        assert!(p.o2l(&["build", "A4"]).status.success());
        assert!(p.count() > before);
    }

    #[test]
    fn only_limits_conversion_to_selected_notes() {
        need_pandoc!();
        let p = Project::new(&[("A.md", "# A\n"), ("B.md", "# B\n")]);
        let out = p.o2l(&["build", "A4", "--only", "B"]);
        assert!(out.status.success(), "{}", stderr(&out));
        assert!(p.root().join("chapters/B.tex").is_file());
        assert!(!p.root().join("chapters/A.tex").exists());

        let out = p.o2l(&["build", "A4", "--only", "Zeta"]);
        assert_eq!(out.status.code(), Some(1));
        assert!(stderr(&out).contains("nota \"Zeta\" non trovata"));
    }

    #[test]
    fn draft_build_writes_bozza_pdf_next_to_final_one() {
        need_pandoc!();
        let p = Project::new(&[("A.md", "# A\n")]);
        let out = p.o2l(&["build", "A4", "--draft"]);
        assert!(out.status.success(), "{}", stderr(&out));
        assert!(p.root().join("pdf/main-A4-bozza.pdf").is_file());
        assert!(!p.root().join("pdf/main-A4.pdf").exists());
        // la versione finale non viene toccata e ha un'impronta separata
        let out = p.o2l(&["build", "A4"]);
        assert!(out.status.success(), "{}", stderr(&out));
        assert!(p.root().join("pdf/main-A4.pdf").is_file());
    }

    #[test]
    fn lists_come_only_from_the_chapters_being_built() {
        need_pandoc!();
        let p = Project::new(&[
            (
                "Tabellare.md",
                "# T\n\nTable: Cap {#tab:x}\n\n| a |\n|---|\n| 1 |\n",
            ),
            ("Semplice.md", "# S\n\nSolo testo.\n"),
        ]);
        let lists = p.root().join(".o2l-cache/build/A4/o2l_lists.tex");
        // solo il capitolo senza didascalie: nessun elenco
        let out = p.o2l(&["build", "A4", "--only", "Semplice"]);
        assert!(out.status.success(), "{}", stderr(&out));
        assert_eq!(fs::read_to_string(&lists).unwrap(), "");
        // includendo il capitolo con la tabella, compare l'elenco
        let out = p.o2l(&["build", "A4", "--only", "Tabellare"]);
        assert!(out.status.success(), "{}", stderr(&out));
        assert!(fs::read_to_string(&lists)
            .unwrap()
            .contains("\\listoftables"));
    }

    #[test]
    fn order_file_alone_warns_that_main_tex_list_is_ignored() {
        need_pandoc!();
        let p = Project::new(&[("A.md", "# A\n")]);
        fs::write(p.root().join("order.txt"), "A\n").unwrap();
        let out = p.o2l(&["build", "A4"]);
        assert!(out.status.success(), "{}", stderr(&out));
        assert!(
            stderr(&out).contains("order.txt presente"),
            "{}",
            stderr(&out)
        );
        // con --auto-chapters esplicito l'avviso non serve
        let out = p.o2l(&["build", "A4", "--auto-chapters", "--force"]);
        assert!(
            !stderr(&out).contains("order.txt presente"),
            "{}",
            stderr(&out)
        );
    }
}

fn convert_citation(with_bib: bool) -> String {
    let proj = tempfile::tempdir().unwrap();
    if with_bib {
        fs::write(
            proj.path().join("refs.bib"),
            "@book{knuth84,\n  author = {Donald E. Knuth},\n  title = {The TeXbook},\n  year = {1984},\n  publisher = {Addison-Wesley}\n}\n",
        )
        .unwrap();
    }
    let conv = Converter::new(
        &manifest_dir().join("src/latex"),
        proj.path(),
        Duration::from_secs(120),
    )
    .unwrap();
    conv.convert_markdown("Come in [@knuth84].\n", "bib")
        .unwrap()
}

#[test]
fn bibliography_citations_with_refs_bib() {
    need_pandoc!();
    let tex = convert_citation(true);
    assert!(tex.contains("cite{knuth84}"), "{tex}");
}

#[test]
fn bibliography_absent_without_refs_bib() {
    need_pandoc!();
    let tex = convert_citation(false);
    assert!(!tex.contains("cite{knuth84}"), "{tex}");
}

/// Converte tutta la vault di esempio (con `refs.bib` nella radice) e controlla
/// che i riferimenti siano risolti e che nessuna nota risulti vuota.
#[test]
fn full_example_vault_converts_with_resolved_references() {
    need_pandoc!();
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("chapters");
    let mut m = Manifest::default();
    let r = converter()
        .convert_dir(
            &manifest_dir().join("Obsidian-folder-example"),
            &out,
            &mut m,
            &ConvertOptions::default(),
        )
        .unwrap();
    assert!(r.converted.iter().any(|n| n == "Guida alla sintassi"));

    let mut all = String::new();
    for name in &r.converted {
        let tex = fs::read_to_string(out.join(format!("{name}.tex"))).unwrap();
        // ogni nota ha un titolo di primo livello: se manca, il contenuto è andato perso
        assert!(
            tex.contains("\\chapter{"),
            "nota senza capitolo (contenuto perso?): {name}"
        );
        all.push_str(&tex);
    }
    assert!(
        all.contains("\\ref{tab:esempio}"),
        "riferimento a tabella non risolto"
    );
    assert!(
        all.contains("\\ref{fig:logo}"),
        "riferimento a figura non risolto"
    );
    assert!(
        all.contains("\\ref{eq:einstein}"),
        "riferimento a equazione non risolto"
    );
    assert!(all.contains("knuth84"), "citazione bibliografica assente");
    assert!(all.contains("\\appendix"), "appendice non avviata");
    // i riferimenti spiegati tra apici inversi (\lstinline!...!) restano letterali
    let outside_code = strip_lstinline(&all);
    for residual in ["@fig:", "@tab:", "@eq:"] {
        assert!(
            !outside_code.contains(residual),
            "riferimento grezzo residuo: {residual}"
        );
    }
}

/// Rimuove i segmenti `\lstinline!...!` (codice inline già reso da Pandoc).
fn strip_lstinline(tex: &str) -> String {
    let mut out = String::new();
    let mut rest = tex;
    while let Some(start) = rest.find("\\lstinline!") {
        out.push_str(&rest[..start]);
        let after = &rest[start + "\\lstinline!".len()..];
        rest = match after.find('!') {
            Some(end) => &after[end + 1..],
            None => "",
        };
    }
    out.push_str(rest);
    out
}

/// Regressione: con `refs.bib` presente una nota fatta solo di un titolo (senza
/// citazioni) usciva vuota da Pandoc 3.9 con --biblatex.
#[test]
fn heading_only_note_survives_with_refs_bib() {
    need_pandoc!();
    let proj = tempfile::tempdir().unwrap();
    fs::write(
        proj.path().join("refs.bib"),
        "@book{k, author={A}, title={T}, year={1}}\n",
    )
    .unwrap();
    let conv = Converter::new(
        &manifest_dir().join("src/latex"),
        proj.path(),
        Duration::from_secs(120),
    )
    .unwrap();
    let tex = conv.convert_markdown("# Alfa\n", "solo-titolo").unwrap();
    assert!(tex.contains("\\chapter{Alfa}"), "{tex}");
}

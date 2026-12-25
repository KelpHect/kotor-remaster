//! Reads the tables and GFF files of whole games.

mod install;

use ke_formats::gff::Gff;
use ke_formats::{ResType, TwoDa};

/// What went wrong with which file.
#[derive(Default)]
struct Failures(Vec<String>);

impl Failures {
    fn check(&mut self, name: &str, result: Result<(), String>) {
        if let Err(problem) = result {
            self.0.push(format!("{name}: {problem}"));
        }
    }

    fn finish(self) {
        let some = &self.0[..self.0.len().min(30)];
        assert!(some.is_empty(), "{} files, among them:\n{}", self.0.len(), some.join("\n"));
    }
}

fn same(written: &[u8], read: &[u8]) -> Result<(), String> {
    match written.iter().zip(read).position(|(a, b)| a != b) {
        Some(place) => Err(format!("byte {place} is another after writing")),
        None if written.len() != read.len() => Err(format!("{} bytes became {}", read.len(), written.len())),
        None => Ok(()),
    }
}

/// Reads a GFF file and writes it back, both into its old places and anew.
fn check_gff(bytes: &[u8]) -> Result<(), String> {
    let gff = Gff::read(bytes).map_err(|error| error.to_string())?;
    same(&gff.write(), bytes)?;
    // The tools for these wrote in another order than the games' own code. The lists of global variables grow in turn.
    if matches!(&gff.kind, b"DLG " | b"GUI " | b"ITP " | b"PTH " | b"BIC " | b"GVT ") {
        return Ok(());
    }
    same(&Gff::new(gff.kind, gff.root).write(), bytes).map_err(|problem| format!("{problem}, written anew"))
}

fn is_gff(bytes: &[u8]) -> bool {
    bytes.get(4..8) == Some(b"V3.2")
}

fn tables_and_gff_files_come_back(install: &str, tables: usize, gff_files: usize) {
    let mut failures = Failures::default();
    let mut counts = (0, 0);
    install::resources(install, &mut |name, id, bytes| {
        if id.kind == ResType::TWO_DA {
            counts.0 += 1;
            let written = TwoDa::read(bytes).and_then(|table| table.write());
            failures.check(name, written.map_err(|error| error.to_string()).and_then(|written| same(&written, bytes)));
        } else if is_gff(bytes) {
            counts.1 += 1;
            failures.check(name, check_gff(bytes));
        }
    });
    failures.finish();
    assert!(counts.0 >= tables && counts.1 >= gff_files, "only {counts:?} files were found");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn k1_tables_and_gff_files_come_back_byte_for_byte() {
    tables_and_gff_files_come_back("KOTOR_INSTALL", 519, 11143);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn k2_tables_and_gff_files_come_back_byte_for_byte() {
    tables_and_gff_files_come_back("KOTOR2_INSTALL", 424, 9620);
}

/// KOTOR_SAVES names a folder with saves that the original wrote.
#[test]
#[ignore = "needs KOTOR_SAVES"]
fn saves_of_the_original_come_back_byte_for_byte() {
    let Some(saves) = std::env::var_os("KOTOR_SAVES") else {
        eprintln!("KOTOR_SAVES isn't set, no saves were read");
        return;
    };
    let mut failures = Failures::default();
    let mut count = 0;
    install::folder(saves.as_ref(), &mut |name, _, bytes| {
        if is_gff(bytes) {
            count += 1;
            failures.check(name, check_gff(bytes));
        }
    });
    failures.finish();
    assert!(count > 0, "the folder has no saves");
}

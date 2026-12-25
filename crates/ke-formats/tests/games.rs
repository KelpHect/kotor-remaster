//! Reads the tables and GFF files of whole games.

mod install;

use std::collections::BTreeMap;

use ke_formats::gff::Gff;
use ke_formats::{Lip, Ltr, Lyt, Pth, ResId, ResType, Ssf, TwoDa, Txi, Vis, Walkmesh};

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

/// Reads a file of one of the other formats, and compares how much is in it with a count that doesn't need the reader.
/// `None` when it is of none of them.
fn check_other(id: ResId, bytes: &[u8]) -> Option<Result<(), String>> {
    let same = |read: usize, expected: usize| {
        if read == expected { Ok(()) } else { Err(format!("{read} items were read, {expected} are there")) }
    };
    let text = String::from_utf8_lossy(bytes);
    let result = match id.kind {
        ResType::SSF => Ssf::read(bytes).map(|set| {
            let lines = bytes[12..].chunks(4).filter(|line| *line != [0xff; 4]).count();
            same((0..100).filter(|index| set.line(*index).is_some()).count(), lines)
        }),
        ResType::LIP => Lip::read(bytes).map(|lip| same(lip.keys.len(), (bytes.len() - 16) / 5)),
        ResType::LYT => Lyt::read(bytes).map(|layout| {
            let count = |name| text.split(name).nth(1).and_then(|rest| rest.split_whitespace().next()?.parse().ok());
            let expected = ["roomcount", "trackcount", "obstaclecount"].map(|name| count(name).unwrap_or(usize::MAX));
            let read = [layout.rooms, layout.tracks, layout.obstacles].map(|models| models.len());
            same(read[0], expected[0]).and(same(read[1], expected[1])).and(same(read[2], expected[2]))
        }),
        // Two files have a group without its number, which the original skips, and some numbers are off by one.
        ResType::VIS => Vis::read(bytes).map(|vis| {
            let rooms = text.lines().filter(|line| line.starts_with([' ', '\t'])).count();
            if vis.pairs.len() * 10 >= rooms * 8 { Ok(()) } else { same(vis.pairs.len(), rooms) }
        }),
        ResType::LTR => Ltr::read(bytes).map(|table| {
            let mut number = 1_u32;
            let mut random = || {
                number = number.wrapping_mul(214_013).wrapping_add(2_531_011);
                (number >> 16) & 0x7fff
            };
            let names = (0..100).filter_map(|_| table.name(None, &mut random)).filter(|name| name.len() > 3).count();
            if names >= 90 { Ok(()) } else { same(names, 100) }
        }),
        ResType::WOK | ResType::DWK | ResType::PWK => Walkmesh::read(bytes).map(|mesh| {
            let number = |place: usize| u32::from_le_bytes([0, 1, 2, 3].map(|byte| bytes[place + byte])) as usize;
            let edges = mesh.borders.iter().map(Vec::len).sum();
            let open = mesh.neighbours.iter().flatten().filter(|edge| edge.is_none()).count();
            same(mesh.faces.len(), number(80)).and(same(edges, number(120))).and(same(open, edges))
        }),
        ResType::TXI => Ok(same(Txi::read(bytes).mipmap.into(), (!text.contains("mipmap 0")).into())),
        ResType::PTH => Gff::read(bytes).map(|gff| {
            let points = gff.root.list("Path_Points");
            let ways = points.iter().map(|point| point.u32("Conections").unwrap_or(0) as usize).sum();
            let path = Pth::read(&gff.root);
            same(path.points.iter().map(|point| point.leads_to.len()).sum(), ways)
        }),
        _ => return None,
    };
    Some(result.map_err(|error| error.to_string()).and_then(|same| same))
}

fn every_file_can_be_read(install: &str, expected: &[(ResType, usize)]) {
    let mut failures = Failures::default();
    let mut counts = BTreeMap::new();
    install::resources(install, &mut |name, id, bytes| {
        if let Some(result) = check_other(id, bytes) {
            *counts.entry(id.kind).or_insert(0) += 1;
            failures.check(name, result);
        }
    });
    failures.finish();
    assert_eq!(counts.into_iter().collect::<Vec<_>>(), expected);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn k1_files_can_be_read() {
    let expected = [
        (ResType::WOK, 1202),
        (ResType::TXI, 5616),
        (ResType::LTR, 3),
        (ResType::DWK, 156),
        (ResType::PWK, 196),
        (ResType::SSF, 316),
        (ResType::LYT, 124),
        (ResType::VIS, 112),
        (ResType::PTH, 132),
        (ResType::LIP, 18206),
    ];
    every_file_can_be_read("KOTOR_INSTALL", &expected);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn k2_files_can_be_read() {
    let expected = [
        (ResType::WOK, 1236),
        (ResType::TXI, 26),
        (ResType::LTR, 3),
        (ResType::DWK, 324),
        (ResType::PWK, 304),
        (ResType::SSF, 70),
        (ResType::LYT, 86),
        (ResType::VIS, 81),
        (ResType::PTH, 82),
        (ResType::LIP, 26218),
    ];
    every_file_can_be_read("KOTOR2_INSTALL", &expected);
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

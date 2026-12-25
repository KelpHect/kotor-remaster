//! Feeds every reader cut-off and damaged copies of small made-up files. A reader may refuse them or read them, but it must
//! not panic, hang or make a lot out of a little.

use ke_formats::TwoDa;
use ke_formats::gff::{Field, Gff, Label, LocString, Struct, Value};
use ke_math::Vec3;

/// SplitMix64: the same numbers in every run.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    }

    fn below(&mut self, end: usize) -> usize {
        (self.next() % end as u64) as usize
    }
}

/// `read` returns how large the result is in bytes, when there is one.
fn damage(original: &[u8], read: impl Fn(&[u8]) -> Option<usize>) {
    let check = |bytes: &[u8]| {
        let size = read(bytes).unwrap_or(0);
        assert!(size <= 64 * bytes.len() + 4096, "{} bytes became {size}", bytes.len());
    };
    assert!(read(original).is_some(), "the undamaged file is read");
    (0..original.len()).for_each(|length| check(&original[..length]));
    let mut random = Random(1);
    for _ in 0..20_000 {
        let mut bytes = original.to_vec();
        for _ in 0..=random.below(3) {
            let place = random.below(bytes.len());
            match random.below(4) {
                0 => bytes[place] = random.next() as u8,
                1 => bytes[place] ^= 1 << random.below(8),
                2 => {
                    let extremes =
                        [0, 1, 2, 0xff, 0xffff, 0x7fff_ffff, 0x8000_0000, 0xffff_fffc, 0xffff_ffff, bytes.len() as u32];
                    let number = extremes[random.below(extremes.len())].to_le_bytes();
                    let place = place / 4 * 4;
                    bytes.iter_mut().skip(place).zip(number).for_each(|(byte, new)| *byte = new);
                }
                _ => bytes.truncate(place.max(1)),
            }
        }
        check(&bytes);
    }
}

#[test]
fn two_da_in_binary_form() {
    let table = TwoDa::read(b"2DA V2.0\n\nlabel cost size\n0 sword 10 1.5\n1 axe **** 2\n2 sword 0x10 ****\n")
        .expect("a table");
    damage(&table.write().expect("little text"), read_two_da);
}

#[test]
fn two_da_in_text_form() {
    damage(b"2DA V2.0\r\nDEFAULT: 1\r\n  label \"the cost\" size\r\n0 \"long sword\" 10 1.5\r\n1 axe ****\r\n2 a 0x10 -1e5\r\n", read_two_da);
}

fn read_two_da(bytes: &[u8]) -> Option<usize> {
    let table = TwoDa::read(bytes).ok()?;
    assert!(table.row("no such label").is_none());
    let mut size = 0;
    for name in table.columns() {
        let column = table.column(name);
        for row in 0..=table.rows() {
            size += 4 + table.text(row, column).map_or(0, str::len);
        }
    }
    Some(size)
}

#[test]
fn gff() {
    let structure = |id, fields: Vec<(&str, Value)>| Struct {
        id,
        fields: fields.into_iter().map(|(label, value)| Field { label: Label::new(label), value }).collect(),
    };
    let item = |id| {
        structure(id, vec![("Name", Value::String(b"blaster".to_vec())), ("Props", Value::List(vec![Struct::new(1)]))])
    };
    let name = LocString { strref: Some(7), texts: vec![(0, b"Trask".to_vec()), (3, b"Trasque".to_vec())] };
    let root = structure(
        u32::MAX,
        vec![
            ("Tag", Value::String(b"end_trask".to_vec())),
            ("Items", Value::List(vec![item(0), item(1), item(2)])),
            ("Name", Value::LocString(name)),
            ("Template", Value::ResRef(b"end_trask".to_vec())),
            ("Place", Value::Struct(structure(5, vec![("Position", Value::Vec3(Vec3::new(1.0, 2.0, 3.0)))]))),
            ("Data", Value::Binary(vec![1, 2, 3, 4])),
            ("Turn", Value::Quat([1.0, 0.0, 0.0, 0.0])),
            ("Hp", Value::I16(20)),
            ("Big", Value::F64(0.5)),
        ],
    );
    damage(&Gff::new(*b"UTC ", root).write(), |bytes| {
        let gff = Gff::read(bytes).ok()?;
        let written = gff.write();
        let again = Gff::read(&written).expect("what was written can be read");
        assert_eq!(again.write(), written);
        Some(written.len())
    });
}

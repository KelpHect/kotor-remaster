//! Numbers and words in text files, as the original's C library reads them: as much of the start of a text as fits, and 0
//! when nothing does.

/// A decimal number, as `%d` and `atol` read it. Too large numbers wrap around.
pub(crate) fn int(text: &str) -> i32 {
    signed(text, |digits| digits_to_int(digits, 10))
}

/// A number as `%i` reads it: octal after a `0`, hexadecimal after `0x`, else decimal.
pub(crate) fn any_int(text: &str) -> i32 {
    signed(text, |digits| match digits.as_bytes() {
        [b'0', b'x' | b'X', ..] => digits_to_int(&digits[2..], 16),
        [b'0', ..] => digits_to_int(digits, 8),
        _ => digits_to_int(digits, 10),
    })
}

fn signed(text: &str, number: impl Fn(&str) -> i32) -> i32 {
    let text = text.trim_ascii_start();
    let number = number(text.strip_prefix(['+', '-']).unwrap_or(text));
    if text.starts_with('-') { number.wrapping_neg() } else { number }
}

fn digits_to_int(digits: &str, base: u32) -> i32 {
    let digits = digits.chars().map_while(|digit| digit.to_digit(base));
    digits.fold(0_u32, |number, digit| number.wrapping_mul(base).wrapping_add(digit)) as i32
}

/// A number as `%f` reads it.
pub(crate) fn float(text: &str) -> f32 {
    let text = text.trim_ascii_start();
    let bytes = text.as_bytes();
    let digits = |from: usize| bytes[from..].iter().take_while(|byte| byte.is_ascii_digit()).count();
    let sign = |at: usize| usize::from(matches!(bytes.get(at), Some(b'+' | b'-')));
    let mut end = sign(0);
    end += digits(end);
    if bytes.get(end) == Some(&b'.') {
        end += 1 + digits(end + 1);
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let start = end + 1 + sign(end + 1);
        let exponent = digits(start);
        if exponent > 0 {
            end = start + exponent;
        }
    }
    text[..end].parse().unwrap_or(0.0)
}

/// The numbers at the start of a list of words, with 0 for the missing ones.
pub(crate) fn floats<'a, const N: usize>(words: &mut impl Iterator<Item = &'a str>) -> [f32; N] {
    std::array::from_fn(|_| words.next().map_or(0.0, float))
}

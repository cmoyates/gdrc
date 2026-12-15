//! Utilities for Minecraft's NBT and SNBT formats (port of `gdpc.nbt_tools`).

use std::fmt::Write as _;
use std::io;
use std::path::Path;

use crate::nbt::{NbtError, NbtFile, Tag};

/// Recursively converts an NBT tag to an SNBT string, exactly as gdpc's `nbtToSnbt` does.
///
/// gdpc's format has some quirks that this keeps: strings use Python's `repr` (single quotes
/// unless the string contains a single quote and no double quote; Python escapes), compound
/// keys are never quoted, floats use Python's float `repr`, and byte arrays print unsigned
/// values.
#[must_use]
pub fn nbt_to_snbt(tag: &Tag) -> String {
    let mut out = String::new();
    write_snbt(&mut out, tag);
    out
}

/// Converts an NBT file's root compound to SNBT (gdpc: `nbtToSnbt(nbtFile)`).
#[must_use]
pub fn nbt_file_to_snbt(file: &NbtFile) -> String {
    let mut out = String::new();
    write_compound(&mut out, file.root.iter());
    out
}

fn write_compound<'a>(out: &mut String, entries: impl Iterator<Item = (&'a str, &'a Tag)>) {
    out.push('{');
    for (index, (key, value)) in entries.enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(key);
        out.push(':');
        write_snbt(out, value);
    }
    out.push('}');
}

fn write_joined<T>(
    out: &mut String,
    prefix: &str,
    values: &[T],
    mut item: impl FnMut(&mut String, &T),
) {
    out.push('[');
    out.push_str(prefix);
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        item(out, value);
    }
    out.push(']');
}

fn write_snbt(out: &mut String, tag: &Tag) {
    // `write!` to a String cannot fail.
    match tag {
        Tag::List(list) => write_joined(out, "", &list.items, write_snbt),
        Tag::Compound(compound) => write_compound(out, compound.iter()),
        Tag::ByteArray(values) => write_joined(out, "B;", values, |o, v| {
            let _ = write!(o, "{v}b");
        }),
        Tag::IntArray(values) => write_joined(out, "I;", values, |o, v| {
            let _ = write!(o, "{v}");
        }),
        Tag::LongArray(values) => write_joined(out, "L;", values, |o, v| {
            let _ = write!(o, "{v}l");
        }),
        Tag::Byte(v) => {
            let _ = write!(out, "{v}b");
        }
        Tag::Short(v) => {
            let _ = write!(out, "{v}s");
        }
        Tag::Int(v) => {
            let _ = write!(out, "{v}");
        }
        Tag::Long(v) => {
            let _ = write!(out, "{v}l");
        }
        Tag::Float(v) => {
            out.push_str(&python_float_repr(f64::from(*v)));
            out.push('f');
        }
        Tag::Double(v) => {
            out.push_str(&python_float_repr(*v));
            out.push('d');
        }
        Tag::String(value) => out.push_str(&python_str_repr(value)),
    }
}

/// Python's `repr()` of a float: the shortest round-trip digits, in scientific notation when the
/// exponent is below -4 or at least 16.
pub(crate) fn python_float_repr(value: f64) -> String {
    if value.is_nan() {
        return "nan".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 { "inf" } else { "-inf" }.to_owned();
    }
    if value == 0.0 {
        return if value.is_sign_negative() {
            "-0.0"
        } else {
            "0.0"
        }
        .to_owned();
    }
    let scientific = format!("{value:e}");
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let (sign, mantissa) = mantissa
        .strip_prefix('-')
        .map_or(("", mantissa), |m| ("-", m));
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let digit_count = i32::try_from(digits.len()).unwrap_or(i32::MAX);
    let body = if (-4..16).contains(&exponent) {
        if exponent >= 0 {
            let integer_len = exponent.saturating_add(1);
            if digit_count <= integer_len {
                let zeros = usize::try_from(integer_len.saturating_sub(digit_count)).unwrap_or(0);
                format!("{digits}{}.0", "0".repeat(zeros))
            } else {
                let split = usize::try_from(integer_len).unwrap_or(0);
                let (integer, fraction) = digits.split_at_checked(split).unwrap_or((&digits, ""));
                format!("{integer}.{fraction}")
            }
        } else {
            let zeros = usize::try_from(exponent.saturating_neg().saturating_sub(1)).unwrap_or(0);
            format!("0.{}{digits}", "0".repeat(zeros))
        }
    } else {
        let (first, rest) = digits.split_at(1);
        let fraction = if rest.is_empty() {
            String::new()
        } else {
            format!(".{rest}")
        };
        let exponent_sign = if exponent < 0 { '-' } else { '+' };
        format!(
            "{first}{fraction}e{exponent_sign}{:02}",
            exponent.unsigned_abs()
        )
    };
    format!("{sign}{body}")
}

/// Python's `repr()` of a string.
///
/// Python escapes every non-printable character; this escapes control characters and
/// whitespace other than the space, which covers the characters that occur in practice
/// (see PORTING.md).
pub(crate) fn python_str_repr(value: &str) -> String {
    let quote = if value.contains('\'') && !value.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::with_capacity(value.len().saturating_add(2));
    out.push(quote);
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if c.is_control() || (c.is_whitespace() && c != ' ') => {
                let code = u32::from(c);
                let _ = if code < 0x100 {
                    write!(out, "\\x{code:02x}")
                } else if code < 0x1_0000 {
                    write!(out, "\\u{code:04x}")
                } else {
                    write!(out, "\\U{code:08x}")
                };
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// Reads a gzip-compressed NBT file.
///
/// # Errors
///
/// Returns an error if the file cannot be read or is not valid compressed NBT.
pub fn parse_nbt_file(file_path: impl AsRef<Path>) -> Result<NbtFile, NbtError> {
    NbtFile::from_gzip_bytes(&std::fs::read(file_path)?)
}

/// Saves an NBT file, gzip-compressed (gdpc: `saveNbtFile(path, nbtFile)`).
///
/// # Errors
///
/// Returns any I/O error.
pub fn save_nbt_file(file_path: impl AsRef<Path>, data: &NbtFile) -> io::Result<()> {
    std::fs::write(file_path, data.to_gzip_bytes()?)
}

/// Saves raw bytes (gdpc: `saveNbtFile(path, bytes)`).
///
/// # Errors
///
/// Returns any I/O error.
pub fn save_nbt_bytes(file_path: impl AsRef<Path>, data: &[u8]) -> io::Result<()> {
    std::fs::write(file_path, data)
}

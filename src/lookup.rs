//! Lists of block IDs, biomes, colors and more (port of `gdpc.lookup`).
//!
//! **Deprecated upstream**: gdpc will remove this module because its block categories are
//! maintained by hand for one Minecraft version. It is ported for completeness; consider
//! [minecraft-data](https://github.com/PrismarineJS/minecraft-data) instead.
//!
//! The constants are generated from gdpc. Python sets become slices sorted in ascending order
//! (with `None` first in sets that contain it); dicts become slices of `(key, value)` pairs in
//! gdpc's insertion order, except `BLOCK_TO_COLOR` and `CONTAINER_BLOCK_TO_INVENTORY_SIZE`,
//! which are sorted by key.

use std::collections::BTreeSet;

use thiserror::Error;

mod data;

pub use data::*;

/// Extensions for [`variate`] (gdpc: `None`, a `str`, or an iterable of optional strings).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Extensions<'a> {
    /// No extensions: the variations are used as they are.
    None,
    /// One extension for every variation.
    One(&'a str),
    /// Every combination of variation and extension. A `None` extension leaves the variation
    /// as it is.
    Many(&'a [Option<&'a str>]),
}

/// A `None` variation combined with a `None` extension in [`variate`] (gdpc: `TypeError`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("sequence item 0: expected str instance, NoneType found")]
pub struct VariateTypeError;

/// Generates block variations.
///
/// For each variation, each extension is appended (or prepended if `is_prefix`) with
/// `separator`. If `namespace` is not `None`, each result is prefixed with `"<namespace>:"`.
///
/// Preserved quirk: with [`Extensions::None`], a `None` variation becomes the string `"None"`.
///
/// # Errors
///
/// Returns [`VariateTypeError`] (gdpc: `TypeError`) if a `None` variation is combined with a
/// `None` extension.
pub fn variate<'a>(
    variations: impl IntoIterator<Item = impl Into<Option<&'a str>>>,
    extensions: Extensions<'_>,
    is_prefix: bool,
    separator: &str,
    namespace: Option<&str>,
) -> Result<BTreeSet<String>, VariateTypeError> {
    let variations: Vec<Option<&str>> = variations.into_iter().map(Into::into).collect();
    let prefix = namespace.map_or_else(String::new, |namespace| format!("{namespace}:"));
    let joined: BTreeSet<String> = match extensions {
        Extensions::None => variations
            .iter()
            .map(|variation| Ok(variation.unwrap_or("None").to_owned()))
            .collect::<Result<_, _>>()?,
        Extensions::One(extension) => variations
            .iter()
            .map(|&variation| join(variation, Some(extension), is_prefix, separator))
            .collect::<Result<_, _>>()?,
        Extensions::Many(extensions) => variations
            .iter()
            .flat_map(|&variation| {
                extensions
                    .iter()
                    .map(move |&extension| join(variation, extension, is_prefix, separator))
            })
            .collect::<Result<_, _>>()?,
    };
    Ok(joined
        .into_iter()
        .map(|joined| format!("{prefix}{joined}"))
        .collect())
}

fn join(
    variation: Option<&str>,
    extension: Option<&str>,
    is_prefix: bool,
    separator: &str,
) -> Result<String, VariateTypeError> {
    let (first, second) = if is_prefix {
        (extension, variation)
    } else {
        (variation, extension)
    };
    match (first, second) {
        (Some(first), Some(second)) => Ok(format!("{first}{separator}{second}")),
        (Some(only), None) | (None, Some(only)) => Ok(only.to_owned()),
        (None, None) => Err(VariateTypeError),
    }
}

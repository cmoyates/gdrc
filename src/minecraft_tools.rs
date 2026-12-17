//! Minecraft-specific utilities: SNBT for signs, books and lecterns, and more (port of
//! `gdpc.minecraft_tools`).

use std::fmt::Write as _;

use glam::IVec2;
use thiserror::Error;

use crate::block::{Block, BlockStates};
use crate::error::{OverflowError, TryArith};
use crate::lookup;
use crate::nbt_tools::python_str_repr;
use crate::vector_tools::Rect;

const BOOK_CHARACTERS_PER_PAGE: i64 = 255;
const BOOK_LINES_PER_PAGE: i64 = 14;
const BOOK_PIXELS_PER_LINE: i64 = 114;

/// Width in pixels of a character in a book (without the 1-pixel spacing). Characters outside
/// GDPC's table are assumed to be 9 wide, the widest supported character.
const fn char_width(c: char) -> i64 {
    match c {
        'i' | '!' | '|' | ':' | ';' | '\'' | ',' | '.' => 1,
        'l' | '`' => 2,
        'I' | 't' | ' ' | '*' | '(' | ')' | '[' | ']' | '{' | '}' | '"' => 3,
        'f' | 'k' | '<' | '>' => 4,
        '@' | '~' => 6,
        c if c.is_ascii_alphanumeric() => 5,
        '#' | '$' | '£' | '%' | '^' | '&' | '_' | '-' | '+' | '=' | '\\' | '?' | '/' => 5,
        _ => 9,
    }
}

/// Width of `word` in pixels, including 1 pixel of spacing between characters.
fn font_width(word: &[char]) -> Result<i64, OverflowError> {
    word.iter()
        .try_fold(-1_i64, |width, &c| width.try_add(char_width(c))?.try_add(1))
}

/// Python's `json.dumps` of a string (with the default `ensure_ascii=True`).
pub(crate) fn python_json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len().saturating_add(2));
    out.push('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ' '..='~' => out.push(c),
            c => {
                let mut units = [0; 2];
                for unit in c.encode_utf16(&mut units) {
                    let _ = write!(out, "\\u{unit:04x}");
                }
            }
        }
    }
    out.push('"');
    out
}

/// A double-quoted SNBT string (Minecraft 1.21.5+ escapes: `\\`, `\"`, `\n`, `\t`, `\r`, `\b`,
/// `\f`, and `\uXXXX` for other control characters).
fn snbt_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len().saturating_add(2));
    out.push('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A plain text component in `format`: an SNBT string, or GDPC's
/// `repr(json.dumps({"text": text}))`.
fn text_component(text: &str, format: TextFormat) -> String {
    match format {
        TextFormat::Snbt => snbt_string(text),
        TextFormat::Json => python_str_repr(&format!("{{\"text\": {}}}", python_json_string(text))),
    }
}

// =================================================================================================
// SNBT generation utilities
// =================================================================================================

/// The format of text in sign, book and lectern data.
///
/// Minecraft 1.21.5 changed text components in NBT from JSON strings to SNBT values: a JSON
/// string is then shown as literal text, so signs and books written in the old format show raw
/// JSON.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum TextFormat {
    /// SNBT text components, for Minecraft 1.21.5 and later (GDRC's default). Also writes the
    /// current field names: `color`, `has_glowing_text`, `minecraft:lore`, `count: 1`, and the
    /// lectern's `Page` beside its `Book`.
    #[default]
    Snbt,
    /// GDPC's output, for Minecraft 1.20.5 to 1.21.4: JSON text in SNBT strings, the pre-1.20
    /// sign fields `Color` and `GlowingText` (ignored by current versions), `"lore"`,
    /// `Count: 1b`, and the lectern's `Page` inside the book item.
    Json,
}

/// The text on one side of a sign.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SignSide<'a> {
    /// The four lines of text.
    pub lines: [&'a str; 4],
    /// Text color, such as `"red"`. Empty for the default.
    pub color: &'a str,
    /// Whether the text glows.
    pub is_glowing: bool,
}

/// The contents of a sign (GDPC: the keyword arguments of `signData`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SignData<'a> {
    /// The front side.
    pub front: SignSide<'a>,
    /// The back side.
    pub back: SignSide<'a>,
    /// Whether the sign is waxed (cannot be edited).
    pub is_waxed: bool,
    /// The text format (GDRC addition; GDPC always writes [`TextFormat::Json`]).
    pub format: TextFormat,
}

fn sign_side_compound(side: &SignSide<'_>, format: TextFormat) -> String {
    let messages: Vec<String> = side
        .lines
        .iter()
        .map(|line| text_component(line, format))
        .collect();
    let mut fields = vec![format!("messages: [{}]", messages.join(","))];
    match format {
        TextFormat::Snbt => {
            if !side.color.is_empty() {
                fields.push(format!("color: {}", snbt_string(side.color)));
            }
            if side.is_glowing {
                fields.push("has_glowing_text: 1b".to_owned());
            }
        }
        TextFormat::Json => {
            if !side.color.is_empty() {
                fields.push(format!("Color: {}", python_str_repr(side.color)));
            }
            if side.is_glowing {
                fields.push("GlowingText: 1b".to_owned());
            }
        }
    }
    format!("{{{}}}", fields.join(","))
}

/// Returns an SNBT string with sign data.
#[must_use]
pub fn sign_data(sign: &SignData<'_>) -> String {
    let mut fields = vec![
        format!(
            "front_text: {}",
            sign_side_compound(&sign.front, sign.format)
        ),
        format!("back_text: {}", sign_side_compound(&sign.back, sign.format)),
    ];
    if sign.is_waxed {
        fields.push("is_waxed: 1b".to_owned());
    }
    format!("{{{}}}", fields.join(","))
}

/// A book on a lectern, open at a page (GDPC: `bookData` and `page`; the page only exists with
/// a book).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LecternBook<'a> {
    /// An SNBT string defining a book, such as the output of [`book_data`].
    pub data: &'a str,
    /// The page it is open at.
    pub page: i32,
    /// The format of the item stack and page (GDRC addition; GDPC always writes
    /// [`TextFormat::Json`]). Use the same format as `data`.
    pub format: TextFormat,
}

/// Returns an SNBT string with lectern data, or `""` without a book.
#[must_use]
pub fn lectern_data(book: Option<LecternBook<'_>>) -> String {
    book.map_or_else(String::new, |LecternBook { data, page, format }| match format {
        TextFormat::Snbt => format!(
            "{{Book: {{id: \"minecraft:written_book\", count: 1, components: {data}}}, Page: {page}}}"
        ),
        TextFormat::Json => format!(
            "{{Book: {{id: \"minecraft:written_book\", Count: 1b, components: {data}, Page: {page}}}}}"
        ),
    })
}

/// The metadata of a written book (GDPC: the keyword arguments of `bookData`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookOptions<'a> {
    /// Book title.
    pub title: &'a str,
    /// Book author.
    pub author: &'a str,
    /// Description shown in the tooltip.
    pub description: &'a str,
    /// Color of the description.
    pub description_color: &'a str,
    /// Whether the description is italic.
    pub description_is_italic: bool,
    /// The text format (GDRC addition; GDPC always writes [`TextFormat::Json`]).
    pub format: TextFormat,
}

impl Default for BookOptions<'_> {
    /// GDPC's defaults: "Chronicle" by "Anonymous", "I wonder what's inside?" in gold italics,
    /// with GDRC's default [`TextFormat::Snbt`].
    fn default() -> Self {
        Self {
            title: "Chronicle",
            author: "Anonymous",
            description: "I wonder what's inside?",
            description_color: "gold",
            description_is_italic: true,
            format: TextFormat::default(),
        }
    }
}

/// Lays out book text into pages (the inner state of GDPC's `bookData`).
struct BookWriter {
    characters_left: i64,
    lines_left: i64,
    pixels_left: i64,
    to_print: String,
    pages: Vec<String>,
}

impl BookWriter {
    /// Appends `text` to the current (last) page.
    fn push_to_page(&mut self, text: &str) {
        match self.pages.last_mut() {
            Some(page) => page.push_str(text),
            None => self.pages.push(text.to_owned()),
        }
    }

    fn print_line(&mut self) -> Result<(), OverflowError> {
        let spaces_left = self.pixels_left.div_euclid(4).try_add(3)?;
        let spaces = |count: i64| " ".repeat(usize::try_from(count).unwrap_or(0));
        let to_print = std::mem::take(&mut self.to_print);
        let aligned = match (to_print.strip_prefix("\\c"), to_print.strip_prefix("\\r")) {
            (Some(text), _) => {
                let half = spaces(spaces_left.div_euclid(2));
                Some(format!("{half}{}{half}", drop_last_char(text)))
            }
            (None, Some(text)) => Some(format!("{}{}", spaces(spaces_left), drop_last_char(text))),
            (None, None) => None,
        };
        let line = aligned.unwrap_or(to_print);
        self.push_to_page(&line);
        Ok(())
    }

    fn new_line(&mut self) -> Result<(), OverflowError> {
        self.print_line()?;
        if self.characters_left < 2 || self.lines_left < 1 {
            return self.new_page();
        }
        self.characters_left = self.characters_left.try_sub(2)?;
        self.lines_left = self.lines_left.try_sub(1)?;
        self.pixels_left = BOOK_PIXELS_PER_LINE;
        self.push_to_page("\n");
        Ok(())
    }

    fn new_page(&mut self) -> Result<(), OverflowError> {
        self.print_line()?;
        self.characters_left = BOOK_CHARACTERS_PER_PAGE;
        self.lines_left = BOOK_LINES_PER_PAGE;
        self.pixels_left = BOOK_PIXELS_PER_LINE;
        self.pages.push(String::new());
        Ok(())
    }

    fn write_word(&mut self, word: &str) -> Result<(), OverflowError> {
        let space_width = font_width(&[' '])?;
        let mut word: Vec<char> = word.chars().collect();
        if self.pixels_left != BOOK_PIXELS_PER_LINE {
            if self.characters_left < 1 {
                self.new_page()?;
            } else if self.pixels_left < space_width {
                self.new_line()?;
            } else {
                self.to_print.push(' ');
                self.characters_left = self.characters_left.try_sub(1)?;
                self.pixels_left = self.pixels_left.try_sub(space_width)?;
            }
        }
        let mut width = font_width(&word)?;
        if width > self.pixels_left {
            if width > BOOK_PIXELS_PER_LINE {
                // Cut the word to fit.
                let mut cut = 0_usize;
                for &letter in &word {
                    let letter_width = font_width(&[letter])?.try_add(1)?;
                    if letter_width > self.pixels_left {
                        self.new_line()?;
                    }
                    self.to_print.push(letter);
                    width = width.try_sub(letter_width)?;
                    cut = cut.try_add(1)?;
                    self.characters_left = self.characters_left.try_sub(1)?;
                    self.pixels_left = self.pixels_left.try_sub(letter_width)?;
                    if width <= self.pixels_left {
                        break;
                    }
                }
                word = word.into_iter().skip(cut).collect();
            } else {
                self.new_line()?;
            }
        }
        let length = i64::try_from(word.len())?;
        if length > self.characters_left {
            self.new_page()?;
        }
        self.to_print.extend(word);
        self.characters_left = self.characters_left.try_sub(length)?;
        self.pixels_left = self.pixels_left.try_sub(width)?;
        Ok(())
    }
}

/// `text[:-1]`.
fn drop_last_char(text: &str) -> &str {
    let mut chars = text.chars();
    chars.next_back();
    chars.as_str()
}

/// Whitespace as Python's `str.split()` sees it: Rust's Unicode whitespace plus the ASCII
/// information separators U+001C..U+001F.
fn is_python_whitespace(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// Returns an SNBT string with written book data.
///
/// The text is laid out into lines and pages using Minecraft's font widths. Special
/// characters: `\n` starts a new line, `\f` a new page, and `§` followed by a code formats
/// text. A page that starts with `\\s` (two backslashes and `s`) is printed as it is. A line
/// that starts with `\c` (backslash, `c`) is centered; one that starts with `\r` is
/// right-aligned.
///
/// Preserved quirks: GDPC's 100-page limit is never applied, and centered or right-aligned
/// lines lose their last character.
///
/// # Errors
///
/// Overflow if the layout computations overflow (only for absurdly long words).
pub fn book_data(text: &str, options: &BookOptions<'_>) -> Result<String, OverflowError> {
    let mut writer = BookWriter {
        characters_left: BOOK_CHARACTERS_PER_PAGE,
        lines_left: BOOK_LINES_PER_PAGE,
        pixels_left: BOOK_PIXELS_PER_LINE,
        to_print: String::new(),
        pages: vec![String::new()],
    };
    for page in text.split('\u{c}') {
        if let Some(raw) = page.strip_prefix("\\\\s") {
            writer.push_to_page(raw);
            writer.new_page()?;
            continue;
        }
        for line in page.split('\n') {
            writer.to_print.clear();
            for word in line
                .split(is_python_whitespace)
                .filter(|word| !word.is_empty())
            {
                writer.write_word(word)?;
            }
            writer.new_line()?;
        }
        writer.new_page()?;
    }
    writer.pages.pop();

    let pages: Vec<String> = writer
        .pages
        .iter()
        .map(|page| text_component(page, options.format))
        .collect();
    Ok(match options.format {
        TextFormat::Snbt => format!(
            "{{\"minecraft:written_book_content\": {{title: {}, author: {}, pages: [{}]}},\"minecraft:lore\": [{{text: {}, color: {}, italic: {}}}]}}",
            snbt_string(options.title),
            snbt_string(options.author),
            pages.join(","),
            snbt_string(options.description),
            snbt_string(options.description_color),
            if options.description_is_italic {
                "1b"
            } else {
                "0b"
            },
        ),
        TextFormat::Json => {
            let lore = format!(
                "{{\"text\": {}, \"color\": {}, \"italic\": {}}}",
                python_json_string(options.description),
                python_json_string(options.description_color),
                options.description_is_italic,
            );
            format!(
                "{{\"minecraft:written_book_content\": {{title: {}, author: {}, pages: [{}]}},\"lore\": [{}]}}",
                python_str_repr(options.title),
                python_str_repr(options.author),
                pages.join(","),
                python_str_repr(&lore),
            )
        }
    })
}

// =================================================================================================
// Block generating utilities
// =================================================================================================

/// How a sign is mounted (GDPC: the `wall` flag, which selects whether `facing` or `rotation` is
/// used; the other one is ignored).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SignMount<'a> {
    /// A wall sign, with a "facing" state such as `"north"`.
    Wall {
        /// The "facing" block state.
        facing: &'a str,
    },
    /// A standing sign, with a "rotation" state from `"0"` to `"15"`.
    Standing {
        /// The "rotation" block state.
        rotation: &'a str,
    },
}

/// Returns a sign block.
#[must_use]
pub fn sign_block(wood: &str, mount: SignMount<'_>, sign: &SignData<'_>) -> Block {
    let (id, states) = match mount {
        SignMount::Wall { facing } => (
            format!("minecraft:{wood}_wall_sign"),
            BlockStates::from([("facing", facing)]),
        ),
        SignMount::Standing { rotation } => (
            format!("minecraft:{wood}_sign"),
            BlockStates::from([("rotation", rotation)]),
        ),
    };
    Block {
        id: Some(id.into()),
        states,
        data: Some(sign_data(sign).into()),
    }
}

/// Returns a lectern block, holding `book` if given.
#[must_use]
pub fn lectern_block(facing: &str, book: Option<LecternBook<'_>>) -> Block {
    let has_book = if book.is_some() { "true" } else { "false" };
    Block {
        id: Some("minecraft:lectern".into()),
        states: BlockStates::from([("facing", facing), ("has_book", has_book)]),
        data: Some(lectern_data(book).into()),
    }
}

// =================================================================================================
// Misc. utilities
// =================================================================================================

/// An inventory position outside the inventory (GDPC: `ValueError`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("{position} is not between (0, 0) and {inventory_size}!")]
pub struct InventoryPositionError {
    /// The position.
    pub position: IVec2,
    /// The inventory size.
    pub inventory_size: IVec2,
}

/// Returns the flat index of the slot at `position` in an inventory of size `inventory_size`.
///
/// # Errors
///
/// Returns [`InventoryPositionError`] (GDPC: `ValueError`) if `position` is outside the
/// inventory.
pub fn position_to_inventory_index(
    position: IVec2,
    inventory_size: IVec2,
) -> Result<i32, InventoryPositionError> {
    let error = InventoryPositionError {
        position,
        inventory_size,
    };
    if !Rect::new(IVec2::ZERO, inventory_size).contains(position) {
        return Err(error);
    }
    // Inside the inventory, the index is below `inventory_size.x * inventory_size.y`, which is
    // still checked.
    position
        .y
        .checked_mul(inventory_size.x)
        .and_then(|row| row.checked_add(position.x))
        .ok_or(error)
}

/// Returns the perceived obtrusiveness of `block`, from 0 (invisible) to 4 (opaque).
#[deprecated(note = "Deprecated along with the lookup module.")]
#[must_use]
pub fn get_obtrusiveness(block: &Block) -> u8 {
    let Some(id) = block.id.as_deref().filter(|id| !id.is_empty()) else {
        return 0;
    };
    let contains = |set: &[&str]| set.binary_search(&id).is_ok();
    if contains(lookup::INVISIBLE) {
        0
    } else if contains(lookup::FILTERING) {
        1
    } else if contains(lookup::UNOBTRUSIVE) {
        2
    } else if contains(lookup::OBTRUSIVE) {
        3
    } else {
        4
    }
}

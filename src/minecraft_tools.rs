//! Minecraft-specific utilities: SNBT for signs, books and lecterns, and more (port of
//! `gdpc.minecraft_tools`).

use std::fmt::Write as _;

use glam::IVec2;

use crate::block::{Block, BlockStates};
use crate::lookup;
use crate::nbt_tools::python_str_repr;
use crate::vector_tools::Rect;

const BOOK_CHARACTERS_PER_PAGE: i64 = 255;
const BOOK_LINES_PER_PAGE: i64 = 14;
const BOOK_PIXELS_PER_LINE: i64 = 114;

/// Width in pixels of a character in a book (without the 1-pixel spacing). Characters outside
/// gdpc's table are assumed to be 9 wide, the widest supported character.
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
fn font_width(word: &[char]) -> i64 {
    word.iter().map(|&c| char_width(c) + 1).sum::<i64>() - 1
}

/// Python's `json.dumps` of a string (with the default `ensure_ascii=True`).
pub(crate) fn python_json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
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

/// `repr(json.dumps({"text": text}))`, the form gdpc uses for sign and book text.
fn text_component(text: &str) -> String {
    python_str_repr(&format!("{{\"text\": {}}}", python_json_string(text)))
}

// =================================================================================================
// SNBT generation utilities
// =================================================================================================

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

/// The contents of a sign (gdpc: the keyword arguments of `signData`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SignData<'a> {
    /// The front side.
    pub front: SignSide<'a>,
    /// The back side.
    pub back: SignSide<'a>,
    /// Whether the sign is waxed (cannot be edited).
    pub is_waxed: bool,
}

fn sign_side_compound(side: &SignSide<'_>) -> String {
    let messages: Vec<String> = side.lines.iter().map(|line| text_component(line)).collect();
    let mut fields = vec![format!("messages: [{}]", messages.join(","))];
    if !side.color.is_empty() {
        fields.push(format!("Color: {}", python_str_repr(side.color)));
    }
    if side.is_glowing {
        fields.push("GlowingText: 1b".to_owned());
    }
    format!("{{{}}}", fields.join(","))
}

/// Returns an SNBT string with sign data.
#[must_use]
pub fn sign_data(sign: &SignData<'_>) -> String {
    let mut fields = vec![
        format!("front_text: {}", sign_side_compound(&sign.front)),
        format!("back_text: {}", sign_side_compound(&sign.back)),
    ];
    if sign.is_waxed {
        fields.push("is_waxed: 1b".to_owned());
    }
    format!("{{{}}}", fields.join(","))
}

/// Returns an SNBT string with lectern data, or `""` if `book_data` is `None`.
///
/// `book_data` should be an SNBT string defining a book, such as the output of [`book_data`].
#[must_use]
pub fn lectern_data(book_data: Option<&str>, page: i32) -> String {
    match book_data {
        None => String::new(),
        Some(book_data) => format!(
            "{{Book: {{id: \"minecraft:written_book\", Count: 1b, components: {book_data}, Page: {page}}}}}"
        ),
    }
}

/// The metadata of a written book (gdpc: the keyword arguments of `bookData`).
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
}

impl Default for BookOptions<'_> {
    /// gdpc's defaults: "Chronicle" by "Anonymous", "I wonder what's inside?" in gold italics.
    fn default() -> Self {
        Self {
            title: "Chronicle",
            author: "Anonymous",
            description: "I wonder what's inside?",
            description_color: "gold",
            description_is_italic: true,
        }
    }
}

/// Lays out book text into pages (the inner state of gdpc's `bookData`).
struct BookWriter {
    characters_left: i64,
    lines_left: i64,
    pixels_left: i64,
    to_print: String,
    pages: Vec<String>,
}

impl BookWriter {
    fn current_page(&mut self) -> &mut String {
        if self.pages.is_empty() {
            self.pages.push(String::new());
        }
        let last = self.pages.len() - 1;
        &mut self.pages[last]
    }

    fn print_line(&mut self) {
        let spaces_left = self.pixels_left.div_euclid(4) + 3;
        let spaces = |count: i64| " ".repeat(usize::try_from(count).unwrap_or(0));
        let to_print = std::mem::take(&mut self.to_print);
        let line = if let Some(text) = to_print.strip_prefix("\\c") {
            let half = spaces(spaces_left.div_euclid(2));
            format!("{half}{}{half}", drop_last_char(text))
        } else if let Some(text) = to_print.strip_prefix("\\r") {
            format!("{}{}", spaces(spaces_left), drop_last_char(text))
        } else {
            to_print
        };
        self.current_page().push_str(&line);
    }

    fn new_line(&mut self) {
        self.print_line();
        if self.characters_left < 2 || self.lines_left < 1 {
            self.new_page();
            return;
        }
        self.characters_left -= 2;
        self.lines_left -= 1;
        self.pixels_left = BOOK_PIXELS_PER_LINE;
        self.current_page().push('\n');
    }

    fn new_page(&mut self) {
        self.print_line();
        self.characters_left = BOOK_CHARACTERS_PER_PAGE;
        self.lines_left = BOOK_LINES_PER_PAGE;
        self.pixels_left = BOOK_PIXELS_PER_LINE;
        self.pages.push(String::new());
    }

    fn write_word(&mut self, word: &str) {
        let space_width = font_width(&[' ']);
        let mut word: Vec<char> = word.chars().collect();
        if self.pixels_left != BOOK_PIXELS_PER_LINE {
            if self.characters_left < 1 {
                self.new_page();
            } else if self.pixels_left < space_width {
                self.new_line();
            } else {
                self.to_print.push(' ');
                self.characters_left -= 1;
                self.pixels_left -= space_width;
            }
        }
        let mut width = font_width(&word);
        if width > self.pixels_left {
            if width > BOOK_PIXELS_PER_LINE {
                // Cut the word to fit.
                let original = word.clone();
                for letter in original {
                    let letter_width = font_width(&[letter]) + 1;
                    if letter_width > self.pixels_left {
                        self.new_line();
                    }
                    self.to_print.push(letter);
                    width -= letter_width;
                    word.remove(0);
                    self.characters_left -= 1;
                    self.pixels_left -= letter_width;
                    if width <= self.pixels_left {
                        break;
                    }
                }
            } else {
                self.new_line();
            }
        }
        let length = i64::try_from(word.len()).unwrap_or(i64::MAX);
        if length > self.characters_left {
            self.new_page();
        }
        self.to_print.extend(word);
        self.characters_left -= length;
        self.pixels_left -= width;
    }
}

/// `text[:-1]`.
fn drop_last_char(text: &str) -> &str {
    text.char_indices()
        .last()
        .map_or(text, |(index, _)| &text[..index])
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
/// Preserved quirks: gdpc's 100-page limit is never applied, and centered or right-aligned
/// lines lose their last character.
pub fn book_data(text: &str, options: &BookOptions<'_>) -> String {
    let mut writer = BookWriter {
        characters_left: BOOK_CHARACTERS_PER_PAGE,
        lines_left: BOOK_LINES_PER_PAGE,
        pixels_left: BOOK_PIXELS_PER_LINE,
        to_print: String::new(),
        pages: vec![String::new()],
    };
    for page in text.split('\u{c}') {
        if let Some(raw) = page.strip_prefix("\\\\s") {
            writer.current_page().push_str(raw);
            writer.new_page();
            continue;
        }
        for line in page.split('\n') {
            writer.to_print.clear();
            for word in line
                .split(is_python_whitespace)
                .filter(|word| !word.is_empty())
            {
                writer.write_word(word);
            }
            writer.new_line();
        }
        writer.new_page();
    }
    writer.pages.pop();

    let lore = format!(
        "{{\"text\": {}, \"color\": {}, \"italic\": {}}}",
        python_json_string(options.description),
        python_json_string(options.description_color),
        options.description_is_italic,
    );
    let pages: Vec<String> = writer
        .pages
        .iter()
        .map(|page| text_component(page))
        .collect();
    format!(
        "{{\"minecraft:written_book_content\": {{title: {}, author: {}, pages: [{}]}},\"lore\": [{}]}}",
        python_str_repr(options.title),
        python_str_repr(options.author),
        pages.join(","),
        python_str_repr(&lore),
    )
}

// =================================================================================================
// Block generating utilities
// =================================================================================================

/// Returns a sign block.
///
/// If `wall`, the sign is a wall sign and `facing` is used; otherwise it is a standing sign and
/// `rotation` is used.
#[must_use]
pub fn sign_block(
    wood: &str,
    wall: bool,
    facing: &str,
    rotation: &str,
    sign: &SignData<'_>,
) -> Block {
    let (id, states) = if wall {
        (
            format!("minecraft:{wood}_wall_sign"),
            BlockStates::from([("facing", facing)]),
        )
    } else {
        (
            format!("minecraft:{wood}_sign"),
            BlockStates::from([("rotation", rotation)]),
        )
    };
    Block {
        id: Some(id),
        states,
        data: Some(sign_data(sign)),
    }
}

/// Returns a lectern block, holding a book if `book_data` is given.
///
/// `book_data` should be an SNBT string defining a book, such as the output of [`book_data`].
#[must_use]
pub fn lectern_block(facing: &str, book_data: Option<&str>, page: i32) -> Block {
    let has_book = if book_data.is_some() { "true" } else { "false" };
    Block {
        id: Some("minecraft:lectern".to_owned()),
        states: BlockStates::from([("facing", facing), ("has_book", has_book)]),
        data: Some(lectern_data(book_data, page)),
    }
}

// =================================================================================================
// Misc. utilities
// =================================================================================================

/// Returns the flat index of the slot at `position` in an inventory of size `inventory_size`.
///
/// # Panics
///
/// Panics (gdpc: `ValueError`) if `position` is outside the inventory.
#[must_use]
pub fn position_to_inventory_index(position: IVec2, inventory_size: IVec2) -> i32 {
    assert!(
        Rect::new(IVec2::ZERO, inventory_size).contains(position),
        "{position} is not between (0, 0) and {inventory_size}!"
    );
    position.x + position.y * inventory_size.x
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

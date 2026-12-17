//! Port of gdpc `tests/test_minecraft_tools.py`.

#![cfg(test)]

pub mod common;

use std::sync::LazyLock;

use common::{check_cases, int, iv2, load_fixture};
use gdrc::block::Block;
use gdrc::minecraft_tools::{
    BookOptions, LecternBook, SignData, SignMount, SignSide, TextFormat, book_data, lectern_block,
    lectern_data, position_to_inventory_index, sign_block, sign_data,
};
use glam::IVec2;
use serde_json::{Value, json};

static FIXTURE: LazyLock<Value> = LazyLock::new(|| load_fixture("minecraft_tools"));

fn string<'a>(a: &'a Value, key: &str, default: &'a str) -> &'a str {
    a.get(key).and_then(Value::as_str).unwrap_or(default)
}

fn boolean(a: &Value, key: &str, default: bool) -> bool {
    a.get(key).and_then(Value::as_bool).unwrap_or(default)
}

fn sign_from(a: &Value) -> SignData<'_> {
    let side = |prefix: &str| SignSide {
        lines: [1, 2, 3, 4].map(|n| string(a, &format!("{prefix}Line{n}"), "")),
        color: string(a, &format!("{prefix}Color"), ""),
        is_glowing: boolean(a, &format!("{prefix}IsGlowing"), false),
    };
    SignData {
        front: side("front"),
        back: side("back"),
        is_waxed: boolean(a, "isWaxed", false),
        format: TextFormat::Json,
    }
}

fn block_json(block: &Block) -> Value {
    let states: Vec<Value> = block.states.iter().map(|(k, v)| json!([k, v])).collect();
    json!({"id": block.id.as_deref(), "states": states, "data": block.data.as_deref()})
}

fn run_case(name: &str, a: &Value) -> Value {
    match name {
        "signData" => json!(sign_data(&sign_from(a))),
        "lecternData" => {
            let page = int(&a["page"]);
            json!(lectern_data(a["bookData"].as_str().map(|data| {
                LecternBook {
                    data,
                    page,
                    format: TextFormat::Json,
                }
            })))
        }
        "bookData" => {
            let defaults = BookOptions::default();
            let options = BookOptions {
                title: string(a, "title", defaults.title),
                author: string(a, "author", defaults.author),
                description: string(a, "description", defaults.description),
                description_color: string(a, "desccolor", defaults.description_color),
                description_is_italic: boolean(a, "descIsItalic", true),
                format: TextFormat::Json,
            };
            json!(book_data(string(a, "text", ""), &options).unwrap())
        }
        "signBlock" => {
            let rotation = match a.get("rotation") {
                Some(Value::Number(n)) => n.to_string(),
                other => other.and_then(Value::as_str).unwrap_or("0").to_owned(),
            };
            let mount = if boolean(a, "wall", false) {
                SignMount::Wall {
                    facing: string(a, "facing", "north"),
                }
            } else {
                SignMount::Standing {
                    rotation: &rotation,
                }
            };
            block_json(&sign_block(string(a, "wood", "oak"), mount, &sign_from(a)))
        }
        "lecternBlock" => {
            let page = a.get("page").map_or(0, int);
            block_json(&lectern_block(
                string(a, "facing", "north"),
                a.get("bookData")
                    .and_then(Value::as_str)
                    .map(|data| LecternBook {
                        data,
                        page,
                        format: TextFormat::Json,
                    }),
            ))
        }
        "positionToInventoryIndex" => {
            json!(
                position_to_inventory_index(iv2(&a["position"]), iv2(&a["inventorySize"])).unwrap()
            )
        }
        // "getObtrusiveness", the last of `COVERED`.
        _ => {
            assert_eq!(
                name, "getObtrusiveness",
                "no Rust dispatch for fixture function {name}"
            );
            let block = Block {
                id: a["id"].as_str().map(Into::into),
                ..Block::default()
            };
            #[expect(deprecated, reason = "testing the deprecated function")]
            let obtrusiveness = gdrc::minecraft_tools::get_obtrusiveness(&block);
            json!(obtrusiveness)
        }
    }
}

macro_rules! fixture_tests {
    ($($test:ident => $name:literal),* $(,)?) => {
        const COVERED: &[&str] = &[$($name),*];
        $(
            #[test]
            fn $test() {
                check_cases(FIXTURE.get("cases").unwrap(), $name, run_case);
            }
        )*
    };
}

fixture_tests! {
    fixture_sign_data => "signData",
    fixture_lectern_data => "lecternData",
    fixture_book_data => "bookData",
    fixture_sign_block => "signBlock",
    fixture_lectern_block => "lecternBlock",
    fixture_position_to_inventory_index => "positionToInventoryIndex",
    fixture_get_obtrusiveness => "getObtrusiveness",
}

#[test]
fn test_fixtures_up_to_date() {
    let recorded: Vec<&String> = FIXTURE
        .get("cases")
        .unwrap()
        .as_object()
        .unwrap()
        .keys()
        .collect();
    let missing: Vec<_> = recorded
        .iter()
        .filter(|name| !COVERED.contains(&name.as_str()))
        .collect();
    assert!(
        missing.is_empty(),
        "fixture functions without a Rust test: {missing:?}"
    );
}

fn json_book() -> BookOptions<'static> {
    BookOptions {
        format: TextFormat::Json,
        ..BookOptions::default()
    }
}

#[test]
fn test_book_page_limit_is_never_enforced() {
    let text = vec!["page"; 150].join("\u{c}");
    let data = book_data(&text, &json_book()).unwrap();
    assert_eq!(data.matches("{\"text\": \"page").count(), 150);
}

#[test]
fn test_aligned_lines_drop_their_last_character() {
    let data = book_data("\\cTitle", &json_book()).unwrap();
    assert!(data.contains("Titl") && !data.contains("Title"));
}

#[test]
fn test_sign_lines_are_repr_of_json() {
    let sign = SignData {
        front: SignSide {
            lines: ["it's", "", "", ""],
            ..SignSide::default()
        },
        format: TextFormat::Json,
        ..SignData::default()
    };
    assert_eq!(
        sign_data(&sign),
        "{front_text: {messages: ['{\"text\": \"it\\'s\"}','{\"text\": \"\"}','{\"text\": \"\"}','{\"text\": \"\"}']},\
         back_text: {messages: ['{\"text\": \"\"}','{\"text\": \"\"}','{\"text\": \"\"}','{\"text\": \"\"}']}}"
    );
}

#[test]
fn test_position_outside_inventory_raises() {
    let result = position_to_inventory_index(IVec2::new(9, 0), IVec2::new(9, 3));
    assert!(result.is_err(), "gdpc raises ValueError, got {result:?}");
}

// GDRC addition: the 1.21.5+ SNBT text format (GitHub issue #7).

#[test]
fn snbt_is_the_default_format() {
    assert_eq!(TextFormat::default(), TextFormat::Snbt);
    assert_eq!(SignData::default().format, TextFormat::Snbt);
    assert_eq!(BookOptions::default().format, TextFormat::Snbt);
}

#[test]
fn snbt_sign_data() {
    let sign = SignData {
        front: SignSide {
            lines: ["", "Isaksen \"House\"", "a\\b", ""],
            color: "red",
            is_glowing: true,
        },
        is_waxed: true,
        ..SignData::default()
    };
    assert_eq!(
        sign_data(&sign),
        "{front_text: {messages: [\"\",\"Isaksen \\\"House\\\"\",\"a\\\\b\",\"\"],color: \"red\",has_glowing_text: 1b},\
         back_text: {messages: [\"\",\"\",\"\",\"\"]},is_waxed: 1b}"
    );
}

#[test]
fn snbt_book_data() {
    let options = BookOptions {
        title: "T",
        author: "A",
        description: "it's",
        description_is_italic: false,
        ..BookOptions::default()
    };
    assert_eq!(
        book_data("line one\nline two\u{c}page two", &options).unwrap(),
        "{\"minecraft:written_book_content\": {title: \"T\", author: \"A\", \
         pages: [\"line one\\nline two\\n\",\"page two\\n\"]},\
         \"minecraft:lore\": [{text: \"it's\", color: \"gold\", italic: 0b}]}"
    );
}

#[test]
fn snbt_and_json_books_have_the_same_layout() {
    let text =
        "\\cCentered\nSome words that wrap across more than one line of the page.\u{c}\\\\sraw";
    let snbt = book_data(text, &BookOptions::default()).unwrap();
    let json = book_data(text, &json_book()).unwrap();
    // Each SNBT page string appears in the JSON page, whose `repr` doubles the backslashes.
    let pages = snbt
        .split_once("pages: [")
        .unwrap()
        .1
        .split_once(']')
        .unwrap()
        .0;
    for page in pages.split("\",\"") {
        let page = page.trim_matches('"').replace('\\', "\\\\");
        assert!(json.contains(&page), "{page:?} missing from {json}");
    }
}

#[test]
fn snbt_escapes_control_characters() {
    let sign = SignData {
        front: SignSide {
            lines: ["\t\r\u{1}\u{7f}é", "", "", ""],
            ..SignSide::default()
        },
        ..SignData::default()
    };
    assert!(sign_data(&sign).contains(r#""\t\r\u0001\u007fé""#));
}

#[test]
fn snbt_lectern_data() {
    let book = LecternBook {
        data: "{}",
        page: 2,
        format: TextFormat::Snbt,
    };
    assert_eq!(
        lectern_data(Some(book)),
        "{Book: {id: \"minecraft:written_book\", count: 1, components: {}}, Page: 2}"
    );
    assert_eq!(lectern_data(None), "");
}

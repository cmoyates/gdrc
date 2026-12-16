//! gdrc's bulk flush methods (`FlushMethod`), against a mock GDMC HTTP interface.

#![cfg(test)]

use gdrc::block::Block;
use gdrc::editor::{Editor, EditorOptions, FlushMethod};
use gdrc::geometry::place_cuboid;
use gdrc::nbt::{NbtFile, Tag};
use glam::IVec3;
use mockito::{Matcher, Server};

const INFO: &str =
    r#"{"minecraftVersion": "1.21.11", "DataVersion": 4671, "interfaceVersion": "1.8.4"}"#;

fn editor(server: &Server) -> Editor {
    Editor::new(EditorOptions {
        host: server.url(),
        buffering: true,
        retries: 0,
        ..EditorOptions::default()
    })
}

/// An 8³ stone cube (one fill box) plus one lone glass block (left to the structure).
fn place_scene(editor: &mut Editor) {
    let stone = Block::new("minecraft:stone");
    place_cuboid(editor, IVec3::ZERO, IVec3::splat(7), &stone, None).unwrap();
    editor
        .place_block(IVec3::new(20, 0, 0), &Block::new("minecraft:glass"), None)
        .unwrap();
    editor.flush_buffer().unwrap();
}

fn structure_block_count(body: &[u8]) -> usize {
    let file = NbtFile::from_bytes(body).unwrap();
    match file.root.get("blocks") {
        Some(Tag::List(list)) => list.items.len(),
        _ => 0,
    }
}

#[test]
fn auto_is_the_default() {
    assert_eq!(EditorOptions::default().flush_method, FlushMethod::Auto);
}

#[test]
fn auto_fills_boxes_and_sends_the_rest_as_a_structure() {
    let mut server = Server::new();
    let info = server
        .mock("OPTIONS", "/")
        .with_body(INFO)
        .expect(1)
        .create();
    let fill = server
        .mock("POST", "/command")
        .match_body("fill 0 0 0 7 7 7 minecraft:stone")
        .with_body(r#"[{"status": 1, "message": "Successfully filled 512 block(s)"}]"#)
        .expect(1)
        .create();
    let structure = server
        .mock("POST", "/structure")
        .match_query(Matcher::AllOf(vec![
            Matcher::UrlEncoded("x".into(), "20".into()),
            Matcher::UrlEncoded("y".into(), "0".into()),
            Matcher::UrlEncoded("z".into(), "0".into()),
        ]))
        .match_request(|request| structure_block_count(request.body().unwrap()) == 1)
        .with_body(r#"{"status": 1}"#)
        .expect(1)
        .create();
    let blocks = server.mock("PUT", "/blocks").expect(0).create();

    let mut editor = editor(&server);
    place_scene(&mut editor);
    drop(editor);

    info.assert();
    fill.assert();
    structure.assert();
    blocks.assert();
    drop(server);
}

#[test]
fn failed_fill_commands_are_placed_with_the_structure() {
    let mut server = Server::new();
    server.mock("OPTIONS", "/").with_body(INFO).create();
    let fill = server
        .mock("POST", "/command")
        .with_body(r#"[{"status": 0, "message": "That position is not loaded"}]"#)
        .expect(1)
        .create();
    // The cube's 512 blocks and the glass block, in one structure.
    let structure = server
        .mock("POST", "/structure")
        .match_query(Matcher::Any)
        .match_request(|request| structure_block_count(request.body().unwrap()) == 513)
        .with_body(r#"{"status": 1}"#)
        .expect(1)
        .create();

    let mut editor = editor(&server);
    place_scene(&mut editor);
    drop(editor);

    fill.assert();
    structure.assert();
    drop(server);
}

fn chest(index: i32) -> (IVec3, Block) {
    (
        IVec3::new(index, 0, 0),
        Block {
            data: Some("{Items:[]}".into()),
            ..Block::new("minecraft:chest")
        },
    )
}

/// The number of entries in a `PUT /blocks` body. Not parsed as JSON: like GDPC, `data` is
/// written as a Python `repr` (single quotes).
fn put_blocks_count(body: &[u8]) -> usize {
    String::from_utf8_lossy(body).matches("{\"x\":").count()
}

/// Flushes `blocks` with `method` and checks that the data blocks among them (`data_count`) go
/// out with `PUT /blocks`, and the others (`plain_count`, if any) in one structure.
fn assert_data_blocks_are_sent(
    method: FlushMethod,
    blocks: &[(IVec3, Block)],
    plain_count: usize,
    data_count: usize,
) {
    let mut server = Server::new();
    server.mock("OPTIONS", "/").with_body(INFO).create();
    server.mock("POST", "/command").with_body("[]").create();
    let structure = server
        .mock("POST", "/structure")
        .match_query(Matcher::Any)
        .match_request(move |request| structure_block_count(request.body().unwrap()) == plain_count)
        .with_body(r#"{"status": 1}"#)
        .expect(usize::from(plain_count > 0))
        .create();
    let put_blocks = server
        .mock("PUT", "/blocks")
        .match_query(Matcher::Any)
        .match_request(move |request| put_blocks_count(request.body().unwrap()) == data_count)
        .with_body(r#"[{"status": 1}]"#)
        .expect(1)
        .create();

    let mut editor = Editor::new(EditorOptions {
        flush_method: method,
        ..editor_options(&server)
    });
    for (position, block) in blocks {
        editor.place_block(*position, block, None).unwrap();
    }
    editor.flush_buffer().unwrap();
    drop(editor);

    structure.assert();
    put_blocks.assert();
    drop(server);
}

fn editor_options(server: &Server) -> EditorOptions {
    EditorOptions {
        host: server.url(),
        buffering: true,
        retries: 0,
        ..EditorOptions::default()
    }
}

#[test]
fn structure_sends_data_blocks_when_every_block_has_data() {
    let blocks = [chest(0), chest(2)];
    assert_data_blocks_are_sent(FlushMethod::Structure, &blocks, 0, 2);
}

#[test]
fn auto_sends_data_blocks_when_every_block_has_data() {
    let blocks = [chest(0), chest(2)];
    assert_data_blocks_are_sent(FlushMethod::Auto, &blocks, 0, 2);
}

#[test]
fn structure_sends_data_blocks_beside_plain_blocks() {
    let blocks = [
        chest(0),
        (IVec3::new(1, 0, 0), Block::new("minecraft:stone")),
        chest(2),
    ];
    assert_data_blocks_are_sent(FlushMethod::Structure, &blocks, 1, 2);
}

#[test]
fn auto_sends_data_blocks_beside_plain_blocks() {
    let blocks = [
        chest(0),
        (IVec3::new(1, 0, 0), Block::new("minecraft:stone")),
        chest(2),
    ];
    assert_data_blocks_are_sent(FlushMethod::Auto, &blocks, 1, 2);
}

#[test]
fn servers_without_a_data_version_get_put_blocks() {
    let mut server = Server::new();
    let info = server
        .mock("OPTIONS", "/")
        .with_status(404)
        .with_body("{}")
        .expect(1)
        .create();
    let blocks = server
        .mock("PUT", "/blocks")
        .match_query(Matcher::Any)
        .with_body(r#"[{"status": 1}]"#)
        .expect(2)
        .create();
    let bulk = server
        .mock("POST", Matcher::Regex("^/(structure|command)".into()))
        .expect(0)
        .create();

    let mut editor = editor(&server);
    place_scene(&mut editor);
    // Asked once per editor, not on every flush.
    place_scene(&mut editor);
    drop(editor);

    info.assert();
    bulk.assert();
    blocks.assert();
    drop(server);
}

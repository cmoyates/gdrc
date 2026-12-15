//! Port of gdpc `tests/test_editor.py`. See `common/scenario.rs` for how scenarios are replayed.

pub mod common;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::LazyLock;

use common::load_fixture;
use common::scenario::{ReplayServer, body_of, check_scenario, editor_for, no_module_ops};
use gdrc::block::Block;
use gdrc::editor::{Editor, EditorError};
use gdrc::vector_tools::{Box, Rect};
use glam::IVec3;
use serde_json::{Value, json};

static FIXTURE: LazyLock<Value> = LazyLock::new(|| load_fixture("editor"));

#[test]
fn test_fixtures_up_to_date() {
    let scenarios = FIXTURE["scenarios"].as_object().expect("scenarios");
    let names: Vec<&str> = scenarios.keys().map(String::as_str).collect();
    assert_eq!(
        names,
        [
            "buffering",
            "caching",
            "direct",
            "drop",
            "multithreading",
            "world_slice"
        ],
        "every scenario has a fixture test"
    );
}

#[test]
fn fixture_direct() {
    check_scenario(&FIXTURE, "direct", &no_module_ops);
}

#[test]
fn fixture_buffering() {
    check_scenario(&FIXTURE, "buffering", &no_module_ops);
}

#[test]
fn fixture_caching() {
    check_scenario(&FIXTURE, "caching", &no_module_ops);
}

#[test]
fn fixture_world_slice() {
    check_scenario(&FIXTURE, "world_slice", &no_module_ops);
}

#[test]
fn fixture_multithreading() {
    check_scenario(&FIXTURE, "multithreading", &no_module_ops);
}

#[test]
fn fixture_drop() {
    check_scenario(&FIXTURE, "drop", &no_module_ops);
}

const STAIRS_RESPONSE: &str =
    r#"[{"x":4,"y":0,"z":0,"id":"minecraft:oak_stairs","state":{"facing":"north","half":"top"}}]"#;

fn stairs() -> Block {
    Block {
        id: Some("minecraft:oak_stairs".to_owned()),
        states: [("facing", "north"), ("half", "bottom")].into(),
        data: None,
    }
}

fn facing(block: &Block) -> &str {
    block.states.get("facing").expect("facing")
}

/// Deliberate difference: gdpc rotates the cached block in place on every `getBlock`.
#[test]
fn test_get_block_leaves_cached_block_unchanged() {
    let server = ReplayServer::new(vec![STAIRS_RESPONSE.into()]);
    let mut editor = editor_for(
        &json!({"caching": true, "transform": {"translation": [4, 0, 0], "rotation": 1}}),
        server.host(),
    );
    let facings: Vec<String> = (0..4)
        .map(|_| facing(&editor.get_block(IVec3::ZERO).expect("get_block")).to_owned())
        .collect();
    assert_eq!(facings, ["west"; 4]);
    assert_eq!(server.requests().len(), 1);
}

/// Deliberate difference: gdpc rotates the buffered block in place on every `getBlock`.
#[test]
fn test_get_block_leaves_buffered_block_unchanged() {
    let server = ReplayServer::new(vec![br#"[{"status":1}]"#.to_vec()]);
    let mut editor = editor_for(
        &json!({"buffering": true, "transform": {"rotation": 1}}),
        server.host(),
    );
    editor
        .place_block(IVec3::ZERO, &stairs(), None)
        .expect("place_block");
    for _ in 0..2 {
        assert_eq!(
            facing(&editor.get_block(IVec3::ZERO).expect("get_block")),
            "north"
        );
    }
    editor.flush_buffer().expect("flush");
    assert!(server.request_lines()[0].contains(r#""facing":"east""#));
}

#[test]
fn test_cache_lookups_do_not_refresh_recency() {
    let server = ReplayServer::new(vec![STAIRS_RESPONSE.into(); 5]);
    let mut editor = editor_for(&json!({"caching": true, "cacheLimit": 2}), server.host());
    for x in [0, 1, 0, 2, 0, 1] {
        editor
            .get_block_global(IVec3::new(x, 0, 0))
            .expect("get_block_global");
    }
    let xs: Vec<String> = server
        .request_lines()
        .iter()
        .map(|line| line.split('&').next().expect("query").to_owned())
        .collect();
    assert_eq!(
        xs,
        [
            "GET /blocks?x=0",
            "GET /blocks?x=1",
            "GET /blocks?x=2",
            "GET /blocks?x=0",
            "GET /blocks?x=1"
        ]
    );
}

#[test]
fn test_buffered_flushes_always_send_initial_do_block_updates() {
    let server = ReplayServer::new(vec![br#"[{"status":1}]"#.to_vec()]);
    let mut editor = editor_for(&json!({"buffering": true}), server.host());
    editor.set_do_block_updates(false).expect("set");
    editor
        .place_block(IVec3::ZERO, &Block::default(), None)
        .expect("place_block");
    editor.flush_buffer().expect("flush");
    assert!(
        server.request_lines()[0].starts_with("PUT /blocks?doBlockUpdates=True&spawnDrops=False ")
    );
}

#[test]
fn test_set_build_area_sends_exclusive_end() {
    let server = ReplayServer::new(vec![
        br#"[{"status":1,"message":"ok"}]"#.to_vec(),
        br#"{"xFrom":0,"yFrom":0,"zFrom":0,"xTo":4,"yTo":5,"zTo":6}"#.to_vec(),
    ]);
    let mut editor = editor_for(&json!({}), server.host());
    let area = editor
        .set_build_area(&Box::new(IVec3::ZERO, IVec3::new(4, 5, 6)))
        .expect("set_build_area");
    assert_eq!(
        server.request_lines()[0],
        "POST /command setbuildarea 0 0 0 4 5 6"
    );
    assert_eq!(
        area.size,
        IVec3::new(5, 6, 7),
        "the round trip grows the area"
    );
}

fn chunk_response() -> Vec<u8> {
    let transcript = FIXTURE["scenarios"]["world_slice"]["transcript"]
        .as_array()
        .expect("transcript");
    body_of(&transcript[0]["response"])
}

fn decay_editor(server: &ReplayServer, settings: &Value) -> Editor {
    let mut editor = editor_for(settings, server.host());
    editor
        .cache_world_slice(
            Some(Rect::new(glam::IVec2::ZERO, glam::IVec2::new(20, 20))),
            None,
        )
        .expect("cache_world_slice");
    editor
}

#[test]
fn test_placing_above_cached_world_slice_raises_after_placing() {
    let server = ReplayServer::new(vec![chunk_response(), br#"[{"status":1}]"#.to_vec()]);
    let mut editor = decay_editor(&server, &json!({"caching": true}));
    let top = IVec3::new(0, 32, 0);
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        editor.place_blocks_global([top, IVec3::new(1, 0, 0)], &Block::default(), None)
    }));
    assert!(outcome.is_err(), "gdpc raises IndexError");
    assert!(editor.buffering(), "buffering is left on");
    assert_eq!(
        editor.get_block_global(top).expect("cached").id.as_deref(),
        Some("minecraft:stone")
    );
    editor.flush_buffer().expect("flush");
    assert_eq!(
        server.request_lines()[1..],
        [
            r#"PUT /blocks?doBlockUpdates=True&spawnDrops=False [{"x":0,"y":32,"z":0,"id":"minecraft:stone"}]"#
        ]
    );
}

#[test]
fn test_placing_below_cached_world_slice_marks_top_layer() {
    let server = ReplayServer::new(vec![chunk_response(), br#"[{"status":1}]"#.to_vec()]);
    let mut editor = decay_editor(&server, &json!({}));
    editor
        .place_block_global(IVec3::new(1, -17, 2), &Block::default(), None)
        .expect("place");
    let decay = editor.world_slice_decay().expect("decay");
    let set: Vec<_> = decay
        .indexed_iter()
        .filter(|(_, decayed)| **decayed)
        .map(|(index, _)| index)
        .collect();
    assert_eq!(set, [(1, 47, 2)]);
}

#[test]
fn test_update_world_slice_without_cached_slice_fails() {
    let mut editor = editor_for(&json!({}), "http://127.0.0.1:9".to_owned());
    assert!(matches!(
        editor.update_world_slice(),
        Err(EditorError::NoWorldSliceCached)
    ));
}

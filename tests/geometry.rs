//! Port of gdpc `tests/test_geometry.py`. See `common/scenario.rs` for how scenarios are replayed.

#![cfg(test)]

pub mod common;

use std::sync::LazyLock;

use common::scenario::{
    BlockArg, ReplayServer, check_scenario, editor_error_name, editor_for, replace_of,
};
use common::{int, iv2, iv3, load_fixture};
use gdrc::block::Block;
use gdrc::editor::{BlockOrPalette, Editor, EditorError};
use gdrc::geometry::{
    place_box, place_box_hollow, place_box_wireframe, place_checkered_box, place_checkered_cuboid,
    place_cuboid, place_cuboid_hollow, place_cuboid_wireframe, place_cylinder, place_ellipsoid,
    place_fitting_cylinder, place_fitting_ellipsoid, place_fitting_sphere, place_line,
    place_line_sequence, place_rect, place_rect_outline, place_sphere, place_striped_box,
    place_striped_cuboid,
};
use gdrc::vector_tools::{Axis, Box, InvalidAxisError, Rect};
use glam::{IVec2, IVec3};
use serde_json::{Value, json};

static FIXTURE: LazyLock<Value> = LazyLock::new(|| load_fixture("geometry"));

/// One geometry operation's arguments.
struct Args<'a> {
    a: &'a Value,
    block: Option<BlockArg>,
    block1: Option<BlockArg>,
    block2: Option<BlockArg>,
    replace: Option<Vec<&'a str>>,
}

impl<'a> Args<'a> {
    fn new(a: &'a Value) -> Self {
        let arg = |key: &str| a.get(key).filter(|v| !v.is_null()).map(BlockArg::from_spec);
        Self {
            a,
            block: arg("block"),
            block1: arg("block1"),
            block2: arg("block2"),
            replace: replace_of(a),
        }
    }

    fn block(&self) -> BlockOrPalette<'_> {
        self.block.as_ref().unwrap().as_arg()
    }

    fn block1(&self) -> BlockOrPalette<'_> {
        self.block1.as_ref().unwrap().as_arg()
    }

    fn block2(&self) -> Option<BlockOrPalette<'_>> {
        self.block2.as_ref().map(BlockArg::as_arg)
    }

    fn replace(&self) -> Option<&[&'a str]> {
        self.replace.as_deref()
    }

    fn v3(&self, key: &str) -> IVec3 {
        iv3(&self.a[key])
    }

    fn int(&self, key: &str, default: i32) -> i32 {
        self.a.get(key).map_or(default, int)
    }

    /// The `axis` argument; an invalid one panics, like gdpc's `IndexError`.
    fn axis(&self, default: Axis) -> Axis {
        self.a.get("axis").map_or(default, |v| {
            Axis::try_from(usize::try_from(v.as_u64().unwrap()).unwrap()).unwrap()
        })
    }

    fn flag(&self, key: &str) -> bool {
        self.a.get(key).and_then(Value::as_bool).unwrap_or(false)
    }

    fn bounds(&self) -> Box {
        let spec = &self.a["box"];
        Box::new(iv3(&spec["offset"]), iv3(&spec["size"]))
    }

    fn rect(&self) -> Rect {
        let spec = &self.a["rect"];
        Rect::new(iv2(&spec["offset"]), iv2(&spec["size"]))
    }
}

fn geometry_op(editor: &mut Editor, op: &str, a: &Value) -> Result<Value, String> {
    let args = Args::new(a);
    box_op(editor, op, &args)
        .unwrap_or_else(|| shape_op(editor, op, &args))
        .map(|()| Value::Null)
        .map_err(editor_error_name)
}

/// Cuboids, boxes, rects and patterns; `None` for other operations.
fn box_op(editor: &mut Editor, op: &str, x: &Args<'_>) -> Option<Result<(), EditorError>> {
    let (first, last, replace) = (|| x.v3("first"), || x.v3("last"), x.replace());
    Some(match op {
        "placeCuboid" => place_cuboid(editor, first(), last(), x.block(), replace),
        "placeCuboidHollow" => place_cuboid_hollow(editor, first(), last(), x.block(), replace),
        "placeCuboidWireframe" => {
            place_cuboid_wireframe(editor, first(), last(), x.block(), replace)
        }
        "placeBox" => place_box(editor, x.bounds(), x.block(), replace),
        "placeBoxHollow" => place_box_hollow(editor, x.bounds(), x.block(), replace),
        "placeBoxWireframe" => place_box_wireframe(editor, x.bounds(), x.block(), replace),
        "placeRect" => place_rect(editor, x.rect(), x.int("y", 0), x.block(), replace),
        "placeRectOutline" => {
            place_rect_outline(editor, x.rect(), x.int("y", 0), x.block(), replace)
        }
        "placeCheckeredCuboid" => {
            place_checkered_cuboid(editor, first(), last(), x.block1(), x.block2(), replace)
        }
        "placeCheckeredBox" => {
            place_checkered_box(editor, x.bounds(), x.block1(), x.block2(), replace)
        }
        "placeStripedCuboid" => {
            let (block1, block2) = (x.block1(), x.block2());
            place_striped_cuboid(
                editor,
                first(),
                last(),
                block1,
                block2,
                x.axis(Axis::X),
                replace,
            )
        }
        "placeStripedBox" => place_striped_box(
            editor,
            x.bounds(),
            x.block1(),
            x.block2(),
            x.axis(Axis::X),
            replace,
        ),
        _ => return None,
    })
}

/// Lines, cylinders, spheres and ellipsoids.
fn shape_op(editor: &mut Editor, op: &str, x: &Args<'_>) -> Result<(), EditorError> {
    let (c1, c2, replace) = (|| x.v3("corner1"), || x.v3("corner2"), x.replace());
    let hollow = x.flag("hollow");
    match op {
        "placeLine" => {
            let width = x.int("width", 1);
            place_line(
                editor,
                x.v3("first"),
                x.v3("last"),
                x.block(),
                width,
                replace,
            )
        }
        "placeLineSequence" => {
            let points: Vec<IVec3> = x.a["points"].as_array().unwrap().iter().map(iv3).collect();
            place_line_sequence(editor, &points, x.block(), x.flag("closed"), replace)
        }
        "placeCylinder" => {
            let diameters = match &x.a["diameters"] {
                Value::Number(_) => IVec2::splat(x.int("diameters", 0)),
                other => iv2(other),
            };
            let (center, length) = (x.v3("baseCenter"), x.int("length", 0));
            let (axis, tube) = (x.axis(Axis::Y), x.flag("tube"));
            place_cylinder(
                editor,
                center,
                diameters,
                length,
                x.block(),
                axis,
                tube,
                hollow,
                replace,
            )
        }
        "placeFittingCylinder" => {
            let (axis, tube) = (x.axis(Axis::Y), x.flag("tube"));
            place_fitting_cylinder(editor, c1(), c2(), x.block(), axis, tube, hollow, replace)
        }
        "placeSphere" => {
            let diameter = x.int("diameter", 0);
            place_sphere(editor, x.v3("center"), diameter, x.block(), hollow, replace)
        }
        "placeFittingSphere" => {
            place_fitting_sphere(editor, c1(), c2(), x.block(), hollow, replace)
        }
        "placeEllipsoid" => {
            let diameters = x.v3("diameters");
            place_ellipsoid(
                editor,
                x.v3("center"),
                diameters,
                x.block(),
                hollow,
                replace,
            )
        }
        // "placeFittingEllipsoid", the last shape op.
        _ => place_fitting_ellipsoid(editor, c1(), c2(), x.block(), hollow, replace),
    }
}

#[test]
fn test_fixtures_up_to_date() {
    let scenarios = FIXTURE.get("scenarios").unwrap().as_object().unwrap();
    let names: Vec<&str> = scenarios.keys().map(String::as_str).collect();
    assert_eq!(
        names,
        ["identity", "transformed"],
        "every scenario has a fixture test"
    );
}

#[test]
fn fixture_identity() {
    check_scenario(&FIXTURE, "identity", &geometry_op);
}

#[test]
fn fixture_transformed() {
    check_scenario(&FIXTURE, "transformed", &geometry_op);
}

fn stone() -> Block {
    Block::new("minecraft:stone")
}

#[test]
fn test_place_box_with_negative_size_places_mirrored_box() {
    let server = ReplayServer::new(vec![
        br#"[{"status":1},{"status":1},{"status":1},{"status":1}]"#.to_vec(),
    ]);
    let mut editor = editor_for(&json!({}), server.host());
    place_box(
        &mut editor,
        Box::new(IVec3::ZERO, IVec3::new(-2, 1, 1)),
        &stone(),
        None,
    )
    .unwrap();
    assert_eq!(
        server.request_lines(),
        [
            r#"PUT /blocks?doBlockUpdates=True&spawnDrops=False [{"x":-3,"y":0,"z":0,"id":"minecraft:stone"},{"x":-2,"y":0,"z":0,"id":"minecraft:stone"},{"x":-1,"y":0,"z":0,"id":"minecraft:stone"},{"x":0,"y":0,"z":0,"id":"minecraft:stone"}]"#
        ]
    );
}

#[test]
fn test_checkered_box_with_negative_size_places_nothing() {
    let server = ReplayServer::new(Vec::new());
    let mut editor = editor_for(&json!({}), server.host());
    let stone = stone();
    place_checkered_box(
        &mut editor,
        Box::new(IVec3::ZERO, IVec3::new(-2, 2, 2)),
        (&stone).into(),
        None,
        None,
    )
    .unwrap();
    assert_eq!(server.requests(), Vec::<Value>::new());
}

#[test]
fn test_striped_box_with_invalid_axis_raises() {
    // Divergence: gdpc raises `IndexError` on the first block; in gdrc an axis can only be X, Y
    // or Z, so the invalid index is rejected when converting it.
    assert_eq!(
        Axis::try_from(3),
        Err(InvalidAxisError(3)),
        "invalid axis is rejected (gdpc: IndexError)"
    );
}

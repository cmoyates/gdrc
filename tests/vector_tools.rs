//! Port of gdpc `tests/test_vector_tools.py`.
//!
//! `test_fixtures_up_to_date` in Python becomes one Rust test per recorded function
//! (`fixture_<name>`), each replaying every case in `tests/fixtures/vector_tools.json`.

#![cfg(test)]

pub mod common;

use std::sync::LazyLock;

use common::{
    boolean, bv2, bv3, check_cases, int, iv2, iv2_list, iv3, iv3_list, j2, j2_list, j3, j3_list,
    load_fixture, rotation,
};
use gdrc::vector_tools::{
    self as vt, Box, IntVector, InvalidDegreesError, InvalidRotationError, Rect, Rotation,
};
use glam::{IVec2, IVec3};
use ndarray::Array;
use serde_json::{Value, json};
use std::num::NonZeroI32;

static FIXTURE: LazyLock<Value> = LazyLock::new(|| load_fixture("vector_tools"));

fn rect(args: &Value) -> Rect {
    Rect::new(iv2(&args["offset"]), iv2(&args["size"]))
}

fn box_(args: &Value) -> Box {
    Box::new(iv3(&args["offset"]), iv3(&args["size"]))
}

fn rect_json(r: Rect) -> Value {
    json!({"offset": j2(r.offset), "size": j2(r.size)})
}

fn box_json(b: Box) -> Value {
    json!({"offset": j3(b.offset), "size": j3(b.size)})
}

fn is_2d(value: &Value) -> bool {
    value.as_array().is_some_and(|a| a.len() == 2)
}

/// Generic helper for functions that accept either 2D or 3D vectors.
fn either<R>(a: &Value, f2: impl Fn(IVec2) -> R, f3: impl Fn(IVec3) -> R) -> R {
    if is_2d(a) { f2(iv2(a)) } else { f3(iv3(a)) }
}

fn either_pair<R>(
    a: &Value,
    b: &Value,
    f2: impl Fn(IVec2, IVec2) -> R,
    f3: impl Fn(IVec3, IVec3) -> R,
) -> R {
    if is_2d(a) {
        f2(iv2(a), iv2(b))
    } else {
        f3(iv3(a), iv3(b))
    }
}

fn dimensionality<V: IntVector>(a: V, b: V) -> Value {
    let (dims, flat) = vt::get_dimensionality(a, b);
    json!([dims, flat])
}

#[expect(
    clippy::too_many_lines,
    clippy::many_single_char_names,
    reason = "one dispatch arm per recorded gdpc function; short accessors keep arms on one line"
)]
fn run_case(name: &str, a: &Value) -> Value {
    let vec2 = |k: &str| iv2(&a[k]);
    let vec3 = |k: &str| iv3(&a[k]);
    let i = |k: &str| int(&a[k]);
    let rot = |k: &str| rotation(&a[k]);
    let b = |k: &str| boolean(&a[k]);
    let dim = |k: &str| vt::Axis::try_from(usize::try_from(int(&a[k])).unwrap()).unwrap();
    let modulus = || NonZeroI32::new(i("modulus")).unwrap();
    match name {
        "dropDimension" => j2(vt::drop_dimension(vec3("vec"), dim("dimension"))),
        "addDimension" => j3(vt::add_dimension(vec2("vec"), dim("dimension"), i("value"))),
        "dropY" => j2(vt::drop_y(vec3("vec"))),
        "addY" => j3(vt::add_y(vec2("vec"), i("y"))),
        "setY" => j3(vt::set_y(vec3("vec"), i("y"))),
        "trueMod2D" => j2(vt::true_mod_2d(vec2("vec"), modulus())),
        "trueMod3D" => j3(vt::true_mod_3d(vec3("vec"), modulus())),
        "perpendicular" => j2(vt::perpendicular(vec2("vec")).unwrap()),
        "rotate2D" => j2(vt::rotate_2d(vec2("vec"), rot("rotation")).unwrap()),
        "rotate3D" => j3(vt::rotate_3d(vec3("vec"), rot("rotation")).unwrap()),
        "rotate2Ddeg" => {
            j2(vt::rotate_2d(vec2("vec"), Rotation::from_degrees(i("degrees")).unwrap()).unwrap())
        }
        "rotate3Ddeg" => {
            j3(vt::rotate_3d(vec3("vec"), Rotation::from_degrees(i("degrees")).unwrap()).unwrap())
        }
        "flipRotation2D" => {
            json!(vt::flip_rotation_2d(rot("rotation"), bv2(&a["flip"])).quarter_turns())
        }
        "flipRotation3D" => {
            json!(vt::flip_rotation_3d(rot("rotation"), bv3(&a["flip"])).quarter_turns())
        }
        "rotateSize2D" => j2(vt::rotate_size_2d(vec2("size"), rot("rotation"))),
        "rotateSize3D" => j3(vt::rotate_size_3d(vec3("size"), rot("rotation"))),
        "flipToScale2D" => j2(vt::flip_to_scale_2d(bv2(&a["flip"]))),
        "flipToScale3D" => j3(vt::flip_to_scale_3d(bv3(&a["flip"]))),
        "scaleToFlip2D" => {
            let f = vt::scale_to_flip_2d(vec2("scale"));
            json!([f.x, f.y])
        }
        "scaleToFlip3D" => {
            let f = vt::scale_to_flip_3d(vec3("scale"));
            json!([f.x, f.y, f.z])
        }
        "toAxisVector2D" => j2(vt::to_axis_vector_2d(vec2("vec"))),
        "directionToRotation" => {
            json!(vt::direction_to_rotation(vec2("direction")).quarter_turns())
        }
        "length" => either(
            &a["vec"],
            |v| json!(vt::length(v)),
            |v| json!(vt::length(v)),
        ),
        "length2" => either(
            &a["vec"],
            |v| json!(vt::length2(v)),
            |v| json!(vt::length2(v)),
        ),
        "l1Norm" => either(
            &a["vec"],
            |v| json!(vt::l1_norm(v)),
            |v| json!(vt::l1_norm(v)),
        ),
        "distance" => either_pair(
            &a["vecA"],
            &a["vecB"],
            |p, q| json!(vt::distance(p, q).unwrap()),
            |p, q| json!(vt::distance(p, q).unwrap()),
        ),
        "distance2" => either_pair(
            &a["vecA"],
            &a["vecB"],
            |p, q| json!(vt::distance2(p, q).unwrap()),
            |p, q| json!(vt::distance2(p, q).unwrap()),
        ),
        "l1Distance" => either_pair(
            &a["vecA"],
            &a["vecB"],
            |p, q| json!(vt::l1_distance(p, q).unwrap()),
            |p, q| json!(vt::l1_distance(p, q).unwrap()),
        ),
        "orderedCorners2D" => {
            let (p, q) = vt::ordered_corners_2d(vec2("corner1"), vec2("corner2"));
            json!([j2(p), j2(q)])
        }
        "orderedCorners3D" => {
            let (p, q) = vt::ordered_corners_3d(vec3("corner1"), vec3("corner2"));
            json!([j3(p), j3(q)])
        }
        "getDimensionality" => {
            either_pair(&a["corner1"], &a["corner2"], dimensionality, dimensionality)
        }

        "Rect.begin" => j2(rect(a).begin()),
        "Rect.end" => j2(rect(a).end().unwrap()),
        "Rect.last" => j2(rect(a).last().unwrap()),
        "Rect.middle" => j2(rect(a).middle().unwrap()),
        "Rect.center" => j2(rect(a).center().unwrap()),
        "Rect.area" => json!(rect(a).area()),
        "Rect.corners" => j2_list(rect(a).corners().unwrap()),
        "Rect.outline" => j2_list(rect(a).outline().unwrap()),
        "Rect.points" => j2_list(rect(a).points().unwrap()),
        "Rect.repr" => json!(rect(a).to_string()),
        "Rect.contains" => json!(rect(a).contains(vec2("vec"))),
        "Rect.squaredDistanceToVec" => json!(rect(a).squared_distance_to_vec(vec2("vec")).unwrap()),
        "Rect.distanceToVec" => json!(rect(a).distance_to_vec(vec2("vec")).unwrap()),
        "Rect.translated" => rect_json(rect(a).translated(vec2("vec")).unwrap()),
        "Rect.centeredSubRectOffset" => j2(rect(a).centered_sub_rect_offset(vec2("vec")).unwrap()),
        "Rect.centeredSubRect" => rect_json(rect(a).centered_sub_rect(vec2("vec")).unwrap()),
        "Rect.setEnd" => {
            let mut r = rect(a);
            r.set_end(vec2("vec")).unwrap();
            rect_json(r)
        }
        "Rect.setLast" => {
            let mut r = rect(a);
            r.set_last(vec2("vec")).unwrap();
            rect_json(r)
        }
        "Rect.collides" => {
            json!(rect(a).collides(&Rect::new(vec2("otherOffset"), vec2("otherSize"))))
        }
        "Rect.dilated" => rect_json(rect(a).dilated(i("amount")).unwrap()),
        "Rect.eroded" => rect_json(rect(a).eroded(i("amount")).unwrap()),
        "Rect.toBox" => box_json(rect(a).to_box(i("offsetY"), i("sizeY"))),
        "Rect.between" => rect_json(Rect::between(vec2("cornerA"), vec2("cornerB")).unwrap()),
        "Rect.bounding" => rect_json(Rect::bounding(iv2_list(&a["points"])).unwrap().unwrap()),

        "Box.begin" => j3(box_(a).begin()),
        "Box.end" => j3(box_(a).end().unwrap()),
        "Box.last" => j3(box_(a).last().unwrap()),
        "Box.middle" => j3(box_(a).middle().unwrap()),
        "Box.center" => j3(box_(a).center().unwrap()),
        "Box.volume" => json!(box_(a).volume().unwrap()),
        "Box.corners" => j3_list(box_(a).corners().unwrap()),
        "Box.shell" => j3_list(box_(a).shell().unwrap()),
        "Box.wireframe" => j3_list(box_(a).wireframe().unwrap()),
        "Box.points" => j3_list(box_(a).points().unwrap()),
        "Box.repr" => json!(box_(a).to_string()),
        "Box.toRect" => rect_json(box_(a).to_rect()),
        "Box.contains" => json!(box_(a).contains(vec3("vec"))),
        "Box.squaredDistanceToVec" => json!(box_(a).squared_distance_to_vec(vec3("vec")).unwrap()),
        "Box.distanceToVec" => json!(box_(a).distance_to_vec(vec3("vec")).unwrap()),
        "Box.translated" => box_json(box_(a).translated(vec3("vec")).unwrap()),
        "Box.centeredSubBoxOffset" => j3(box_(a).centered_sub_box_offset(vec3("vec")).unwrap()),
        "Box.centeredSubBox" => box_json(box_(a).centered_sub_box(vec3("vec")).unwrap()),
        "Box.setEnd" => {
            let mut x = box_(a);
            x.set_end(vec3("vec")).unwrap();
            box_json(x)
        }
        "Box.setLast" => {
            let mut x = box_(a);
            x.set_last(vec3("vec")).unwrap();
            box_json(x)
        }
        "Box.collides" => {
            json!(box_(a).collides(&Box::new(vec3("otherOffset"), vec3("otherSize"))))
        }
        "Box.dilated" => box_json(box_(a).dilated(i("amount")).unwrap()),
        "Box.eroded" => box_json(box_(a).eroded(i("amount")).unwrap()),
        "Box.between" => box_json(Box::between(vec3("cornerA"), vec3("cornerB")).unwrap()),
        "Box.bounding" => box_json(Box::bounding(iv3_list(&a["points"])).unwrap().unwrap()),

        "rectSlice" => {
            let array = Array::from_iter(0..30_i64)
                .into_shape_with_order((6, 5))
                .unwrap();
            let view = vt::rect_slice(&array, rect(a));
            Value::Array(
                view.rows()
                    .into_iter()
                    .map(|row| json!(row.to_vec()))
                    .collect(),
            )
        }
        "boxSlice" => {
            let array = Array::from_iter(0..60_i64)
                .into_shape_with_order((4, 3, 5))
                .unwrap();
            let view = vt::box_slice(&array, box_(a));
            Value::Array(
                view.outer_iter()
                    .map(|plane| {
                        Value::Array(
                            plane
                                .rows()
                                .into_iter()
                                .map(|row| json!(row.to_vec()))
                                .collect(),
                        )
                    })
                    .collect(),
            )
        }

        "loop2D" => {
            let (begin, end) = if a["end"].is_null() {
                (IVec2::ZERO, vec2("begin"))
            } else {
                (vec2("begin"), vec2("end"))
            };
            j2_list(vt::loop_2d(begin, end))
        }
        "loop3D" => {
            let (begin, end) = if a["end"].is_null() {
                (IVec3::ZERO, vec3("begin"))
            } else {
                (vec3("begin"), vec3("end"))
            };
            j3_list(vt::loop_3d(begin, end))
        }
        "cuboid2D" => j2_list(vt::cuboid_2d(vec2("corner1"), vec2("corner2")).unwrap()),
        "cuboid3D" => j3_list(vt::cuboid_3d(vec3("corner1"), vec3("corner2")).unwrap()),
        "filled2D" => {
            let bounding = (!a["boundingRect"].is_null()).then(|| rect(&a["boundingRect"]));
            j2_list(
                vt::filled_2d(
                    &iv2_list(&a["points"]),
                    vec2("seedPoint"),
                    bounding,
                    b("includeInputPoints"),
                )
                .unwrap(),
            )
        }
        "filled3D" => {
            let bounding = (!a["boundingBox"].is_null()).then(|| box_(&a["boundingBox"]));
            j3_list(
                vt::filled_3d(
                    &iv3_list(&a["points"]),
                    vec3("seedPoint"),
                    bounding,
                    b("includeInputPoints"),
                )
                .unwrap(),
            )
        }
        "line2D" => j2_list(vt::line_2d(vec2("begin"), vec2("end"), i("width")).unwrap()),
        "line3D" => j3_list(vt::line_3d(vec3("begin"), vec3("end"), i("width")).unwrap()),
        "lineSequence2D" => {
            j2_list(vt::line_sequence_2d(&iv2_list(&a["points"]), b("closed")).unwrap())
        }
        "lineSequence3D" => {
            j3_list(vt::line_sequence_3d(&iv3_list(&a["points"]), b("closed")).unwrap())
        }
        "circle" => j2_list(vt::circle(vec2("center"), i("diameter"), b("filled")).unwrap()),
        "fittingCircle" => {
            j2_list(vt::fitting_circle(vec2("corner1"), vec2("corner2"), b("filled")).unwrap())
        }
        "ellipse" => j2_list(vt::ellipse(vec2("center"), vec2("diameters"), b("filled")).unwrap()),
        "fittingEllipse" => {
            j2_list(vt::fitting_ellipse(vec2("corner1"), vec2("corner2"), b("filled")).unwrap())
        }
        "cylinder" => j3_list(
            vt::cylinder(
                vec3("baseCenter"),
                vec2("diameters"),
                i("length"),
                dim("axis"),
                b("tube"),
                b("hollow"),
            )
            .unwrap(),
        ),
        "fittingCylinder" => j3_list(
            vt::fitting_cylinder(
                vec3("corner1"),
                vec3("corner2"),
                dim("axis"),
                b("tube"),
                b("hollow"),
            )
            .unwrap(),
        ),
        "ellipsoid" => {
            j3_list(vt::ellipsoid(vec3("center"), vec3("diameters"), b("hollow")).unwrap())
        }
        "fittingEllipsoid" => {
            j3_list(vt::fitting_ellipsoid(vec3("corner1"), vec3("corner2"), b("hollow")).unwrap())
        }
        "sphere" => j3_list(vt::sphere(vec3("center"), i("diameter"), b("hollow")).unwrap()),
        "fittingSphere" => {
            j3_list(vt::fitting_sphere(vec3("corner1"), vec3("corner2"), b("hollow")).unwrap())
        }
        "neighbors2D" => j2_list(
            vt::neighbors_2d(
                vec2("point"),
                Rect::new(IVec2::ZERO, IVec2::new(5, 4)),
                b("diagonal"),
                i("stride"),
            )
            .unwrap(),
        ),
        other => {
            assert_eq!(
                other, "neighbors3D",
                "no Rust dispatch for fixture function {other}"
            );
            j3_list(
                vt::neighbors_3d(
                    vec3("point"),
                    Box::new(IVec3::ZERO, IVec3::new(5, 4, 3)),
                    b("diagonal"),
                    i("stride"),
                )
                .unwrap(),
            )
        }
    }
}

macro_rules! fixture_tests {
    ($($test:ident => $name:literal),* $(,)?) => {
        const COVERED: &[&str] = &[$($name),*];
        $(
            #[test]
            fn $test() {
                check_cases(&FIXTURE.get("cases").unwrap(), $name, run_case);
            }
        )*
    };
}

fixture_tests! {
    fixture_drop_dimension => "dropDimension",
    fixture_add_dimension => "addDimension",
    fixture_drop_y => "dropY",
    fixture_add_y => "addY",
    fixture_set_y => "setY",
    fixture_true_mod_2d => "trueMod2D",
    fixture_true_mod_3d => "trueMod3D",
    fixture_perpendicular => "perpendicular",
    fixture_rotate_2d => "rotate2D",
    fixture_rotate_3d => "rotate3D",
    fixture_rotate_2d_deg => "rotate2Ddeg",
    fixture_rotate_3d_deg => "rotate3Ddeg",
    fixture_flip_rotation_2d => "flipRotation2D",
    fixture_flip_rotation_3d => "flipRotation3D",
    fixture_rotate_size_2d => "rotateSize2D",
    fixture_rotate_size_3d => "rotateSize3D",
    fixture_flip_to_scale_2d => "flipToScale2D",
    fixture_flip_to_scale_3d => "flipToScale3D",
    fixture_scale_to_flip_2d => "scaleToFlip2D",
    fixture_scale_to_flip_3d => "scaleToFlip3D",
    fixture_to_axis_vector_2d => "toAxisVector2D",
    fixture_direction_to_rotation => "directionToRotation",
    fixture_length => "length",
    fixture_length2 => "length2",
    fixture_l1_norm => "l1Norm",
    fixture_distance => "distance",
    fixture_distance2 => "distance2",
    fixture_l1_distance => "l1Distance",
    fixture_ordered_corners_2d => "orderedCorners2D",
    fixture_ordered_corners_3d => "orderedCorners3D",
    fixture_get_dimensionality => "getDimensionality",
    fixture_rect_begin => "Rect.begin",
    fixture_rect_end => "Rect.end",
    fixture_rect_last => "Rect.last",
    fixture_rect_middle => "Rect.middle",
    fixture_rect_center => "Rect.center",
    fixture_rect_area => "Rect.area",
    fixture_rect_corners => "Rect.corners",
    fixture_rect_outline => "Rect.outline",
    fixture_rect_points => "Rect.points",
    fixture_rect_repr => "Rect.repr",
    fixture_rect_contains => "Rect.contains",
    fixture_rect_squared_distance_to_vec => "Rect.squaredDistanceToVec",
    fixture_rect_distance_to_vec => "Rect.distanceToVec",
    fixture_rect_translated => "Rect.translated",
    fixture_rect_centered_sub_rect_offset => "Rect.centeredSubRectOffset",
    fixture_rect_centered_sub_rect => "Rect.centeredSubRect",
    fixture_rect_set_end => "Rect.setEnd",
    fixture_rect_set_last => "Rect.setLast",
    fixture_rect_collides => "Rect.collides",
    fixture_rect_dilated => "Rect.dilated",
    fixture_rect_eroded => "Rect.eroded",
    fixture_rect_to_box => "Rect.toBox",
    fixture_rect_between => "Rect.between",
    fixture_rect_bounding => "Rect.bounding",
    fixture_box_begin => "Box.begin",
    fixture_box_end => "Box.end",
    fixture_box_last => "Box.last",
    fixture_box_middle => "Box.middle",
    fixture_box_center => "Box.center",
    fixture_box_volume => "Box.volume",
    fixture_box_corners => "Box.corners",
    fixture_box_shell => "Box.shell",
    fixture_box_wireframe => "Box.wireframe",
    fixture_box_points => "Box.points",
    fixture_box_repr => "Box.repr",
    fixture_box_to_rect => "Box.toRect",
    fixture_box_contains => "Box.contains",
    fixture_box_squared_distance_to_vec => "Box.squaredDistanceToVec",
    fixture_box_distance_to_vec => "Box.distanceToVec",
    fixture_box_translated => "Box.translated",
    fixture_box_centered_sub_box_offset => "Box.centeredSubBoxOffset",
    fixture_box_centered_sub_box => "Box.centeredSubBox",
    fixture_box_set_end => "Box.setEnd",
    fixture_box_set_last => "Box.setLast",
    fixture_box_collides => "Box.collides",
    fixture_box_dilated => "Box.dilated",
    fixture_box_eroded => "Box.eroded",
    fixture_box_between => "Box.between",
    fixture_box_bounding => "Box.bounding",
    fixture_rect_slice => "rectSlice",
    fixture_box_slice => "boxSlice",
    fixture_loop_2d => "loop2D",
    fixture_loop_3d => "loop3D",
    fixture_cuboid_2d => "cuboid2D",
    fixture_cuboid_3d => "cuboid3D",
    fixture_filled_2d => "filled2D",
    fixture_filled_3d => "filled3D",
    fixture_line_2d => "line2D",
    fixture_line_3d => "line3D",
    fixture_line_sequence_2d => "lineSequence2D",
    fixture_line_sequence_3d => "lineSequence3D",
    fixture_circle => "circle",
    fixture_fitting_circle => "fittingCircle",
    fixture_ellipse => "ellipse",
    fixture_fitting_ellipse => "fittingEllipse",
    fixture_cylinder => "cylinder",
    fixture_fitting_cylinder => "fittingCylinder",
    fixture_ellipsoid => "ellipsoid",
    fixture_fitting_ellipsoid => "fittingEllipsoid",
    fixture_sphere => "sphere",
    fixture_fitting_sphere => "fittingSphere",
    fixture_neighbors_2d => "neighbors2D",
    fixture_neighbors_3d => "neighbors3D",
}

#[test]
fn test_fixtures_up_to_date() {
    // Every function recorded by gdpc has a Rust test above.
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

#[test]
fn test_constants() {
    let constants = FIXTURE.get("constants").unwrap();
    let sorted = |points: Value| -> Value {
        let mut items = points.as_array().unwrap().clone();
        items.sort_by_key(|v| {
            v.as_array()
                .unwrap()
                .iter()
                .filter_map(Value::as_i64)
                .collect::<Vec<_>>()
        });
        Value::Array(items)
    };
    let cases: Vec<(&str, Value, bool)> = vec![
        ("ZERO_2D", j2(vt::ZERO_2D), true),
        ("NORTHWEST_2D", j2(vt::NORTHWEST_2D), true),
        ("CARDINALS_2D", j2_list(vt::CARDINALS_2D), false),
        ("INTERCARDINALS_2D", j2_list(vt::INTERCARDINALS_2D), false),
        (
            "CARDINALS_AND_DIAGONALS_2D",
            j2_list(vt::CARDINALS_AND_DIAGONALS_2D),
            false,
        ),
        ("DIAGONALS_2D", j2_list(vt::DIAGONALS_2D), false),
        (
            "ORDERED_CARDINALS_2D",
            j2_list(vt::ORDERED_CARDINALS_2D),
            true,
        ),
        (
            "ORDERED_INTERCARDINALS_2D",
            j2_list(vt::ORDERED_INTERCARDINALS_2D),
            true,
        ),
        (
            "ORDERED_CARDINALS_AND_DIAGONALS_2D",
            j2_list(vt::ORDERED_CARDINALS_AND_DIAGONALS_2D),
            true,
        ),
        ("XYZ_3D", j3(vt::XYZ_3D), true),
        ("DOWN_3D", j3(vt::DOWN_3D), true),
        ("SOUTHWEST_3D", j3(vt::SOUTHWEST_3D), true),
        ("CARDINALS_3D", j3_list(vt::CARDINALS_3D), false),
        ("DIRECTIONS_3D", j3_list(vt::DIRECTIONS_3D), false),
        ("EDGE_DIAGONALS_3D", j3_list(vt::EDGE_DIAGONALS_3D), false),
        (
            "CORNER_DIAGONALS_3D",
            j3_list(vt::CORNER_DIAGONALS_3D),
            false,
        ),
        (
            "DIRECTIONS_AND_ALL_DIAGONALS_3D",
            j3_list(vt::DIRECTIONS_AND_ALL_DIAGONALS_3D),
            false,
        ),
        ("DIAGONALS_3D", j3_list(vt::DIAGONALS_3D), false),
        (
            "ORDERED_DIRECTIONS_3D",
            j3_list(vt::ORDERED_DIRECTIONS_3D),
            true,
        ),
        (
            "ORDERED_EDGE_DIAGONALS_3D",
            j3_list(vt::ORDERED_EDGE_DIAGONALS_3D),
            true,
        ),
        (
            "ORDERED_DIRECTIONS_AND_EDGE_DIAGONALS_3D",
            j3_list(vt::ORDERED_DIRECTIONS_AND_EDGE_DIAGONALS_3D),
            true,
        ),
        (
            "ORDERED_CORNER_DIAGONALS_3D",
            j3_list(vt::ORDERED_CORNER_DIAGONALS_3D),
            true,
        ),
        (
            "ORDERED_DIRECTIONS_AND_ALL_DIAGONALS_3D",
            j3_list(vt::ORDERED_DIRECTIONS_AND_ALL_DIAGONALS_3D),
            true,
        ),
        ("ORDERED_DIAGONALS", j3_list(vt::ORDERED_DIAGONALS), true),
    ];
    for (name, actual, ordered) in cases {
        let actual = if ordered { actual } else { sorted(actual) };
        assert_eq!(constants.get(name).unwrap(), &actual, "{name}");
    }
}

#[test]
fn test_middle_floors_but_centered_sub_rect_offset_truncates() {
    let r = Rect::new(IVec2::ZERO, IVec2::new(-3, -3));
    assert_eq!(r.middle().unwrap(), IVec2::new(-2, -2), "middle floors");
    assert_eq!(
        r.centered_sub_rect_offset(IVec2::ZERO).unwrap(),
        IVec2::new(-1, -1),
        "centered_sub_rect_offset truncates"
    );
}

#[test]
fn test_get_dimensionality_sums_flat_indices() {
    let z = IVec3::ZERO;
    assert_eq!(
        vt::get_dimensionality(z, IVec3::new(5, 0, 5)),
        (2, vec![1]),
        "one flat side"
    );
    assert_eq!(
        vt::get_dimensionality(z, IVec3::new(0, 5, 5)),
        (3, vec![0]),
        "flat index 0 sums to 0"
    );
    assert_eq!(
        vt::get_dimensionality(z, IVec3::new(0, 0, 5)),
        (2, vec![0, 1]),
        "two flat sides"
    );
}

#[test]
fn test_line_between_equal_points_is_empty() {
    assert_eq!(
        vt::line_2d(IVec2::splat(2), IVec2::splat(2), 1).unwrap(),
        [],
        "2D line between equal points"
    );
    assert_eq!(
        vt::line_3d(IVec3::ONE, IVec3::ONE, 1).unwrap(),
        [],
        "3D line between equal points"
    );
}

#[test]
fn test_line_rounds_half_to_even() {
    let points = vt::line_2d(IVec2::ZERO, IVec2::new(4, 1), 1).unwrap();
    let expected = [(0, 0), (1, 0), (2, 0), (3, 1), (4, 1)].map(|(x, y)| IVec2::new(x, y));
    assert_eq!(points, expected, "half rounds to even");
}

#[test]
fn test_true_mod_follows_python_modulo() {
    assert_eq!(
        vt::true_mod_2d(IVec2::new(-7, 7), NonZeroI32::new(3).unwrap()),
        IVec2::new(2, 1),
        "positive modulus"
    );
    assert_eq!(
        vt::true_mod_2d(IVec2::new(-7, 7), NonZeroI32::new(-3).unwrap()),
        IVec2::new(-1, -2),
        "negative modulus"
    );
}

#[test]
fn test_box_wireframe_flat_box_has_duplicates() {
    let points: Vec<IVec3> = Box::new(IVec3::ZERO, IVec3::new(2, 1, 2))
        .wireframe()
        .unwrap()
        .collect();
    assert_eq!(points.len(), 8, "wireframe point count");
    let mut unique = points;
    unique.sort_by_key(IVec3::to_array);
    unique.dedup();
    assert_eq!(unique.len(), 4, "unique wireframe point count");
}

#[test]
fn test_ellipsoid_yields_duplicate_octant_points() {
    assert_eq!(
        vt::ellipsoid(IVec3::ZERO, IVec3::ONE, false).unwrap(),
        vec![IVec3::ZERO; 8],
        "one point per octant"
    );
}

#[test]
fn test_invalid_arguments_raise_value_error() {
    assert_eq!(
        vt::Axis::try_from(3),
        Err(vt::InvalidAxisError(3)),
        "dimension 3"
    );
    assert_eq!(
        Rotation::try_from(4),
        Err(InvalidRotationError(4)),
        "rotation 4"
    );
    assert_eq!(
        Rotation::from_degrees(45),
        Err(InvalidDegreesError(45)),
        "45 degrees"
    );
}

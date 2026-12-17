//! The build area command gdrc sends: `buildarea set` to GDMC HTTP Interface 1.8+, `setbuildarea`
//! to older interfaces, picked from `OPTIONS /`'s `interfaceVersion`. GDRC addition (gdpc always
//! sends `setbuildarea`, which 1.8 removed).

#![cfg(test)]

use gdrc::editor::{Editor, EditorOptions};
use gdrc::editor_tools::center_build_area_on_player;
use gdrc::interface::{Client, InterfaceError};
use gdrc::vector_tools::Box;
use glam::IVec3;
use mockito::{Mock, Server, ServerGuard};

const OK: &str = r#"[{"status":1,"message":"ok"}]"#;
const BUILD_AREA: &str = r#"{"xFrom":0,"yFrom":0,"zFrom":0,"xTo":4,"yTo":5,"zTo":6}"#;

fn info(interface_version: Option<&str>) -> String {
    interface_version.map_or_else(
        || r#"{"minecraftVersion":"1.20.2","DataVersion":3578}"#.to_owned(),
        |version| {
            format!(
                r#"{{"minecraftVersion":"1.21.11","DataVersion":4671,"interfaceVersion":"{version}"}}"#
            )
        },
    )
}

fn editor(server: &ServerGuard) -> Editor {
    Editor::new(EditorOptions {
        host: server.url(),
        retries: 0,
        ..EditorOptions::default()
    })
}

/// Mocks `GET /buildarea` and a `POST /command` expecting `command`, `times` times.
fn expect_command(server: &mut ServerGuard, command: &str, times: usize) -> (Mock, Mock) {
    let command_mock = server
        .mock("POST", "/command")
        .match_body(command)
        .with_body(OK)
        .expect(times)
        .create();
    let build_area = server
        .mock("GET", "/buildarea")
        .with_body(BUILD_AREA)
        .expect(times)
        .create();
    (command_mock, build_area)
}

fn set_build_area_sends(interface_version: Option<&str>, command: &str) {
    let mut server = Server::new();
    let info = server
        .mock("OPTIONS", "/")
        .with_body(info(interface_version))
        .expect(1)
        .create();
    let (command_mock, build_area) = expect_command(&mut server, command, 1);
    editor(&server)
        .set_build_area(&Box::new(IVec3::ZERO, IVec3::new(4, 5, 6)))
        .unwrap();
    info.assert();
    command_mock.assert();
    build_area.assert();
    drop(server);
}

#[test]
fn interface_1_8_gets_buildarea_set() {
    set_build_area_sends(Some("1.8.4-1.21.11"), "buildarea set 0 0 0 4 5 6");
}

#[test]
fn later_interfaces_get_buildarea_set() {
    set_build_area_sends(Some("1.10.0-1.22"), "buildarea set 0 0 0 4 5 6");
    set_build_area_sends(Some("2.0.0"), "buildarea set 0 0 0 4 5 6");
}

#[test]
fn interfaces_before_1_8_get_setbuildarea() {
    set_build_area_sends(Some("1.7.0-1.21.4"), "setbuildarea 0 0 0 4 5 6");
    set_build_area_sends(Some("1.4.3"), "setbuildarea 0 0 0 4 5 6");
}

#[test]
fn interfaces_without_a_version_get_setbuildarea() {
    set_build_area_sends(None, "setbuildarea 0 0 0 4 5 6");
}

#[test]
fn unparseable_versions_get_buildarea_set() {
    set_build_area_sends(Some("dev"), "buildarea set 0 0 0 4 5 6");
}

#[test]
fn unanswered_options_falls_back_to_buildarea_set() {
    let mut server = Server::new();
    let info = server
        .mock("OPTIONS", "/")
        .with_status(404)
        .with_body("not found")
        .expect(1)
        .create();
    let (command_mock, build_area) = expect_command(&mut server, "buildarea set 0 0 0 4 5 6", 1);
    editor(&server)
        .set_build_area(&Box::new(IVec3::ZERO, IVec3::new(4, 5, 6)))
        .unwrap();
    info.assert();
    command_mock.assert();
    build_area.assert();
    drop(server);
}

#[test]
fn json_error_status_is_not_an_old_interface() {
    let mut server = Server::new();
    let info = server
        .mock("OPTIONS", "/")
        .with_status(405)
        .with_body(r#"{"message":"Method not allowed"}"#)
        .expect(1)
        .create();
    let (command_mock, build_area) = expect_command(&mut server, "buildarea set 0 0 0 4 5 6", 1);
    editor(&server)
        .set_build_area(&Box::new(IVec3::ZERO, IVec3::new(4, 5, 6)))
        .unwrap();
    info.assert();
    command_mock.assert();
    build_area.assert();
    drop(server);
}

#[test]
fn failed_detection_is_retried() {
    let mut server = Server::new();
    let failure = server
        .mock("OPTIONS", "/")
        .with_status(500)
        .expect(1)
        .create();
    let (first_command, first_build_area) =
        expect_command(&mut server, "buildarea set 0 0 0 4 5 6", 1);
    let mut editor = editor(&server);
    let area = Box::new(IVec3::ZERO, IVec3::new(4, 5, 6));
    editor.set_build_area(&area).unwrap();
    failure.assert();
    first_command.assert();
    first_build_area.assert();
    failure.remove();
    let info = server
        .mock("OPTIONS", "/")
        .with_body(info(Some("1.7.0-1.21.4")))
        .expect(1)
        .create();
    let (legacy_command, _build_area) = expect_command(&mut server, "setbuildarea 0 0 0 4 5 6", 1);
    editor.set_build_area(&area).unwrap();
    info.assert();
    legacy_command.assert();
    drop(server);
}

#[test]
fn detection_runs_once_per_editor() {
    let mut server = Server::new();
    let info = server
        .mock("OPTIONS", "/")
        .with_body(info(Some("1.8.4-1.21.11")))
        .expect(1)
        .create();
    let (command_mock, build_area) = expect_command(&mut server, "buildarea set 0 0 0 4 5 6", 2);
    let mut editor = editor(&server);
    for _ in 0..2 {
        editor
            .set_build_area(&Box::new(IVec3::ZERO, IVec3::new(4, 5, 6)))
            .unwrap();
    }
    info.assert();
    command_mock.assert();
    build_area.assert();
    drop(server);
}

#[test]
fn center_build_area_on_player_uses_the_detected_command() {
    for (version, command) in [
        (
            Some("1.8.4-1.21.11"),
            "execute at @p run buildarea set ~-1 ~-1 ~-1 ~1 ~1 ~1",
        ),
        (None, "execute at @p run setbuildarea ~-1 ~-1 ~-1 ~1 ~1 ~1"),
    ] {
        let mut server = Server::new();
        server
            .mock("OPTIONS", "/")
            .with_body(info(version))
            .create();
        let (command_mock, _build_area) = expect_command(&mut server, command, 1);
        center_build_area_on_player(&mut editor(&server), IVec3::splat(3)).unwrap();
        command_mock.assert();
        drop(server);
    }
}

#[test]
fn client_reports_the_interface_version() {
    let mut server = Server::new();
    server
        .mock("OPTIONS", "/")
        .with_body(info(Some("1.8.4-1.21.11")))
        .create();
    assert_eq!(
        Client::new(server.url()).get_interface_version().unwrap(),
        Some("1.8.4-1.21.11".to_owned())
    );
}

#[test]
fn client_reports_no_interface_version_for_old_interfaces() {
    let mut server = Server::new();
    server.mock("OPTIONS", "/").with_body(info(None)).create();
    assert_eq!(
        Client::new(server.url()).get_interface_version().unwrap(),
        None
    );
}

#[test]
fn build_area_not_set_names_both_commands() {
    let message = InterfaceError::BuildAreaNotSet.to_string();
    assert!(message.contains("/buildarea set"), "{message}");
    assert!(message.contains("/setbuildarea"), "{message}");
}

//! 设备名册从信令走到界面上。

use std::sync::{Arc, Mutex};

use similar_asserts::assert_eq;
use slint::ComponentHandle;
use syncplay::{DeviceDto, Event, Roster};

use super::super::fixtures::*;
use super::group::state;
use crate::Shell;

/// 名册走信令进来之后,音箱键按它写名字(不带进程号);那台下线就说没有设备。
#[test]
fn the_key_names_a_device_from_the_roster() {
    let (ui, deck) = projection_window();
    deck.group.assume(Some(state(&["a"], true)));
    let roster =
        Arc::new(Mutex::new(Roster::new("me".to_owned())));
    let label_after = |devices: &[(&str, &str)]| {
        let devices = devices
            .iter()
            .map(|(id, name)| DeviceDto {
                id: (*id).to_owned(),
                name: (*name).to_owned(),
            })
            .collect();
        crate::sync::link::handle(
            Event::Roster(devices),
            &ui.as_weak(),
            &roster,
            &deck.group,
        );
        deck.group.paint_now(&ui);
        ui.global::<Shell>().get_sound_label()
    };

    assert_eq!(
        label_after(&[
            ("me", "pc3 #1"),
            ("a", "小米13 #7")
        ])
        .as_str(),
        "小米13"
    );
    assert_eq!(
        label_after(&[("me", "pc3 #1")]).as_str(),
        "没有设备"
    );
}

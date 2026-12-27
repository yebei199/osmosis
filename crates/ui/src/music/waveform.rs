//! 在放的这首整首下完了,就在后台通读一遍:各处多响给播放条上那排网点波形(docs/adr/0050),
//! 节奏给播放页的画面(见 `rhythm`)。
//!
//! 界面自己认得量的是不是在放的这一首(`slint/globals/waveform.slint` 的 `ready`),
//! 所以换歌时这里什么都不必清。

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use app_core::PlaybackState;
use slint::{ComponentHandle as _, ModelRc};

use super::Deck;
use crate::{MainWindow, Player, SongLevels, Waveform};

#[derive(Clone, Default)]
pub(super) struct Desk {
    surveyor: audio::survey::Surveyor,
    /// 最近交去量的那一首。单曲循环、解不开的都不再量第二遍。
    asked: Rc<RefCell<String>>,
}

/// 该量就交出去量。每秒那趟轮询叫一次:没下完、已经量过、本机不出声时什么都不做。
pub(super) fn measure(
    ui: &MainWindow,
    deck: &Deck,
    state: &PlaybackState,
) {
    let (PlaybackState::Playing(track)
    | PlaybackState::Loading(track)) = state
    else {
        return;
    };
    // 刚点了下一首的那一瞬,状态还是上一首、流已经是新的:条上写的是谁就只量谁
    if ui.global::<Player>().get_now_id() != track.id
        || *deck.waveform.asked.borrow() == track.id
    {
        return;
    }
    let stream = deck.stream.borrow();
    let Some(health) = stream.as_ref() else {
        return;
    };
    let weak = ui.as_weak();
    let id = track.id.clone();
    let (rhythm, song) =
        (deck.rhythm.clone(), track.id.clone());
    let duration = Duration::from_millis(
        u64::try_from(track.duration_ms).unwrap_or(0),
    );
    let taken = deck.waveform.surveyor.survey(
        health,
        duration,
        audio::survey::Findings::levels(move |levels| {
            // 窗口已经关了就没人要了
            let _ = weak.upgrade_in_event_loop(move |ui| {
                show(&ui, &id, &levels);
            });
        })
        .and_rhythm(move |heard| {
            rhythm.store(song, &heard);
        }),
    );
    if taken {
        deck.waveform
            .asked
            .borrow_mut()
            .clone_from(&track.id);
    }
}

fn show(ui: &MainWindow, track: &str, levels: &[f32]) {
    ui.global::<Waveform>().set_measured(SongLevels {
        track: track.into(),
        levels: ModelRc::from(levels),
    });
    // 暂停着没有下一帧,长出来的那一下得叫醒它
    crate::runtime::pace::wake(ui);
}

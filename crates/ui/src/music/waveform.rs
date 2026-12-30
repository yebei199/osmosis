//! 把一首歌交给后台通读一遍:各处多响给播放条上那排网点波形(docs/adr/0050),节奏给播放页的
//! 画面(见 `rhythm`)。在放的这首出声时交,下一首备好时交(见 `ahead`);读完的存在磁盘上。
//!
//! 读出来的留哪几首、还在不在,都由 [`Surveyor`] 说了算,这里只在要用时去问。

use std::time::Duration;

use app_core::TrackDto;
use audio::survey::{Finding, Heard, Song, Surveyor};
use slint::{ComponentHandle as _, ModelRc};
use web_time::Instant;

use super::Deck;
use super::debut::Origin;
use crate::{MainWindow, Player, SongLevels, Waveform};

/// `track` 出声了,`stream` 是放它的那一路流。提前听好的当场就用。
pub(super) fn play(
    ui: &MainWindow,
    deck: &Deck,
    track: &TrackDto,
    stream: audio::StreamHealth,
) {
    let now = Instant::now();
    deck.debut.sound(&track.id, now);
    let surveyor = &deck.surveyor;
    surveyor.play(song(ui, deck, track), stream);
    if let Some(heard) = surveyor.found(&track.id).rhythm {
        let origin = origin(&heard, Origin::Ahead);
        deck.debut.rhythm(
            &track.id,
            origin,
            heard.whole,
            now,
        );
    }
    show(ui, surveyor, &track.id);
}

/// 接下来要放的是 `track`:等在放的那首读完就读它。
pub(super) fn prepare(
    ui: &MainWindow,
    deck: &Deck,
    track: &TrackDto,
    stream: audio::StreamHealth,
) {
    deck.surveyor.prepare(song(ui, deck, track), stream);
}

fn origin(heard: &Heard, otherwise: Origin) -> Origin {
    if heard.saved {
        Origin::Saved
    } else {
        otherwise
    }
}

fn song(
    ui: &MainWindow,
    deck: &Deck,
    track: &TrackDto,
) -> Song {
    let weak = ui.as_weak();
    let surveyor = deck.surveyor.downgrade();
    let debut = deck.debut.clone();
    let id = track.id.clone();
    let report = move |finding: &Finding| match finding {
        Finding::Levels(_) => {
            let (surveyor, id) =
                (surveyor.clone(), id.clone());
            // 窗口已经关了就没人要了
            let _ = weak.upgrade_in_event_loop(move |ui| {
                if let Some(surveyor) = surveyor.upgrade() {
                    show(&ui, &surveyor, &id);
                }
            });
        }
        Finding::Rhythm(heard) => debut.rhythm(
            &id,
            origin(heard, Origin::Live),
            heard.whole,
            Instant::now(),
        ),
    };
    Song {
        id: track.id.clone(),
        duration: Duration::from_millis(
            u64::try_from(track.duration_ms).unwrap_or(0),
        ),
        saved: saved(track),
        report: Box::new(report),
    }
}

/// 这首歌读出来的存在哪。与登录是谁无关:同一首歌谁听都一样。
fn saved(track: &TrackDto) -> Option<audio::rhythm::Saved> {
    let dir = api::state_file("rhythm-cache")?;
    let mut key = blake3::Hasher::new();
    for part in [&track.platform, &track.id] {
        key.update(&(part.len() as u64).to_le_bytes());
        key.update(part.as_bytes());
    }
    Some(audio::rhythm::Saved::new(
        &dir,
        key.finalize().as_bytes(),
    ))
}

/// 在放的是 `track`、它的响度也量好了,就画上。下一首的先搁着。
fn show(ui: &MainWindow, surveyor: &Surveyor, track: &str) {
    if ui.global::<Player>().get_now_id() != track {
        return;
    }
    let Some(levels) = surveyor.found(track).levels else {
        return;
    };
    ui.global::<Waveform>().set_measured(SongLevels {
        track: track.into(),
        levels: ModelRc::from(&*levels),
    });
    // 暂停着没有下一帧,长出来的那一下得叫醒它
    crate::runtime::pace::wake(ui);
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::task::{Context, Poll, Waker};

    use similar_asserts::assert_eq;
    use slint::Model as _;

    use super::super::ahead;
    use super::super::fixtures::{
        deck_window, track_with_id,
    };
    use super::*;

    /// 十分之一秒的锯齿波。
    fn wav() -> Vec<u8> {
        const RATE: u32 = 44_100;
        let samples = RATE / 10;
        let mut out = b"RIFF".to_vec();
        out.extend((36 + samples * 2).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16_u32.to_le_bytes());
        // PCM,单声道
        out.extend(
            [1_u16, 1].map(u16::to_le_bytes).concat(),
        );
        out.extend(RATE.to_le_bytes());
        out.extend((RATE * 2).to_le_bytes());
        // 一帧两字节,十六位
        out.extend(
            [2_u16, 16].map(u16::to_le_bytes).concat(),
        );
        out.extend(b"data");
        out.extend((samples * 2).to_le_bytes());
        for at in 0..samples {
            let level = (at % 100) as i16 * 100;
            out.extend(level.to_le_bytes());
        }
        out
    }

    /// 整首已经在歌曲缓存里的一路流。
    fn cached(dir: &Path, key: u8) -> audio::StreamHealth {
        let name = format!("{key:02x}").repeat(32);
        std::fs::write(
            dir.join(name).with_extension("audio"),
            wav(),
        )
        .expect("写测试音频");
        let stream = audio::StreamHealth::default();
        let entry = audio::CacheEntry::new(dir, &[key; 32]);
        {
            let mut opening =
                std::pin::pin!(entry.open(&stream));
            let mut context =
                Context::from_waker(Waker::noop());
            loop {
                let polled =
                    opening.as_mut().poll(&mut context);
                if let Poll::Ready(decoder) = polled {
                    assert!(decoder.is_some(), "该解得开");
                    break;
                }
                std::thread::yield_now();
            }
        }
        stream
    }

    /// 等后台把 `track` 的响度量出来。
    fn measured(deck: &Deck, track: &str) {
        let start = std::time::Instant::now();
        while deck.surveyor.found(track).levels.is_none() {
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "{track} 一直没量出来"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// 新歌还没出声,下一首先备好、量完了:新歌出声不把它冲掉,也不画上去;轮到它,当场就画。
    #[test]
    fn the_next_songs_levels_wait_for_their_turn() {
        let dir = tempfile::tempdir().expect("临时目录");
        let (ui, deck) = deck_window();
        let shown = || {
            let measured =
                ui.global::<Waveform>().get_measured();
            (
                measured.track.to_string(),
                measured.levels.row_count(),
            )
        };
        let switch = |id: &str| {
            ahead::arrive(&deck, id);
            ui.global::<Player>().set_now_id(id.into());
        };
        let (now, next) =
            (track_with_id("now"), track_with_id("next"));
        let (now_stream, next_stream) =
            (cached(dir.path(), 1), cached(dir.path(), 2));

        switch("now");
        prepare(&ui, &deck, &next, next_stream.clone());
        measured(&deck, "next");
        show(&ui, &deck.surveyor, "next");
        assert_eq!(shown().1, 0, "还没轮到它");

        play(&ui, &deck, &now, now_stream);
        switch("next");
        play(&ui, &deck, &next, next_stream);
        assert_eq!(
            shown(),
            ("next".to_owned(), audio::loudness::PARTS)
        );
    }
}

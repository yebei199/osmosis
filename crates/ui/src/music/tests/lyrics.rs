//! 歌词请求回来时的归属。

use std::cell::RefCell;
use std::rc::Rc;
use std::task::{Poll, Waker};

use similar_asserts::assert_eq;

use super::group::state;
use super::*;

/// 一个由测试决定何时回来的歌词请求:送到的响应与等它的那个 waker。
type Reply = Rc<
    RefCell<(Option<app_core::LyricDto>, Option<Waker>)>,
>;

/// 起播到「加载中」就停住,并发出这首的歌词请求。
fn load_and_request(deck: &Deck, id: &str) -> Reply {
    let playback = deck.playback.clone();
    let track = track_with_id(id);
    slint::spawn_local(async move {
        app_core::play(
            &playback,
            track,
            |_| {
                std::future::pending::<Result<(), String>>()
            },
            |()| {},
        )
        .await;
    })
    .expect("event loop must be running");

    let reply = Reply::default();
    let waiting = reply.clone();
    fetch_lyrics(
        deck,
        id.to_owned(),
        std::future::poll_fn(move |cx| {
            let mut slot = waiting.borrow_mut();
            match slot.0.take() {
                Some(dto) => Poll::Ready(Ok(dto)),
                None => {
                    slot.1 = Some(cx.waker().clone());
                    Poll::Pending
                }
            }
        }),
    );
    reply
}

fn answer(reply: &Reply, text: &str) {
    let waker = {
        let mut slot = reply.borrow_mut();
        slot.0 = Some(app_core::LyricDto {
            lines: vec![app_core::LyricLineDto {
                start_ms: 0,
                end_ms: 1_000,
                text: text.to_owned(),
                translation: None,
            }],
        });
        slot.1.take()
    };
    // 借用先还掉:唤醒会就地轮询那个 future。
    waker.expect("请求该已经在等着了").wake();
}

fn held(deck: &Deck) -> Vec<String> {
    deck.lyrics
        .lines
        .borrow()
        .iter()
        .map(|line| line.text.clone())
        .collect()
}

#[test]
fn a_late_reply_for_the_previous_track_is_dropped() {
    let (_ui, deck) = deck_window_pumped();
    let first = load_and_request(&deck, "a");
    let second = load_and_request(&deck, "b");

    answer(&second, "words of b");
    answer(&first, "words of a");

    assert_eq!(held(&deck), vec!["words of b".to_owned()]);
}

/// 转成只当遥控器:本机上一首的歌词撤掉,不挂在远端那首下面。
#[test]
fn becoming_a_silent_member_drops_the_local_lyric() {
    let (ui, deck) = projection_window();
    deck.lyrics.lines.replace(vec![
        app_core::LyricLineDto {
            start_ms: 0,
            end_ms: 1_000,
            text: "local words".to_owned(),
            translation: None,
        },
    ]);
    ui.global::<Viz>().set_lyric_line("local words".into());
    ui.global::<Viz>()
        .set_lyric_translation("local translation".into());
    deck.group.assume(Some(state(&["pc"], true)));

    playback::transport::rest_local(&ui, &deck);

    assert!(deck.lyrics.lines.borrow().is_empty());
    assert_eq!(ui.global::<Viz>().get_lyric_line(), "");
    assert_eq!(
        ui.global::<Viz>().get_lyric_translation(),
        ""
    );
}

//! 歌词请求回来时的归属。

use std::cell::RefCell;
use std::rc::Rc;
use std::task::{Poll, Waker};

use similar_asserts::assert_eq;

use super::group::state;
use super::*;
use crate::runtime::lyric_push::LyricPush;

type Answer = Result<app_core::LyricDto, api::ApiError>;

/// 一个由测试决定何时回来的歌词请求:送到的响应与等它的那个 waker。
type Reply = Rc<RefCell<(Option<Answer>, Option<Waker>)>>;

/// 起播到「加载中」就停住,并发出这首的歌词请求。
fn load_and_request(
    ui: &MainWindow,
    deck: &Deck,
    id: &str,
) -> Reply {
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
        ui,
        deck,
        id.to_owned(),
        std::future::poll_fn(move |cx| {
            let mut slot = waiting.borrow_mut();
            match slot.0.take() {
                Some(reply) => Poll::Ready(reply),
                None => {
                    slot.1 = Some(cx.waker().clone());
                    Poll::Pending
                }
            }
        }),
    );
    reply
}

fn line(text: &str) -> app_core::LyricLineDto {
    app_core::LyricLineDto {
        start_ms: 0,
        end_ms: 1_000,
        text: text.to_owned(),
        translation: None,
    }
}

fn answer(reply: &Reply, text: &str) {
    send(
        reply,
        Ok(app_core::LyricDto {
            lines: vec![line(text)],
        }),
    );
}

fn send(reply: &Reply, result: Answer) {
    let waker = {
        let mut slot = reply.borrow_mut();
        slot.0 = Some(result);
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

fn pending(ui: &MainWindow) -> bool {
    ui.global::<Viz>().get_lyric_pending()
}

#[test]
fn a_late_reply_for_the_previous_track_is_dropped() {
    let (ui, deck) = deck_window_pumped();
    let first = load_and_request(&ui, &deck, "a");
    let second = load_and_request(&ui, &deck, "b");

    answer(&second, "words of b");
    answer(&first, "words of a");

    assert_eq!(held(&deck), vec!["words of b".to_owned()]);
}

/// 播放页开着:歌词的推送只在这时往界面上写。
fn play_page_open() -> (MainWindow, Deck, LyricPush) {
    let (ui, deck) = deck_window_pumped();
    ui.global::<Shell>().set_play_page_open(true);
    (ui, deck, LyricPush::default())
}

/// 歌词在路上时界面知道是「还不知道」;前一首迟到的回信不算这一首的定论。
#[test]
fn a_request_in_flight_is_not_a_song_without_lyrics() {
    let (ui, deck, mut push) = play_page_open();
    let first = load_and_request(&ui, &deck, "a");
    let second = load_and_request(&ui, &deck, "b");
    assert!(pending(&ui));

    answer(&first, "words of a");
    push.tick(&ui, &deck.lyrics);
    assert!(pending(&ui), "上一首的回信当成了这一首的");

    answer(&second, "words of b");
    push.tick(&ui, &deck.lyrics);
    assert!(!pending(&ui));
}

/// 取歌词失败也是定论:这一首就按没有歌词摆,不一直等着。
#[test]
fn a_failed_request_settles_as_no_lyrics() {
    let (ui, deck, mut push) = play_page_open();
    let reply = load_and_request(&ui, &deck, "a");

    send(
        &reply,
        Err(api::ApiError::Transport("断网".to_owned())),
    );
    push.tick(&ui, &deck.lyrics);

    assert!(!pending(&ui));
    assert!(held(&deck).is_empty());
}

/// 转成只当遥控器:本机上一首的歌词撤掉,不挂在远端那首下面。
#[test]
fn becoming_a_silent_member_drops_the_local_lyric() {
    let (ui, deck) = projection_window();
    deck.lyrics.settle(vec![line("local words")]);
    show_lyric(&ui, "local words");
    deck.group.assume(Some(state(&["pc"], true)));

    playback::transport::rest_local(&ui, &deck);

    assert!(held(&deck).is_empty());
    assert_eq!(shown_lyric_rows(&ui), 0);
    assert!(!pending(&ui));
}

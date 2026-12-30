//! 下一首除了声音还要备好什么:节奏与响度(交给 `waveform` 排队听)、封面、封面的远近图。
//! 少哪样,换过去的头几拍封面都不涨。
//!
//! 声音是 `playback::advance` 备的,备好了才轮到这里。队列一改,备着的不是接下来那首了就丢掉。

use std::cell::RefCell;
use std::rc::Rc;

use app_core::TrackDto;
use audio::survey::Surveyor;
use slint::ComponentHandle as _;

use super::{Deck, waveform};
use crate::imagery::depth::{self, Found};
use crate::viz::effect::takes_depth;
use crate::{MainWindow, Viz};

/// 一首歌的标识与它的封面文件。
type Cover = (String, Vec<u8>);

/// 备好的封面:哪一首的,与原样的字节。备着的是哪一首由 [`Surveyor::preparing`] 说了算。
#[derive(Clone, Default)]
pub(super) struct Ahead(Rc<RefCell<Option<Cover>>>);

impl Ahead {
    /// 拿走 `track` 的封面。备的是别人的就扔掉。
    fn take(&self, track: &str) -> Option<Vec<u8>> {
        self.0
            .take()
            .filter(|(id, _)| id == track)
            .map(|(_, cover)| cover)
    }

    fn put(&self, track: String, cover: Vec<u8>) {
        self.0.replace(Some((track, cover)));
    }
}

/// 换到 `track` 了,交出备好的封面。备着的是它,听到一半的就接着听;不是就作废。
pub(super) fn arrive(
    deck: &Deck,
    track: &str,
) -> Option<Vec<u8>> {
    deck.surveyor.arrive(track);
    deck.ahead.take(track)
}

fn still_preparing(
    surveyor: &Surveyor,
    track: &str,
) -> bool {
    surveyor.preparing().as_deref() == Some(track)
}

/// 备着的该怎么办。
#[derive(Debug, PartialEq, Eq)]
enum Step {
    Keep,
    Drop,
    Prepare,
}

/// `held` 是备着的那首,`next` 是接下来要放的,`ready` 是声音已经备好的。
fn step(
    held: Option<&str>,
    next: Option<&str>,
    ready: Option<&str>,
) -> Step {
    match next.filter(|_| next == ready) {
        next if next == held => Step::Keep,
        None => Step::Drop,
        Some(_) => Step::Prepare,
    }
}

/// 对一遍:接下来是 `next`,备着的跟上它。轮询每秒叫一次,没变就什么都不做。
pub(super) fn tend(
    ui: &MainWindow,
    deck: &Deck,
    next: Option<&TrackDto>,
) {
    let sound = deck.prefetched.borrow().as_ref().map(
        |(id, (_, health))| (id.clone(), health.clone()),
    );
    let held = deck.surveyor.preparing();
    let todo = step(
        held.as_deref(),
        next.map(|next| next.id.as_str()),
        sound.as_ref().map(|(id, _)| id.as_str()),
    );
    match (todo, next, sound) {
        (Step::Keep, ..) => {}
        (Step::Prepare, Some(next), Some((_, health))) => {
            deck.ahead.0.take();
            waveform::prepare(ui, deck, next, health);
            fetch_pictures(ui, deck, next);
        }
        _ => {
            deck.ahead.0.take();
            deck.surveyor.forget_next();
        }
    }
}

/// 封面留在手上;远近图取来就进了磁盘,换歌时从那里拿。取不到不声张,到时照常再取。
fn fetch_pictures(
    ui: &MainWindow,
    deck: &Deck,
    track: &TrackDto,
) {
    let Some(url) = track.cover.clone() else {
        return;
    };
    if takes_depth(ui.global::<Viz>().get_viz_effect()) {
        fetch_depth(
            deck.surveyor.clone(),
            track.id.clone(),
            url.clone(),
            depth::RETRIES,
        );
    }
    let (ahead, surveyor) =
        (deck.ahead.clone(), deck.surveyor.clone());
    let id = track.id.clone();
    let _ = slint::spawn_local(async move {
        if let Ok(bytes) = api::fetch_bytes(&url).await
            && still_preparing(&surveyor, &id)
        {
            ahead.put(id, bytes);
        }
    });
}

/// 服务端忙就过一会儿再问,最多再问 `left` 次;不备这首了就算了。
fn fetch_depth(
    surveyor: Surveyor,
    track: String,
    url: String,
    left: u32,
) {
    let _ = slint::spawn_local(async move {
        let busy =
            matches!(depth::fetch(&url).await, Found::Busy);
        if !busy || left == 0 {
            return;
        }
        slint::Timer::single_shot(
            depth::RETRY_AFTER,
            move || {
                if still_preparing(&surveyor, &track) {
                    fetch_depth(
                        surveyor,
                        track,
                        url,
                        left - 1,
                    );
                }
            },
        );
    });
}

#[cfg(test)]
mod tests {
    use similar_asserts::assert_eq;

    use super::*;

    /// 声音备好了、又正是接下来那首才备;队列改了、换到它了都放下。
    #[test]
    fn only_the_coming_song_is_held() {
        let (a, b) = (Some("a"), Some("b"));
        for (held, next, ready, expected) in [
            (None, a, None, Step::Keep),
            (None, a, a, Step::Prepare),
            (a, a, a, Step::Keep),
            (a, b, a, Step::Drop),
            (a, b, b, Step::Prepare),
            (a, b, None, Step::Drop),
            (a, None, a, Step::Drop),
            (None, b, a, Step::Keep),
        ] {
            assert_eq!(
                step(held, next, ready),
                expected,
                "{held:?} {next:?} {ready:?}"
            );
        }
    }

    /// 封面只给它自己那首,拿一次就空了。
    #[test]
    fn a_cover_is_handed_to_its_own_song_once() {
        let ahead = Ahead::default();
        ahead.put("a".to_owned(), vec![7]);
        assert_eq!(ahead.take("a"), Some(vec![7]));
        assert_eq!(ahead.take("a"), None);

        ahead.put("a".to_owned(), vec![7]);
        assert_eq!(ahead.take("b"), None);
        assert_eq!(ahead.take("a"), None);
    }
}

//! 随机的次序问服务端要(`docs/adr/0051`)。客户端照等概率洗好立刻放,答回来再换上
//! 还没放的那一段;问不到就维持等概率。组里不问:组的次序归服务端。

use std::cell::RefCell;
use std::future::Future;
use std::rc::Rc;

use app_core::{Unplayed, permutation_of};

use super::*;

/// 海报上的随机播放键等次序最多这么久(ADR 0051)。
const WAIT: core::time::Duration =
    core::time::Duration::from_secs(1);

/// 随机开着且还没放的不止一首,就去问它们的次序。
pub(super) fn ask(ui: &MainWindow, deck: &Deck) {
    ask_with(ui, deck, api::shuffled);
}

/// 同 [`ask`],请求由调用者给。
pub(super) fn ask_with<F>(
    ui: &MainWindow,
    deck: &Deck,
    request: impl FnOnce(Vec<String>) -> F,
) where
    F: Future<Output = Result<Vec<u32>, api::ApiError>>
        + 'static,
{
    if deck.group.is_member() {
        return;
    }
    let (asked, ids) = {
        let queue = deck.queue.borrow();
        if !queue.is_shuffled() {
            return;
        }
        let asked = queue.unplayed();
        if asked.indices.len() < 2 {
            return;
        }
        let ids: Vec<String> = asked
            .indices
            .iter()
            .map(|&index| queue.tracks()[index].id.clone())
            .collect();
        (asked, ids)
    };
    let reply = request(ids);
    let deck = deck.clone();
    let weak = ui.as_weak();
    let _ = slint::spawn_local(async move {
        let reply = reply.await;
        let Some(ui) = weak.upgrade() else { return };
        match reply {
            Ok(order) => settle(&ui, &deck, &asked, &order),
            Err(error) => {
                log::debug!("问随机次序没问成: {error}");
            }
        }
    });
}

/// 答案到了:换上,并让看着次序的几样跟上。
fn settle(
    ui: &MainWindow,
    deck: &Deck,
    asked: &Unplayed,
    order: &[u32],
) {
    // 问的这会儿进了组,本机队列就不归这里管了
    if deck.group.is_member()
        || !deck.queue.borrow_mut().arrange(asked, order)
    {
        return;
    }
    let next = upcoming(deck);
    drop_stale(
        &deck.prefetched,
        next.as_ref().map(|track| track.id.as_str()),
    );
    ahead::tend(ui, deck, next.as_ref());
    checkpoint(deck, deck.queue.borrow().index());
    push_media(ui, deck);
}

/// 随机播放键:先问整批的次序,从里面挑第一首放得出来的起播;[`WAIT`] 内等不到就
/// 等概率挑一首。等的时候用户又点了别的歌或换了批,这一下作废;只是翻到别的页去了,照放。
pub(super) fn play_dealt<F>(
    ui: &MainWindow,
    deck: &Deck,
    tracks: Vec<TrackDto>,
    request: impl FnOnce(Vec<String>) -> F,
) where
    F: Future<Output = Result<Vec<u32>, api::ApiError>>
        + 'static,
{
    let reply = request(
        tracks
            .iter()
            .map(|track| track.id.clone())
            .collect(),
    );
    let pressed = stamp(deck);
    let from = deck.views.current_source();
    let deck = deck.clone();
    let weak = ui.as_weak();
    within(reply, move |answer| {
        let Some(ui) = weak.upgrade() else { return };
        if stamp(&deck) != pressed {
            return;
        }
        let dealt = answer
            .and_then(|order| {
                permutation_of(&order, tracks.len())
            })
            .and_then(|order| {
                led_by_playable(order, &tracks)
            });
        let (index, order) = match dealt {
            Some((index, order)) => (index, Some(order)),
            None => {
                let Some(index) =
                    any_of(&tracks, shuffle_seed())
                else {
                    return;
                };
                (index, None)
            }
        };
        start(&ui, &deck, true, tracks, index, order, from);
    });
}

/// 用户点过几次歌、队列换过几批、在不在组里:都没变,等着的那一下才还算数。
fn stamp(deck: &Deck) -> (u64, u64, bool) {
    (
        deck.presses.get(),
        deck.queue.borrow().batch(),
        deck.group.is_member(),
    )
}

/// 把次序里第一首放得出来的提到最前,交出它和整份次序。一首都放不出来是 `None`。
fn led_by_playable(
    mut order: Vec<usize>,
    tracks: &[TrackDto],
) -> Option<(usize, Vec<usize>)> {
    let at = order.iter().position(|&index| {
        !tracks[index].facets.no_source
    })?;
    let first = order.remove(at);
    order.insert(0, first);
    Some((first, order))
}

/// `reply` 与超时谁先到,`then` 就按那一个跑一次;超时给 `None`,请求出错也是。
fn within(
    reply: impl Future<Output = Result<Vec<u32>, api::ApiError>>
    + 'static,
    then: impl FnOnce(Option<Vec<u32>>) + 'static,
) {
    let then = Rc::new(RefCell::new(Some(then)));
    let late = then.clone();
    slint::Timer::single_shot(WAIT, move || {
        let then = late.borrow_mut().take();
        if let Some(then) = then {
            then(None);
        }
    });
    let _ = slint::spawn_local(async move {
        let reply = reply.await;
        if let Err(error) = &reply {
            log::debug!("问随机次序没问成: {error}");
        }
        let then = then.borrow_mut().take();
        if let Some(then) = then {
            then(reply.ok());
        }
    });
}

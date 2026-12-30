//! 预取下一首,以及队列的推进 —— 手动的与放完自动的两条路。

use super::*;
use crate::Player;
use crate::music::*;

/// 取走备好的那一份 —— **只在它确实是这一首时**。
///
/// 不是这一首就地丢掉:用户中途点了列表里别的歌、或洗了牌,备的那一份再也用不上,
/// 留着只是占一个临时文件和一条还在跑的下载。认错了则更糟 —— 会放出一首
/// 根本没点过的歌。
///
/// 泛型是为了能单独测这道校验:备好的那一份是解码器,测试里造不出来,
/// 而这里唯一的逻辑是"id 对不对得上",与备的是什么东西无关。
pub(in crate::music) fn take_prefetched<T>(
    slot: &RefCell<Option<(String, T)>>,
    wanted: &str,
) -> Option<T> {
    let (id, ready) = slot.borrow_mut().take()?;
    (id == wanted).then_some(ready)
}

/// 备好的那一份已经不是接下来要放的 `next`,就丢掉;是的话原样留着。
pub(in crate::music) fn drop_stale<T>(
    slot: &RefCell<Option<(String, T)>>,
    next: Option<&str>,
) {
    let mut slot = slot.borrow_mut();
    if slot
        .as_ref()
        .is_some_and(|(id, _)| Some(id.as_str()) != next)
    {
        *slot = None;
    }
}

/// 接下来要放的那一首,预取备的就是它。
///
/// 独奏是本机队列的下一首。组里出声时是全局状态预告的那一首(`next`,#154):本机队列
/// 只是执行副本,随机次序在服务端;切歌时直接用备好的,不必现取直链、现开流 —— 那两三秒
/// 正是每首开头被吃掉的那一段。只当遥控器不出声,不备。
pub(in crate::music) fn upcoming(
    deck: &Deck,
) -> Option<app_core::TrackDto> {
    if !follows_the_group(deck) {
        return deck
            .queue
            .borrow()
            .peek_next_skipping(|track| deck.skips(track))
            .cloned();
    }
    if deck.group.standing() != app_core::Standing::Output {
        return None;
    }
    deck.group.now()?.next.map(|next| next.track)
}

/// 备下一首:与正常播放走**同一个** [`prepare`],只是备好了先搁着。
///
/// 失败不声张:预取只是提速,它没成的话照常走原路,用户什么都不会察觉。
#[cfg(not(target_arch = "wasm32"))]
pub(in crate::music) fn start_prefetch(
    ui: &MainWindow,
    deck: &Deck,
    track: app_core::TrackDto,
) {
    deck.prefetching.set(true);
    let weak = ui.as_weak();
    let deck = deck.clone();
    slint::spawn_local(async move {
        let ready = prepare(
            deck.player.clone(),
            // 预取失败不声张:它只是提速,没成就照常走原路
            None,
            track.clone(),
            audio::StreamHealth::for_track(
                track.duration_ms,
            ),
        )
        .await;
        deck.prefetching.set(false);
        match ready {
            Ok((decoded, health)) => {
                log::info!("预取就绪: {}", track.title);
                *deck.prefetched.borrow_mut() =
                    Some((track.id, (decoded, health)));
                // 路上队列可能已经改了:备的还是不是接下来那首,由它自己对
                if let Some(ui) = weak.upgrade() {
                    ahead::tend(
                        &ui,
                        &deck,
                        upcoming(&deck).as_ref(),
                    );
                }
            }
            Err(error) => {
                log::info!(
                    "预取没成,这首不再预取: {}: {error}",
                    track.title
                );
                *deck.prefetch_failed.borrow_mut() =
                    Some(track.id);
            }
        }
    })
    .expect("event loop must be running");
}

/// 手动「下一首」:队列前进一首;到底了就停下并说明
/// (循环语义见 `CONTEXT.md`「队列」)。
#[cfg(not(target_arch = "wasm32"))]
pub(in crate::music) fn advance(
    ui: &MainWindow,
    deck: &Deck,
) {
    // 规则可能是这批歌装进队列之后才建的,前进这一刻再认一次(#161)。
    // 暂无音源的红心走同一条路跳过
    let round = deck.queue.borrow().round();
    let has_next = deck
        .queue
        .borrow_mut()
        .next_skipping(shuffle_seed(), |track| {
            deck.skips(track)
        })
        .is_some();
    after_advance(ui, deck, has_next);
    ask_on_new_round(ui, deck, round);
}

/// 播完一首的自动推进:与手动只差队列入口 —— 单曲循环时留在本曲重放。
/// 日推、电台那一批里已经听过的(哪台设备上听的都算)也跳过,见 `music::heard`。
#[cfg(not(target_arch = "wasm32"))]
pub(in crate::music) fn advance_auto(
    ui: &MainWindow,
    deck: &Deck,
) {
    let heard = crate::music::heard::skipper(deck);
    let round = deck.queue.borrow().round();
    let has_next = deck
        .queue
        .borrow_mut()
        .advance_auto_skipping(shuffle_seed(), |track| {
            deck.skips(track) || heard(track)
        })
        .is_some();
    after_advance(ui, deck, has_next);
    ask_on_new_round(ui, deck, round);
}

/// 列表循环回卷开了新一轮:那一轮刚照等概率洗过,去问次序。
#[cfg(not(target_arch = "wasm32"))]
fn ask_on_new_round(
    ui: &MainWindow,
    deck: &Deck,
    round: u64,
) {
    if deck.queue.borrow().round() != round {
        crate::music::shuffle::ask(ui, deck);
    }
}

/// 推进之后的收尾:有歌就放,没有就停。
#[cfg(not(target_arch = "wasm32"))]
pub(in crate::music) fn after_advance(
    ui: &MainWindow,
    deck: &Deck,
    has_next: bool,
) {
    if has_next {
        play_current(ui, deck);
        // 切歌是已有批次的执行事件,不续取时也要保存新的恢复检查点。
        checkpoint(deck, deck.queue.borrow().index());
    } else {
        // 放完的这一首也是一次结束:听了多久照样补记,服务端据此判听过。
        report_previous_listened(deck);
        // 声音也要停:循环关着在最后一首按「下一首」、或正在放的被屏蔽了,播放器里
        // 还有源,只清界面的话耳朵还在听那一首。放完了的这一停是零长度的。
        if let Ok(player) = deck.player.as_ref() {
            player.stop();
        }
        // 状态机也要停:不停的话它仍是 Playing,自动续播每秒都会再撞进来。
        deck.playback.borrow_mut().stop();
        ui.global::<Player>()
            .set_playback_text(QUEUE_DONE.into());
        ui.global::<Player>().set_is_playing(false);
        // 手上没歌了就别再指着谁。留着的话列表上最后那一行一直标着在放 ——
        // 「投影过期」换个地方犯(见 crate::notice 的模块注释)。
        ui.global::<Player>()
            .set_now_id(slint::SharedString::new());
        crate::music::radio::ran_dry(deck);
    }
}

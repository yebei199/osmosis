//! 传输核心:起播一首、播放状态的每帧推送,以及放完自动接上下一首。
//!
//! ⏯ 那一下不在这里:它要先知道这一下落在哪台设备上,归 `dispatch`。

use super::*;
use crate::Player;
use crate::Shell;
use crate::Viz;
use crate::music::*;

/// 放队列的当前曲目:取直链 → 开流 → 解码 → 出声,经 `app_core::play` 记账。
///
/// 每次起播记成一个 `play` 动作(#121):`prepared`(直链、开流、解码都好了)、
/// `sound`(源交给了播放器)、`model`(界面状态写进去),最后由渲染循环打
/// `drawn`。点一首歌从回调到这里是同步的一串调用,中间没有 await,
/// 所以 `begin` 就是点下去的那一刻。
#[cfg(not(target_arch = "wasm32"))]
pub(in crate::music) fn play_current(
    ui: &MainWindow,
    deck: &Deck,
) {
    let Some(track) =
        deck.queue.borrow().current().cloned()
    else {
        return;
    };
    radio::resumed_playback(deck);
    let action =
        crate::runtime::trace::Action::begin("play");
    deck.debut.begin(&track.id);
    let ahead = ahead::arrive(deck, &track.id);

    // 备好的那一份先取走 —— 取不到就是走原路。这一步要在停旧歌之前:
    // 备着的话下面那段等待根本不存在,声音接上就换。
    let ready =
        take_prefetched(&deck.prefetched, &track.id);
    let instant = ready.is_some();

    // 上一首听了多久,补记给服务端(#157)。**必须在停它之前读位置** ——
    // `player.stop()` 之后 `position()` 读到的是清零后的状态,不是它
    // 放到哪了。切歌与自动续播都会经过这里,所以「切歌」与「播完」两种
    // 都在这里报出去。
    report_previous_listened(deck);
    deck.listen_clock.take();

    // **旧歌立刻停。** 界面下面几行就要换成新歌了,让耳朵继续听上一首是自相矛盾
    // ——「封面换了但还在放上一首」正是这么来的。备好了的话这一停是零长度的。
    if let Ok(player) = deck.player.as_ref() {
        player.stop();
    }
    ui.global::<Player>().set_is_playing(false);
    ui.global::<Player>().set_now_loading(!instant);
    let health =
        audio::StreamHealth::for_track(track.duration_ms);
    deck.stream.replace(Some(health.clone()));
    deck.seeking.take();
    ui.global::<Player>().set_buffering(false);
    ui.global::<Player>().set_download_percent(-1);

    // spawn_local 的 future 要到下一轮事件循环才跑,而 Loading 要立刻显示。
    //
    // 状态先写进 `playback`,再让状态行与列表都从它读:列表那一行的加载态
    // 是用户手指底下唯一看得见的反馈,晚一帧就等于没有。
    ui.global::<Player>().set_playback_text(
        describe_playback(&PlaybackState::Loading(
            track.clone(),
        ))
        .into(),
    );
    mark_loading(ui, deck, Some(&track.id));

    // 播放页的歌名与封面。旧封面立刻清掉 —— 新歌配旧图比空着更误导。
    ui.global::<Player>()
        .set_now_id(track.id.clone().into());
    reveal_now_playing(ui, deck);
    ui.global::<Viz>()
        .set_now_title(track.title.clone().into());
    ui.global::<Viz>().set_now_artists(
        join_artists(&track.artists).into(),
    );
    crate::imagery::cover::clear_playing(ui);

    // 歌词也随歌换。取不到不影响播放 —— 没歌词是正常状态,不是故障(见 crates/contract)。
    let id = track.id.clone();
    fetch_lyrics(ui, deck, track.id.clone(), async move {
        api::lyric(&id).await
    });

    // 播放页场景也跟着清:与上面那两样同一条原则。少了这一步,取封面的那几百毫秒里
    // 场景仍是上一首;而封面取不到时(CDN 会过期、有的歌根本没有封面)它会
    // **一直**是上一首(见 `CONTEXT.md`「播放页效果」)。
    deck.cover.clear(ui);
    // 媒体控件那份同理:锁屏上挂着上一首的封面,比空着更误导。
    deck.media.clear_art();

    // 这一首的封面轮次:后台解码排队时问它,轮到时已经切走就不解(#137 ⑥)
    let turn = deck
        .cover_turn
        .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        + 1;
    if let Some(url) = track.cover.clone() {
        let weak = ui.as_weak();
        let cover = deck.cover.clone();
        let media = deck.media.clone();
        let playback = deck.playback.clone();
        let id = track.id.clone();
        let turns = deck.cover_turn.clone();
        slint::spawn_local(async move {
            // 拿不到或解不出就保持空图:封面 CDN 会过期,失败是常态(见 cover.rs)。
            // 同一次解码喂几处:界面的封面卡、播放页的糊背景、播放页场景的纹理。
            // 解码与取色在后台线程上做,UI 线程只剩把像素包成图那一下。
            let still_this_track = move || {
                turns.load(std::sync::atomic::Ordering::SeqCst) == turn
            };
            let bytes = match ahead {
                Some(bytes) => Ok(bytes),
                None => api::fetch_bytes(&url).await,
            };
            if let Ok(bytes) = bytes
                && let Some(decoded) =
                    crate::imagery::cover::decode_off_thread(
                        bytes,
                        still_this_track,
                    )
                    .await
                && let Some(ui) = weak.upgrade()
            {
                // 连按下一首时,先发的请求可能后回来。到这时它已经不是当前这首,
                // 换上去就是「A 的封面配 B 的歌」—— 与 `app_core::play` 的代际
                // 校验同一个道理,只是这里对得上 id 就够了。
                if current_id(playback.borrow().state())
                    != Some(id.as_str())
                {
                    return;
                }
                // 一张图三个去处:封面卡、播放页场景、媒体控件。
                // `Arc` 免掉后面几个各拷一份兆级字节。
                let pixels = Arc::new(
                    crate::imagery::cover::show_playing(
                        &ui, decoded,
                    ),
                );
                cover.came_from(&url);
                cover.replace(&ui, pixels.clone());
                media.set_art(pixels);
                crate::media::push(&ui, &playback, &media);
            }
        })
        .expect("event loop must be running");
    }

    // 迁移过来的那一首不从头放(见 `migrate`)。当场取走:这一份只属于这一次起播,
    // 留到下一首就会让一首新点的歌从半路开始。
    let start = deck.start_at.take();
    // 这一批后面的歌可能已经在别的设备上听过了:趁这一首在放,问一句(见 `music::heard`)
    crate::music::heard::refresh(deck);

    let deck = deck.clone();
    let weak = ui.as_weak();
    slint::spawn_local(async move {
        let commit = deck.clone();
        let player = deck.player.clone();
        // 取直链失败时 prepare 要能弹一条通知,那需要一个窗口句柄。
        let noticing = weak.clone();
        let preparing = action.clone();
        let committing = action.clone();
        let listening = weak.clone();
        let playing = track.clone();
        app_core::play(
            &deck.playback,
            track,
            move |track| async move {
                // 备好了就直接交出去 —— 与现取的那份走同一个类型、同一段提交路径,
                // 差别只有"等不等"。
                let prepared = match ready {
                    Some(ready) => Ok(ready),
                    None => {
                        prepare(
                            player,
                            Some(noticing),
                            track,
                            health,
                        )
                        .await
                    }
                };
                preparing.mark("prepared");
                prepared
            },
            move |(decoded, health)| {
                emit(
                    &commit.player,
                    &commit.stream,
                    &commit.seeking,
                    decoded,
                    health.clone(),
                    start,
                );
                committing.mark("sound");
                if let Some(ui) = listening.upgrade() {
                    waveform::play(
                        &ui, &commit, &playing, health,
                    );
                }
            },
        )
        .await;

        if let Some(ui) = weak.upgrade() {
            let (playing, text) = {
                let state = deck.playback.borrow();
                (
                    // 迁移过来、按要求停在锚点上的那一首也是 `Playing` 态 ——
                    // 在不在出声问播放器本身,不猜(#137 ③)。
                    matches!(
                        state.state(),
                        PlaybackState::Playing(_)
                    ) && deck
                        .player
                        .as_ref()
                        .as_ref()
                        .is_ok_and(|player| {
                            !player.is_paused()
                        }),
                    describe_playback(state.state()),
                )
            };
            ui.global::<Player>().set_is_playing(playing);
            ui.global::<Player>()
                .set_playback_text(text.into());
            ui.global::<Player>().set_now_loading(false);
            // 放起来了就把断流横幅收掉:声音回来了,那句话已经过期。
            if playing {
                ui.global::<Shell>().set_banner_text(
                    slint::SharedString::new(),
                );
            }
            // 这一首要么放起来了、要么失败了,行上的加载态该收了。
            // 被顶掉的那次连这里都到不了 —— `app_core::play` 提前返回。
            mark_loading(&ui, &deck, None);
            // 组里备好了就当场对准一次:起播还没到的话报就绪,不等下一拍(#154)。
            if follows_the_group(&deck) {
                align(&ui, &deck);
            }
            // 换歌立刻报出去。等下一次轮询是 1 秒之后,锁屏上会慢半拍。
            push_media(&ui, &deck);
            action.mark("model");
            deck.frames.after_next_frame(action);
        }
    })
    .expect("event loop must be running");
}

/// 撤下手上的歌词,连同已经推给界面的那一份。
#[cfg(not(target_arch = "wasm32"))]
fn clear_lyrics(ui: &MainWindow, deck: &Deck) {
    deck.lyrics.settle(Vec::new());
    crate::runtime::lyric_push::blank(ui, false);
}

/// 撤下上一首的歌词(旧歌词配新歌比空着更误导),等 `id` 这首的回来再整批换上。
/// 回来时当前曲目已经不是它就整份丢掉:连按下一首时,先发的请求可能后回来。
///
/// 取不到也要给个定论:播放页在等它决定封面摆中间还是让出一栏。
#[cfg(not(target_arch = "wasm32"))]
pub(in crate::music) fn fetch_lyrics(
    ui: &MainWindow,
    deck: &Deck,
    id: String,
    request: impl core::future::Future<
        Output = Result<app_core::LyricDto, api::ApiError>,
    > + 'static,
) {
    deck.lyrics.expect();
    crate::runtime::lyric_push::blank(ui, true);
    let lyrics = deck.lyrics.clone();
    let playback = deck.playback.clone();
    let weak = ui.as_weak();
    slint::spawn_local(async move {
        let reply = request.await;
        if current_id(playback.borrow().state())
            != Some(id.as_str())
        {
            return;
        }
        lyrics.settle(match reply {
            Ok(dto) => app_core::shown_lyric(dto.lines),
            Err(error) => {
                log::warn!("取歌词失败: {error}");
                Vec::new()
            }
        });
        // 歌词由渲染循环取走:暂停着、定格着都没有下一帧,得叫醒它。
        if let Some(ui) = weak.upgrade() {
            crate::runtime::pace::wake(&ui);
        }
    })
    .expect("event loop must be running");
}

/// 本机停下,不接着往下放:退出组、只当遥控器时用。
///
/// 只按停,不清队列 —— 用户按一下播放键就能从这里接着听,而那一下是他自己按的。
#[cfg(not(target_arch = "wasm32"))]
pub(in crate::music) fn rest_local(
    ui: &MainWindow,
    deck: &Deck,
) {
    report_previous_listened(deck);
    if let Ok(player) = deck.player.as_ref() {
        player.stop();
    }
    deck.playback.borrow_mut().stop();
    ui.global::<Player>().set_is_playing(false);
    ui.global::<Player>().set_playback_text(
        describe_playback(&PlaybackState::Idle).into(),
    );
    push_stopped(ui, deck);
}

/// 停音频不丢操作入口:组内画全局状态,独奏画保留队列,不改变执行状态。
#[cfg(not(target_arch = "wasm32"))]
fn push_stopped(ui: &MainWindow, deck: &Deck) {
    if deck.group.is_member() {
        // 控制条画的是远端那首,本机上一首的歌词不能挂在它下面。
        clear_lyrics(ui, deck);
        deck.group.push_playback(ui);
        return;
    }
    let queue = deck.queue.borrow();
    ui.global::<Player>()
        .set_shuffle_on(queue.is_shuffled());
    ui.global::<Player>().set_loop_mode(
        crate::media::loop_index(queue.loop_mode()),
    );
    let track = queue.current();
    let id = track.map_or("", |track| track.id.as_str());
    if ui.global::<Player>().get_now_id().as_str() != id {
        crate::imagery::cover::clear_playing(ui);
        deck.cover.clear(ui);
        clear_lyrics(ui, deck);
    }
    ui.global::<Player>().set_has_track(track.is_some());
    ui.global::<Player>().set_now_id(id.into());
    reveal_now_playing(ui, deck);
    ui.global::<Player>().set_is_playing(false);
    ui.global::<Player>().set_now_loading(false);
    ui.global::<Player>().set_buffering(false);
    ui.global::<Player>().set_download_percent(-1);
    ui.global::<Viz>().set_now_title(
        track
            .map_or("", |track| track.title.as_str())
            .into(),
    );
    ui.global::<Viz>().set_now_artists(
        track
            .map_or_else(String::new, |track| {
                join_artists(&track.artists)
            })
            .into(),
    );
    crate::progress::push(
        ui,
        0.0,
        track.map_or(0, |track| track.duration_ms),
    );
}

/// 自动续播:每秒看一眼,放空了就推进队列。
///
/// rodio 没有"放完了"的回调,轮询是唯一的办法;判据抽在 [`should_advance`]。
#[cfg(not(target_arch = "wasm32"))]
pub(in crate::music) fn start_auto_advance(
    ui: &MainWindow,
    deck: &Deck,
) {
    let deck = deck.clone();
    let weak = ui.as_weak();
    let timer = slint::Timer::default();
    // 上次报过的那一首。起播上报搭这趟轮询的车,判据见 `play_to_report`。
    let reported: RefCell<Option<(String, String)>> =
        RefCell::new(None);
    let output_fault = OutputFaultBanner::default();
    // 离上次存检查点过了几趟。放着的时候隔一阵存一次,重启后从附近接着。
    let since_checkpoint = std::cell::Cell::new(0u32);

    timer.start(
        slint::TimerMode::Repeated,
        ADVANCE_POLL,
        move || {
            let Some(ui) = weak.upgrade() else { return };
            output_fault.update(&ui, local_output_fault(&deck));
            // 组里只当遥控器(#142):本机不出声,控制条画全局状态。
            if is_silent_member(&deck) {
                deck.group.push_playback(&ui);
                push_media(&ui, &deck);
                crate::music::queuepage::refresh(&ui, &deck);
                return;
            }
            let (drained, position) =
                match deck.player.as_ref() {
                    Ok(player) => {
                        (player.empty(), player.position())
                    }
                    Err(_) => {
                        (true, core::time::Duration::ZERO)
                    }
                };
            // 卡住时这一行是唯一的判据:位置冻住而没放空 = 声卡回调被网络读堵住
            // (见 `audio` 的 PREFETCH_BYTES);位置反复归零 = 这一首被重放了。
            // 两种症状听起来一模一样,数出来才分得开。
            log::debug!(
                "自动续播轮询: 位置 {position:?}, 放空 {drained}"
            );

            let gave_up = deck
                .stream
                .borrow()
                .as_ref()
                .is_some_and(audio::StreamHealth::gave_up);
            let state = deck.playback.borrow().state().clone();

            // 听了多久也搭这趟车:只记正常走过的那一段(见 `ListenClock`)。
            deck.listen_clock
                .set(deck.listen_clock.get().observe(position));
            // 进度搭这趟车,不另起一个定时器:位置已经在上面取过了,
            // 而两个定时器意味着两套"现在放到哪"的说法。
            push_progress(&ui, &deck, &state, position);
            // 组里出声时每秒报一次执行事实(故障、路由),给组里其他设备看。
            deck.group.report(device_report(&deck));
            // 服务端回来了就把没同步上去的那一批补提交(AC-12 的「恢复后
            // 对账」)。搭这趟车而不是另起定时器,理由与上面几样相同;
            // `due_for_resync` 自己管节流,不会每秒打一发。
            resync_local_queue(&ui, &deck);
            // 队列页开着才算账 —— 五千首的模型每秒重建一次,而用户
            // 多数时候根本没在看那一页。
            crate::music::queuepage::refresh(&ui, &deck);
            push_seek_state(&ui, &deck);
            let percent = deck.stream.borrow().as_ref()
                .and_then(audio::StreamHealth::buffering_percent);
            ui.global::<Player>().set_download_percent(
                if matches!(state, PlaybackState::Playing(_) | PlaybackState::Loading(_)) {
                    percent.map_or(-1, |value| value as i32)
                } else {
                    -1
                }
            );
            // 媒体控件搭同一趟车。它自己去重,平帧推出去的是零个字节。
            push_media(&ui, &deck);

            // 起播上报也搭这趟车:个人主页的统计从这条账本查询时聚合
            // (server 的 `play_events`)。报失败只写日志 —— 统计不该打断听歌。
            //
            // 组里一次播放只记一条(#137 ⑤,AC-5.4):统计的是「我听了什么」,
            // 几台一起响还是那一次。组里的起播由服务端记(#142);本机照样过一遍
            // 判据、记住这一首,退出组之后才不会把正在放的这一首再记一次。
            let following = follows_the_group(&deck);
            // 停在暂停上的那一首(重启后恢复的、迁移过来停着的)还没出声:不算起播,
            // 也不记住它 —— 按下播放之后的下一趟才报
            let paused = deck
                .player
                .as_ref()
                .as_ref()
                .is_ok_and(audio::Player::is_paused);
            if !following && !paused {
                let ticks = since_checkpoint.get() + 1;
                since_checkpoint.set(ticks % CHECKPOINT_EVERY);
                if ticks == CHECKPOINT_EVERY
                    && matches!(state, PlaybackState::Playing(_))
                {
                    checkpoint(&deck, deck.queue.borrow().index());
                }
            }
            if !paused
                && let Some((platform, id)) = play_to_report(
                    &state,
                    &mut reported.borrow_mut(),
                )
                && !following
            {
                // 这首多长,报上起播成功后记下来 —— 换歌时用它补记听了多久
                // (#157)。只有 `Playing` 才会走到这里,`track` 必在。
                let duration_ms = match &state {
                    PlaybackState::Playing(track) => {
                        track.duration_ms
                    }
                    _ => 0,
                };
                // 恢复时接过来的那一行已经记过起播:接着往它上累计,不另记一次
                let continued = deck
                    .current_play
                    .borrow_mut()
                    .as_mut()
                    .is_some_and(|play| {
                        core::mem::take(&mut play.continued)
                    });
                let current_play = deck.current_play.clone();
                (!continued).then(|| slint::spawn_local(async move {
                    match api::record_play(&platform, &id)
                        .await
                    {
                        Ok(ack) => {
                            current_play.replace(Some(
                                CurrentPlay {
                                    id: ack.id,
                                    duration_ms,
                                    continued: false,
                                },
                            ));
                        }
                        Err(error) => {
                            log::debug!(
                                "起播上报没成: {error}"
                            );
                        }
                    }
                })
                .expect("event loop must be running"));
            }

            // 断流先判:两个出口在同一刻都可能成立,而断了就不该切歌 ——
            // 网没了下一首同样放不出来,一分钟能把整个队列烧光。
            //
            // 组里不自己换下一首:放完了报给服务端,由它推进、广播;断流了跟随器静音追赶、
            // 取不到就报故障。
            if !following {
                if should_report_loss(&state, drained, gave_up) {
                    report_stream_loss(&ui, &deck);
                } else if should_advance(&state, drained) {
                    advance_auto(&ui, &deck);
                }
            } else if should_advance(&state, drained)
                && finished_the_entry(&deck)
            {
                // 组里真正放完了:报给服务端,最先报的那台推进(#142 AC-9)。
                deck.group.finished(&ui);
            }

            // 备下一首。判据抽在 `should_prefetch`,这里只负责把当下的事实凑齐。
            // 备的是哪一首见 `upcoming`:组里是全局状态预告的那一首(#154)。
            let next = upcoming(&deck);
            ahead::tend(&ui, &deck, next.as_ref());
            let already_have = deck.prefetching.get()
                || next.as_ref().is_some_and(|next| {
                    deck.prefetched
                        .borrow()
                        .as_ref()
                        .is_some_and(|(id, _)| *id == next.id)
                        || deck.prefetch_failed.borrow().as_ref()
                            == Some(&next.id)
                });
            if let Some(next) = next
                && should_prefetch(
                    &state,
                    position,
                    already_have,
                    true,
                )
            {
                start_prefetch(&ui, &deck, next);
            }
        },
    );

    // ponytail: 定时器与进程同寿,leak 掉省一条把 Timer 递回平台入口的通道;
    // 真要按页开关时再把它挂到 Deck 上管理。
    Box::leak(Box::new(timer));
}

/// 放着的时候每隔几趟自动续播轮询(一秒一趟)存一次检查点。
#[cfg(not(target_arch = "wasm32"))]
const CHECKPOINT_EVERY: u32 = 15;

/// 上一段播放累计听了多久,报给服务端(#157),并说明这一段结束了 —— 结束了的播放
/// 不管听了多久都算听过(用户 2026-11-11)。
/// **调用方必须在 `player.stop()` 之前调这个** —— 停完之后 `position()` 读到的是
/// 清零后的状态,最后那不到一秒就记不上。
///
/// 手上没有挂着的事件行(还没报上起播、或已经报过一次)就什么都不做 ——
/// `take()` 保证这一段结束后不会再往它那一行上报:下一段的累计是从零起的。
#[cfg(not(target_arch = "wasm32"))]
pub(in crate::music) fn report_previous_listened(
    deck: &Deck,
) {
    let Some(current) =
        deck.current_play.borrow_mut().take()
    else {
        return;
    };
    send_listened(current, listened_now(deck), true);
}

/// 在放的这一段到此刻累计听了多久,补记给服务端,事件行留在手上:检查点(每 15 秒、
/// 暂停时)都报一次,进程被杀也只丢最后一小段。服务端同一行取大的,每次都判一遍听没
/// 听过。交回这一段的进度,检查点带着它,重启后接着这一行累计。
#[cfg(not(target_arch = "wasm32"))]
pub(in crate::music) fn report_listened_so_far(
    deck: &Deck,
) -> Option<api::PlayProgressDto> {
    let current = (*deck.current_play.borrow())?;
    let listened_ms = listened_now(deck);
    send_listened(current, listened_ms, false);
    Some(api::PlayProgressDto {
        play_event_id: current.id,
        listened_ms,
    })
}

/// 把播放器此刻的位置记进听歌时钟,读出累计听了多少毫秒。
#[cfg(not(target_arch = "wasm32"))]
fn listened_now(deck: &Deck) -> i64 {
    if let Ok(player) = deck.player.as_ref() {
        deck.listen_clock.set(
            deck.listen_clock
                .get()
                .observe(player.position()),
        );
    }
    deck.listen_clock.get().listened_ms()
}

#[cfg(not(target_arch = "wasm32"))]
fn send_listened(
    play: CurrentPlay,
    listened_ms: i64,
    ended: bool,
) {
    slint::spawn_local(async move {
        if let Err(error) = api::report_listened(
            play.id,
            listened_ms,
            play.duration_ms,
            ended,
        )
        .await
        {
            log::debug!("补记听了多久没成: {error}");
        }
    })
    .expect("event loop must be running");
}

/// 进度快档的间隔。权威位置仍由每秒那一趟给,这一档只让进度条走得连续。
#[cfg(not(target_arch = "wasm32"))]
const PROGRESS_TICK: core::time::Duration =
    core::time::Duration::from_millis(250);

/// 进度的快档(#137 ⑥):每 [`PROGRESS_TICK`] 读一次此刻的位置推给进度条。
///
/// 本机读播放器本身(它就是执行端,位置是准的);只当遥控器时按全局状态的锚点推算。没在出声时什么都不做 ——
/// 停着的进度条没有东西可推,也不该为它每秒重绘四次。
#[cfg(not(target_arch = "wasm32"))]
pub(in crate::music) fn start_progress_tick(
    ui: &MainWindow,
    deck: &Deck,
) {
    let deck = deck.clone();
    let weak = ui.as_weak();
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        PROGRESS_TICK,
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let playing =
                ui.global::<Player>().get_is_playing();
            if playing {
                tick_progress(&ui, &deck);
            }
            // 电台的队列快放完了就续一批(#159);放空了也要接着找
            if playing
                || crate::music::radio::stalled(&deck)
            {
                crate::music::radio::top_up(&ui, &deck);
            }
        },
    );
    // ponytail: 与自动续播那趟一样与进程同寿,leak 掉省一条回收通道。
    Box::leak(Box::new(timer));
}

/// 进度快档的一拍。
#[cfg(not(target_arch = "wasm32"))]
pub(in crate::music) fn tick_progress(
    ui: &MainWindow,
    deck: &Deck,
) {
    if is_silent_member(deck) {
        deck.group.push_playback(ui);
        return;
    }
    let state = deck.playback.borrow().state().clone();
    if matches!(state, PlaybackState::Idle) {
        push_stopped(ui, deck);
        return;
    }
    let Ok(player) = deck.player.as_ref() else {
        return;
    };
    if matches!(state, PlaybackState::Playing(_)) {
        push_progress(ui, deck, &state, player.position());
    }
}

/// 把当前进度推给界面。
///
/// Idle保留队列的可操作信息并归零进度;音频执行与展示曲目分别读取。
#[cfg(not(target_arch = "wasm32"))]
pub(in crate::music) fn push_progress(
    ui: &MainWindow,
    deck: &Deck,
    state: &PlaybackState,
    position: core::time::Duration,
) {
    let track = match state {
        PlaybackState::Idle => {
            push_stopped(ui, deck);
            return;
        }
        PlaybackState::Playing(track)
        | PlaybackState::Loading(track) => track,
        _ => {
            ui.global::<Player>().set_has_track(false);
            return;
        }
    };

    ui.global::<Player>().set_has_track(true);
    crate::progress::push(
        ui,
        position.as_secs_f64(),
        track.duration_ms,
    );
}

/// 本机要出声而声卡打不开的原因。
fn local_output_fault(deck: &Deck) -> Option<String> {
    deck.player
        .as_ref()
        .as_ref()
        .ok()
        .and_then(audio::Player::output_fault)
}

/// 出声设备每秒报的执行事实:在放哪一条、有没有故障、走的什么路由、音量多大。
#[cfg(not(target_arch = "wasm32"))]
pub(in crate::music) fn device_report(
    deck: &Deck,
) -> app_core::DeviceReportDto {
    app_core::DeviceReportDto {
        entry_id: deck
            .execution
            .entry_at(deck.queue.borrow().index()),
        fault: deck.alignment.fault().or_else(|| {
            local_output_fault(deck)
                .map(|why| describe_output_fault(&why))
        }),
        route: audio::route()
            .map(crate::sync::group::route_dto),
        volume: deck
            .player
            .as_ref()
            .as_ref()
            .ok()
            .map(audio::Player::volume),
    }
}

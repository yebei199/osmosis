//! 组的全局播放状态:接线(#142)。
//!
//! 每个账号至多一个组,状态只在服务端,落在 `play_groups` 那一行。每一条意图都是同一个
//! 形状:开事务、锁这一行、把放完的先往下推、应用意图、掉线规则、版本加一、写回、
//! 提交,然后经名册把新状态推给账号下每台在线设备。规则本身在 [`timeline`],这里只管
//! 读、锁、写、推。
//!
//! 另外三处也会改状态:设备出册([`device_left`],最后一台出声设备掉线就暂停)、放完
//! 自动续播([`spawn_roller`])、设备入册时推一份当前状态([`greet`])。

pub mod timeline;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use contract::{
    GroupNowDto, GroupPickDto, GroupStateDto, NextEntryDto,
    ServerSignal, TrackDto, TransportOpDto,
};
use sqlx::{PgConnection, PgPool};

use crate::error::AppError;
use crate::store::group as rows;
use crate::store::playlist::TrackRef;
use crate::store::queue::{self, Entry, EntryInput};
use crate::store::{blocks, facets, liked};
use crate::syncplay::clock;
use crate::syncplay::signaling::{AccountId, SharedRoster};
use timeline::{Group, Playlist, Refusal};

/// 组队列归这台「设备」。组里的点歌都发到它名下那一个队列的新版本上,与各台设备自己
/// 独奏时的队列分开 —— 否则某台退出组后独奏发布的新版本,会把组还在放的那一版挤掉。
pub const GROUP_QUEUE_DEVICE: &str = "group";

/// 兜底续播多久看一次。平常是出声设备真正放完时报上来推进([`advance`]),这一拍只接
/// 没人报的那种(都卡住了、报丢了),晚几百毫秒不要紧。
const ROLL_EVERY: Duration = Duration::from_millis(500);

/// 在放的组多久记一次「服务端还活着」(见 `store::group::beat`)。服务端挂掉时暂停的
/// 位置就差在这一拍之内。
const BEAT_EVERY: u32 = 4;

/// 一条意图。
#[derive(Debug, Clone, PartialEq)]
pub enum Intent {
    Play(GroupPickDto),
    Transport(TransportOpDto),
    /// 改在这几台出声;`seed` 是组还没有歌时,发起那台本机正在放的那一份。
    Outputs {
        outputs: Vec<String>,
        seed: Option<contract::GroupSeedDto>,
    },
    Leave,
    /// 往组此刻那一版(`queue`)的队尾续几首,不换在放的那一首(电台续歌,#165)。
    Append {
        queue: (i64, i64),
        tracks: Vec<TrackDto>,
    },
}

/// 挂钟微秒。时间线落库用它:服务端单调钟每次启动从零起,重启后换算不回来。
pub fn wall_now_us() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_micros() as i64)
}

pub async fn apply(
    pool: &PgPool,
    roster: &SharedRoster,
    account: AccountId,
    device: &str,
    intent: Intent,
) -> Result<Option<GroupStateDto>, AppError> {
    let mut tx = pool.begin().await?;
    let mut group = rows::lock(&mut tx, account).await?;
    let at = wall_now_us();
    let mut entries =
        current_entries(&mut tx, account, &mut group)
            .await?;
    let before = started(&group, &entries);
    group.roll(
        &skipping_playlist(&mut tx, account, &entries)
            .await?,
        at,
    );

    match intent {
        Intent::Play(pick) => {
            if !group.includes(device) {
                return Err(refused(Refusal::NotMember));
            }
            let (queue, picked, fresh) = pick_entry(
                &mut tx, account, &group, &entries, pick,
            )
            .await?;
            if let Some(fresh) = fresh {
                entries = fresh;
            }
            let list = skipping_playlist(
                &mut tx, account, &entries,
            )
            .await?;
            group
                .jump(
                    device, queue, &list, picked, at,
                    at as u64,
                )
                .map_err(refused)?;
        }
        Intent::Transport(op) => {
            let list = skipping_playlist(
                &mut tx, account, &entries,
            )
            .await?;
            transport(&mut group, device, &list, op, at)
                .map_err(refused)?;
        }
        Intent::Outputs { outputs, seed } => {
            // 新点的设备不在线就拒;原来就在出声、此刻不在线的直接剔掉(#165):加入是在
            // 组现有的出声设备上追加,离线的旧设备(换了 id 的开发实例、没人用的旧设备)
            // 留在里面会让每一次加入都被拒。
            let outputs: Vec<String> = {
                let online =
                    roster.lock().expect("名册锁中毒");
                let live = |id: &String| {
                    online.device(account, id).is_some()
                };
                if outputs.iter().any(|id| {
                    !live(id) && !group.outputs.contains(id)
                }) {
                    return Err(AppError::Invalid(
                        "有设备不在线",
                    ));
                }
                outputs.into_iter().filter(live).collect()
            };
            group.set_outputs(device, outputs);
            if let (None, Some(seed)) = (&group.now, seed) {
                entries = carry_on(
                    &mut tx, account, device, &mut group,
                    &seed, at,
                )
                .await?;
            }
        }
        Intent::Leave => group.leave(device),
        Intent::Append { queue, tracks } => {
            // 已在队列里的(按平台与 id 认)不再进,与本机队列的续取同一个规矩
            let mut inputs: Vec<EntryInput> = entries
                .iter()
                .map(|entry| input(&track_of(entry)))
                .collect();
            for track in &tracks {
                let fresh = input(track);
                if !inputs.iter().any(|held| {
                    (&held.platform, &held.track_id)
                        == (
                            &fresh.platform,
                            &fresh.track_id,
                        )
                }) {
                    inputs.push(fresh);
                }
            }
            if inputs.len() == entries.len() {
                return Err(AppError::Invalid(
                    "续来的歌都已经在组队列里",
                ));
            }
            let published = queue::publish(
                &mut tx, account, queue.0, queue.1, &inputs,
            )
            .await?;
            group
                .extend(
                    device,
                    queue,
                    (
                        published.queue_id,
                        published.revision,
                    ),
                    &published.entry_ids[entries.len()..],
                )
                .map_err(refused)?;
            entries = queue::lock_whole(
                &mut tx,
                account,
                published.queue_id,
                published.revision,
            )
            .await?;
        }
    }

    {
        let list =
            skipping_playlist(&mut tx, account, &entries)
                .await?;
        let online = roster.lock().expect("名册锁中毒");
        group.pause_if_silent(
            &list,
            |id| online.device(account, id).is_some(),
            at,
        );
    }
    let state = publish(
        pool,
        roster,
        account,
        commit(tx, account, before, group, &entries)
            .await?,
    )
    .await;
    Ok(state)
}

/// 组从发起那台本机正在放的那一份接着放,随机照它的开关。交回那一版的条目。
async fn carry_on(
    tx: &mut queue::Tx<'_>,
    account: AccountId,
    device: &str,
    group: &mut Group,
    seed: &contract::GroupSeedDto,
    at: i64,
) -> Result<Vec<Entry>, AppError> {
    let queue = (seed.queue_id, seed.revision);
    let entries =
        queue::lock_whole(tx, account, queue.0, queue.1)
            .await?;
    let list =
        skipping_playlist(tx, account, &entries).await?;
    group
        .seed(
            queue,
            &list,
            seed.entry_id,
            (seed.position_ms * 1_000, seed.playing),
            at,
            seed.play_event_id,
        )
        .and_then(|()| {
            group.shuffle(
                device,
                &list,
                seed.shuffled,
                at as u64,
            )
        })
        .map_err(refused)?;
    Ok(entries)
}

/// 锁住一个组、准备推进它:这一版的条目、该跳过哪些,与推进之前在放的那一段。
struct Held {
    tx: queue::Tx<'static>,
    group: Group,
    /// 拿到锁的那一刻。
    at: i64,
    entries: Vec<Entry>,
    list: Playlist,
    before: Option<Before>,
}

async fn hold(
    pool: &PgPool,
    account: AccountId,
) -> Result<Held, AppError> {
    let mut tx = pool.begin().await?;
    let mut group = rows::lock(&mut tx, account).await?;
    let at = wall_now_us();
    let (entries, list) =
        current_playlist(&mut tx, account, &mut group)
            .await?;
    let before = started(&group, &entries);
    Ok(Held {
        tx,
        group,
        at,
        entries,
        list,
        before,
    })
}

/// 往前推一个组:先按时间线补上到点该换的歌,再做 `change`(它收到补没补过,交回自己改没改)。
/// 都没动就原样交回;动了就落库并推给各台。
async fn step(
    pool: &PgPool,
    roster: &SharedRoster,
    account: AccountId,
    change: impl FnOnce(
        &mut Held,
        bool,
    ) -> Result<bool, Refusal>,
) -> Result<Option<GroupStateDto>, AppError> {
    let mut held = hold(pool, account).await?;
    let rolled = held.group.roll(&held.list, held.at);
    let changed =
        change(&mut held, rolled).map_err(refused)?;
    let Held {
        tx,
        group,
        entries,
        list,
        before,
        ..
    } = held;
    if !rolled && !changed {
        tx.commit().await?;
        return Ok(dto(&group, &entries, &list));
    }
    let committed =
        commit(tx, account, before, group, &entries)
            .await?;
    Ok(publish(pool, roster, account, committed).await)
}

/// 组此刻那一版的条目([`current_entries`]),连同该跳过哪些([`skipping_playlist`])。
async fn current_playlist(
    tx: &mut queue::Tx<'_>,
    account: AccountId,
    group: &mut Group,
) -> Result<(Vec<Entry>, Playlist), AppError> {
    let entries =
        current_entries(tx, account, group).await?;
    let list =
        skipping_playlist(tx, account, &entries).await?;
    Ok((entries, list))
}

pub async fn advance(
    pool: &PgPool,
    roster: &SharedRoster,
    account: AccountId,
    device: &str,
    entry_id: i64,
    version: i64,
) -> Result<Option<GroupStateDto>, AppError> {
    step(pool, roster, account, |held, rolled| {
        let advanced = held.group.advance(
            device, &held.list, entry_id, version, held.at,
        )?;
        if rolled || advanced {
            tracing::info!(
                account,
                device = %device,
                entry_id,
                "出声设备放完,组推进到下一首"
            );
        }
        Ok(advanced)
    })
    .await
}

/// 各组这一版里报过就绪的出声设备(#154)。
///
/// 只在内存里:起播最多等 [`timeline::START_WAIT_US`],服务端这时重启了也只是等满上限。
/// 版本一变整份作废 —— 每条意图都加版本,别的意图插进来之后各台照新的一版再报一次。
static READY: LazyLock<Mutex<ReadyTable>> =
    LazyLock::new(Mutex::default);

/// 账号 → (哪一版, 这一版报过就绪的出声设备)。
type ReadyTable = HashMap<AccountId, (i64, Vec<String>)>;

/// 记下 `device` 在 `version` 这一版报了就绪,返回这一版报过的全部设备。
fn mark_ready(
    account: AccountId,
    version: i64,
    device: &str,
) -> Vec<String> {
    let mut all = READY.lock().expect("就绪表锁中毒");
    let held = all.entry(account).or_default();
    if held.0 != version {
        *held = (version, Vec::new());
    }
    if !held.1.iter().any(|id| id == device) {
        held.1.push(device.to_owned());
    }
    held.1.clone()
}

pub async fn ready(
    pool: &PgPool,
    roster: &SharedRoster,
    account: AccountId,
    device: &str,
    entry_id: i64,
    version: i64,
) -> Result<Option<GroupStateDto>, AppError> {
    let change = |held: &mut Held, rolled| {
        let ready = mark_ready(account, version, device);
        let online = roster.lock().expect("名册锁中毒");
        let moved = held.group.ready(
            device,
            &ready,
            entry_id,
            version,
            |id| online.device(account, id).is_some(),
            held.at,
        )?;
        // 只是同一首提前开走,不是新起了一首:不再记一次 `play_events`。
        if moved && !rolled {
            held.before =
                started(&held.group, &held.entries);
        }
        if rolled || moved {
            tracing::info!(
                account,
                device = %device,
                entry_id,
                "出声设备都就绪,起播提前"
            );
        }
        Ok(moved)
    };
    step(pool, roster, account, change).await
}

/// 设备出册:它若是出声设备、而组里再没有一台出声设备在线,立刻暂停,位置记在这一刻
/// (掉线规则,用户 2026-09-26)。只当遥控器的设备走了什么都不动。
pub async fn device_left(
    pool: &PgPool,
    roster: &SharedRoster,
    account: AccountId,
    device: &str,
) -> Result<(), AppError> {
    let mut tx = pool.begin().await?;
    let mut group = rows::lock(&mut tx, account).await?;
    let entries =
        current_entries(&mut tx, account, &mut group)
            .await?;
    if !group.outputs.iter().any(|id| id == device) {
        tx.commit().await?;
        return Ok(());
    }
    let at = wall_now_us();
    let list = playlist(&entries);
    let before = started(&group, &entries);
    let rolled = group.roll(&list, at);
    let paused = {
        let online = roster.lock().expect("名册锁中毒");
        group.pause_if_silent(
            &list,
            |id| online.device(account, id).is_some(),
            at,
        )
    };
    if !rolled && !paused {
        tx.commit().await?;
        return Ok(());
    }
    tracing::info!(
        account,
        device = %device,
        paused,
        "出声设备出册,组状态随之更新"
    );
    publish(
        pool,
        roster,
        account,
        commit(tx, account, before, group, &entries)
            .await?,
    )
    .await;
    Ok(())
}

/// 设备入册后推给它一份当前状态 —— 重连不需要任何「续权」,拿到最新状态照着做。
pub async fn greet(
    pool: &PgPool,
    roster: &SharedRoster,
    account: AccountId,
    device: &str,
) -> Result<(), AppError> {
    let state = current(pool, account).await?;
    let online = roster.lock().expect("名册锁中毒");
    if let Some(sink) = online.sink(account, device) {
        let _ = sink.try_send(ServerSignal::GroupState {
            state: state.map(Box::new),
        });
    }
    Ok(())
}

/// 组此刻的样子。已失效的播放引用在同一事务内清空,GET 与入册一致。
pub async fn current(
    pool: &PgPool,
    account: AccountId,
) -> Result<Option<GroupStateDto>, AppError> {
    let mut tx = pool.begin().await?;
    if rows::load(&mut tx, account).await?.is_none() {
        return Ok(None);
    }
    let mut group = rows::lock(&mut tx, account).await?;
    let (entries, list) =
        current_playlist(&mut tx, account, &mut group)
            .await?;
    tx.commit().await?;
    group.roll(&list, wall_now_us());
    Ok(dto(&group, &entries, &list))
}

/// 起一个后台任务:先把服务端挂掉时还在放的组补暂停,之后兜底续播、记心跳。与进程同寿。
pub fn spawn_roller(pool: PgPool, roster: SharedRoster) {
    tokio::spawn(async move {
        if let Err(error) = pause_stranded(&pool).await {
            tracing::warn!(
                ?error,
                "启动时没能暂停上次还在放的组"
            );
        }
        let mut tick = tokio::time::interval(ROLL_EVERY);
        let mut beats = 0u32;
        loop {
            tick.tick().await;
            beats = (beats + 1) % BEAT_EVERY;
            if beats == 0
                && let Err(error) = beat(&pool).await
            {
                tracing::warn!(?error, "组的心跳没记上");
            }
            if let Err(error) =
                roll_due(&pool, &roster).await
            {
                tracing::warn!(
                    ?error,
                    "组的自动续播这一拍失败"
                );
            }
        }
    });
}

async fn beat(pool: &PgPool) -> Result<(), AppError> {
    let mut conn = pool.acquire().await?;
    rows::beat(&mut conn, wall_now_us()).await
}

/// 服务端挂掉时,所有出声设备都在那一刻断开了:照掉线规则 ②,把还在放的组暂停在
/// 最近一次心跳那一刻(没有心跳的就是此刻)。启动时一台设备都还没连上,不必广播。
pub async fn pause_stranded(
    pool: &PgPool,
) -> Result<(), AppError> {
    let stranded = {
        let mut conn = pool.acquire().await?;
        rows::stranded(&mut conn).await?
    };
    let now = wall_now_us();
    for (account, alive) in stranded {
        let at = alive.map_or(now, |alive| alive.min(now));
        pause_stranded_one(pool, account, at).await?;
    }
    Ok(())
}

/// [`pause_stranded`] 的一个组:在放就暂停,位置记在挂钟 `at`。返回有没有改。
pub async fn pause_stranded_one(
    pool: &PgPool,
    account: AccountId,
    at: i64,
) -> Result<bool, AppError> {
    let mut tx = pool.begin().await?;
    let mut group = rows::lock(&mut tx, account).await?;
    let entries =
        current_entries(&mut tx, account, &mut group)
            .await?;
    let before = started(&group, &entries);
    if !group.pause_if_silent(
        &playlist(&entries),
        |_| false,
        at,
    ) {
        tx.commit().await?;
        return Ok(false);
    }
    tracing::info!(
        account,
        at,
        "上次服务端退出时组还在放:暂停在最后一次心跳那一刻"
    );
    // 停在这里不是一段播放的结束(到末尾才算),启动时也没有设备可通知:不补记
    commit(tx, account, before, group, &entries).await?;
    Ok(true)
}

async fn roll_due(
    pool: &PgPool,
    roster: &SharedRoster,
) -> Result<(), AppError> {
    let due = {
        let mut conn = pool.acquire().await?;
        rows::due(&mut conn, wall_now_us()).await?
    };
    for account in due {
        step(pool, roster, account, |_, _| Ok(false))
            .await?;
    }
    Ok(())
}

/// 一次提交的结果:新状态,以及因此结束了的那一段播放(没有就是 `None`)。
struct Committed {
    state: Option<GroupStateDto>,
    ended: Option<Ended>,
}

/// 结束了的一段播放:它的起播事件、听到第几毫秒、这首多长。
struct Ended {
    play_event_id: i64,
    listened_ms: i64,
    duration_ms: i64,
}

/// 版本加一、写回、提交,换成线上的样子。
///
/// 这一版若是新起播的一首(换了条目或重新从头放),顺手记一条起播(`play_events`),
/// 行号挂在 [`timeline::Now::play_event`] 上:组里几台一起响还是那一次,由服务端记,
/// 就不必再挑一台设备来报(#137 ⑤ 的 AC-5.4)。改之前那一段因此结束了的
/// (见 [`timeline::ended`]),交给 [`publish`] 补记它自己那一行;补记一次就摘掉行号,
/// 停在末尾之后再开走不会补第二次。没起过播、或一声没出就被切走的那一段什么都不补。
async fn commit(
    mut tx: sqlx::Transaction<'static, sqlx::Postgres>,
    account: AccountId,
    before: Option<Before>,
    mut group: Group,
    entries: &[Entry],
) -> Result<Committed, AppError> {
    group.version += 1;
    let ended = before.as_ref().and_then(|before| {
        let play_event_id = before.now.play_event?;
        let listened_us = timeline::ended(
            &before.now,
            before.duration_us,
            group.now.as_ref(),
            wall_now_us(),
        )?;
        Some(Ended {
            play_event_id,
            listened_ms: (listened_us / 1_000) as i64,
            duration_ms: (before.duration_us / 1_000)
                as i64,
        })
    });
    if let Some(ended) = &ended
        && let Some(now) = &mut group.now
        && now.play_event == Some(ended.play_event_id)
    {
        now.play_event = None;
    }
    // 还没出声就被切走的(锚点还没到)什么都不补:它既不是听过也不是跳过
    let ended = ended.filter(|ended| ended.listened_ms > 0);
    if let Some(now) = &mut group.now
        && now.playing
        && now.position_us == 0
        && before.as_ref().map(Before::key)
            != Some((now.entry_id, now.anchor_wall_us))
        && let Some(entry) = entries
            .iter()
            .find(|e| e.entry_id == now.entry_id)
    {
        now.play_event = Some(
            crate::store::history::record(
                &mut tx,
                account,
                &TrackRef {
                    platform: entry.platform.clone(),
                    track_id: entry.track_id.clone(),
                },
            )
            .await?,
        );
    }
    let list = skipping_playlist(&mut tx, account, entries)
        .await?;
    let boundary = group.now.as_ref().and_then(|now| {
        list.duration_of(now.entry_id)
            .and_then(|duration| now.deadline(duration))
    });
    rows::save(&mut tx, account, &group, boundary).await?;
    tx.commit().await?;
    Ok(Committed {
        state: dto(&group, entries, &list),
        ended,
    })
}

/// 提交之后:新状态推给各台,结束了的那一段补记听了多久(与独奏走同一个
/// [`crate::heard::settle`],听过了就通知各台)。补记失败只记日志 —— 组的状态已经改成了,
/// 不能因为统计没写上就让这一下意图报错。
async fn publish(
    pool: &PgPool,
    roster: &SharedRoster,
    account: AccountId,
    committed: Committed,
) -> Option<GroupStateDto> {
    broadcast(roster, account, &committed.state);
    if let Some(ended) = committed.ended
        && let Err(error) = crate::heard::settle(
            pool,
            roster,
            account,
            ended.play_event_id,
            ended.listened_ms,
            ended.duration_ms,
            true,
        )
        .await
    {
        tracing::debug!(?error, "组里放完的那一首没补记上");
    }
    committed.state
}

/// 推给账号下每台在线设备。成员与否由收的那一侧看:不在组里的设备也要知道组在放什么
/// (输出设备那一排芯片、「与 X、Y 一起播放」)。
fn broadcast(
    roster: &SharedRoster,
    account: AccountId,
    state: &Option<GroupStateDto>,
) {
    let online = roster.lock().expect("名册锁中毒");
    for sink in online.sinks(account) {
        let _ = sink.try_send(ServerSignal::GroupState {
            state: state.clone().map(Box::new),
        });
    }
}

/// 固定组引用直到事务提交;确认版/条目失效时持久清空,保留成员输出。
async fn current_entries(
    tx: &mut queue::Tx<'_>,
    account: AccountId,
    group: &mut Group,
) -> Result<Vec<Entry>, AppError> {
    let Some(now) = &group.now else {
        return Ok(Vec::new());
    };
    let (queue_id, revision, entry_id) =
        (now.queue_id, now.revision, now.entry_id);
    let entries = match queue::lock_whole(
        tx, account, queue_id, revision,
    )
    .await
    {
        Ok(entries) => entries,
        Err(AppError::NotFound) => {
            let owner: Option<i64> = sqlx::query_scalar("SELECT account_id FROM play_queues WHERE id = $1")
                .bind(queue_id).fetch_optional(&mut **tx).await?;
            if owner.is_some_and(|owner| owner != account) {
                return Err(AppError::NotFound);
            }
            Vec::new()
        }
        Err(err) => return Err(err),
    };
    if entries
        .iter()
        .any(|entry| entry.entry_id == entry_id)
    {
        return Ok(entries);
    }
    group.now = None;
    group.version += 1;
    rows::save(tx, account, group, None).await?;
    tracing::info!(
        account,
        queue_id,
        revision,
        entry_id,
        "清除组的失效播放引用"
    );
    Ok(Vec::new())
}

/// 点的是哪一条:返回(队列, 版本)、条目号,以及换了一版时的新条目。
async fn pick_entry(
    tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
    account: AccountId,
    group: &Group,
    entries: &[Entry],
    pick: GroupPickDto,
) -> Result<((i64, i64), i64, Option<Vec<Entry>>), AppError>
{
    match pick {
        GroupPickDto::Entry {
            queue_id,
            revision,
            entry_id,
        } => {
            let same =
                group.now.as_ref().is_some_and(|now| {
                    (now.queue_id, now.revision)
                        == (queue_id, revision)
                });
            let fresh = if same {
                None
            } else {
                Some(
                    queue::lock_whole(
                        tx, account, queue_id, revision,
                    )
                    .await?,
                )
            };
            Ok(((queue_id, revision), entry_id, fresh))
        }
        GroupPickDto::Tracks { tracks, index } => {
            if index >= tracks.len() {
                return Err(AppError::Invalid(
                    "点的那首不在这一批里",
                ));
            }
            // 同一批不重复发布(#137 ③):组手上这一版就是用户眼前这一批,只换条目。
            if let Some(now) = &group.now
                && same_batch(entries, &tracks)
            {
                return Ok((
                    (now.queue_id, now.revision),
                    entries[index].entry_id,
                    None,
                ));
            }
            let inputs: Vec<EntryInput> =
                tracks.iter().map(input).collect();
            let published = queue::create(
                tx,
                account,
                GROUP_QUEUE_DEVICE,
                &inputs,
            )
            .await?;
            let entry_id = published.entry_ids[index];
            let fresh = queue::lock_whole(
                tx,
                account,
                published.queue_id,
                published.revision,
            )
            .await?;
            Ok((
                (published.queue_id, published.revision),
                entry_id,
                Some(fresh),
            ))
        }
    }
}

fn transport(
    group: &mut Group,
    device: &str,
    list: &Playlist,
    op: TransportOpDto,
    at: i64,
) -> Result<(), Refusal> {
    match op {
        TransportOpDto::Pause => {
            group.pause(device, list, at)
        }
        TransportOpDto::Resume => {
            group.resume(device, list, at)
        }
        TransportOpDto::Next => {
            group.step(device, list, 1, at)
        }
        TransportOpDto::Prev => {
            group.step(device, list, -1, at)
        }
        TransportOpDto::Seek { position_ms } => {
            group.seek(device, position_ms * 1_000, at)
        }
        TransportOpDto::Shuffle { on } => {
            group.shuffle(device, list, on, at as u64)
        }
        TransportOpDto::Loop { mode } => {
            group.set_loop(device, mode)
        }
    }
}

fn refused(refusal: Refusal) -> AppError {
    AppError::Invalid(match refusal {
        Refusal::NotMember => "本机不在组里",
        Refusal::Idle => "组里还没有歌",
        Refusal::NoSuchEntry => "那一首不在组队列里",
        Refusal::Stale => "组里已经换了歌",
    })
}

fn same_batch(
    entries: &[Entry],
    tracks: &[TrackDto],
) -> bool {
    entries.len() == tracks.len()
        && entries.iter().zip(tracks).all(
            |(entry, track)| {
                entry.platform == track.platform
                    && entry.track_id == track.id
            },
        )
}

fn input(track: &TrackDto) -> EntryInput {
    EntryInput {
        artist_identities: track.artist_identities.clone(),
        platform: track.platform.clone(),
        track_id: track.id.clone(),
        title: track.title.clone(),
        alias: track.alias.clone(),
        artists: track.artists.clone(),
        cover: track.cover.clone(),
        duration_ms: track.duration_ms,
    }
}

fn track_of(entry: &Entry) -> TrackDto {
    TrackDto {
        artist_identities: entry.artist_identities.clone(),
        platform: entry.platform.clone(),
        id: entry.track_id.clone(),
        title: entry.title.clone(),
        alias: entry.alias.clone(),
        artists: entry.artists.clone(),
        cover: entry.cover.clone(),
        duration_ms: entry.duration_ms,
        album: None,
        facets: Default::default(),
    }
}

/// 改之前在放的那一段:它的时间线、这首多长。与改完之后比,认出「新起播了一首」
/// 与「这一段结束了」。条目要在改之前认:换了一批之后旧条目就不在 `entries` 里了。
#[derive(Debug, Clone)]
struct Before {
    now: timeline::Now,
    duration_us: u64,
}

impl Before {
    /// 哪一条、锚在哪 —— 认「新起播了一首」的那把钥匙。
    fn key(&self) -> (i64, i64) {
        (self.now.entry_id, self.now.anchor_wall_us)
    }
}

fn started(
    group: &Group,
    entries: &[Entry],
) -> Option<Before> {
    let now = group.now.clone()?;
    let entry = entries
        .iter()
        .find(|entry| entry.entry_id == now.entry_id);
    Some(Before {
        duration_us: entry.map_or(0, |entry| {
            entry.duration_ms.max(0) as u64 * 1_000
        }),
        now,
    })
}

fn playlist(entries: &[Entry]) -> Playlist {
    Playlist {
        entries: entries
            .iter()
            .map(|entry| {
                (
                    entry.entry_id,
                    entry.duration_ms.max(0) as u64 * 1_000,
                    false,
                )
            })
            .collect(),
    }
}

/// 组接下来该放哪一条要跳过账号屏蔽的(#167)与暂无音源的红心(用户 2026-12-27):
/// 屏蔽按 [`crate::store::blocks::hits`] 同一套口径,标签与音源走与列表出口
/// ([`crate::store::facets::fill`])同一份聚合。
async fn skipping_playlist(
    conn: &mut PgConnection,
    account: AccountId,
    entries: &[Entry],
) -> Result<Playlist, AppError> {
    let rules = blocks::list(conn, account).await?;
    let liked = liked::members(conn, account).await?;
    let mut tracks: Vec<TrackDto> =
        entries.iter().map(track_of).collect();
    facets::fill(conn, account, &mut tracks).await?;
    Ok(Playlist {
        entries: entries
            .iter()
            .zip(&tracks)
            .map(|(entry, track)| {
                (
                    entry.entry_id,
                    entry.duration_ms.max(0) as u64 * 1_000,
                    track.facets.no_source
                        || blocks::hits(
                            &rules, &liked, track,
                        ),
                )
            })
            .collect(),
    })
}

/// 换成线上的样子。时刻从挂钟换到服务端单调钟:锚点已经过去的,重新锚在「现在」。
fn dto(
    group: &Group,
    entries: &[Entry],
    list: &Playlist,
) -> Option<GroupStateDto> {
    if group.is_vacant() {
        return None;
    }
    let (wall, mono) =
        (wall_now_us(), clock::now_us() as i64);
    let to_mono =
        |at: i64| (mono + (at - wall)).max(0) as u64;
    let now = group.now.as_ref().and_then(|now| {
        let entry = entries
            .iter()
            .find(|e| e.entry_id == now.entry_id)?;
        let duration = list.duration_of(now.entry_id)?;
        let (anchor_us, position_us) = if now.playing
            && now.anchor_wall_us > wall
        {
            (to_mono(now.anchor_wall_us), now.position_us)
        } else {
            (mono as u64, now.position_at(wall, duration))
        };
        let next = now
            .boundary(duration)
            .zip(now.follower(list))
            .and_then(|(end, id)| {
                let entry = entries
                    .iter()
                    .find(|e| e.entry_id == id)?;
                Some(NextEntryDto {
                    entry_id: id,
                    track: track_of(entry),
                    at_us: to_mono(end),
                })
            });
        Some(GroupNowDto {
            queue_id: now.queue_id,
            revision: now.revision,
            entry_id: now.entry_id,
            track: track_of(entry),
            anchor_us,
            position_us,
            playing: now.playing,
            next,
            at_end: now.at_end(list),
            shuffled: now.shuffled,
            loop_mode: now.loop_mode,
        })
    });
    Some(GroupStateDto {
        version: group.version as u64,
        members: group.members.clone(),
        outputs: group.outputs.clone(),
        clock_epoch: clock::epoch(),
        now,
    })
}

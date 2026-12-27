//! 组的全局播放状态,纯规则(#142)。
//!
//! 时间一律由调用方传进来(挂钟微秒),不读钟、不碰库,所以每条规则都能不睡觉地测
//! (测试在 `super::tests`)。持久化在 `crate::store::group`,接线在 `super`。
//!
//! 时间线只有一种写法:「挂钟 `anchor_wall_us` 这一刻,媒体在 `position_us`」。播放时
//! 锚点可以落在未来 —— 跳转、继续锚在「现在 + [`LEAD_US`]」,新起一首先锚在「现在 +
//! [`START_WAIT_US`]」、出声设备都就绪了再提前(#154),
//! 让状态先到各台出声设备手上,大家在那一刻一起出声。

use std::collections::HashSet;

use contract::{LoopModeDto, SHUFFLE_BY_DEFAULT};

use crate::shuffle;

/// 跳转、继续时,以及出声设备都就绪之后,锚点定在「现在」之后多久(与 #137 ⑤ 的 `app_core::LEAD_US` 同值)。
pub const LEAD_US: i64 = 500_000;

/// 新起一首(点歌、上下首、放完推进)时,锚点先定在「现在」之后多久(#154)。
///
/// 出声设备拿到新状态后要取直链、建连、预取开头,没预加载时要两到四秒。锚点若照旧定在
/// 「现在 + [`LEAD_US`]」,设备好了时时间线已经走出几秒,开头就被跳过去。所以先锚远一点,
/// 在线的出声设备都报了就绪([`Group::ready`])就提前到「那一刻 + [`LEAD_US`]」。这也是
/// 等待的上限:谁卡住、谁掉线,到点照常开播,不永远等。
pub const START_WAIT_US: i64 = 3_000_000;

/// 按元数据时长兜底推进前,放完之后再等多久(#142 AC-9)。
///
/// 下一首本该由出声设备真正放完时报上来([`Group::advance`]);元数据时长与真实媒体长度
/// 常差上一两秒,只按它推进会截掉歌尾或留一段空白。所以服务端只在时长到了、又过了这么久
/// 还没有一台报放完(都卡住了、报丢了)时才自己推进。
pub const ADVANCE_GRACE_US: i64 = 5_000_000;

/// 组里此刻放的是什么。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Now {
    pub queue_id: i64,
    pub revision: i64,
    pub entry_id: i64,
    pub playing: bool,
    /// 挂钟 `anchor_wall_us` 这一刻,媒体在第 `position_us` 微秒。
    pub position_us: u64,
    pub anchor_wall_us: i64,
    pub shuffled: bool,
    pub loop_mode: LoopModeDto,
    /// 随机时的播放次序(条目号)。不随机时是空的,次序就是队列原序。
    pub order: Vec<i64>,
    /// 这一段的起播事件(`play_events` 的行号),结束时补记的就是它。还没起播、或已经
    /// 补记过的是 `None`,结束时不补。
    pub play_event: Option<i64>,
}

/// 组的全局状态。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Group {
    /// 每应用一条意图加一。组散了也不清零 —— 下一个组接着往上数。
    pub version: i64,
    pub members: Vec<String>,
    pub outputs: Vec<String>,
    pub now: Option<Now>,
}

/// 组队列里的一条。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlaylistEntry {
    pub id: i64,
    pub duration_us: u64,
    /// 放到这里要跳过:屏蔽的、暂无音源的。
    pub skipped: bool,
    /// 洗牌权重([`shuffle::weight`])。
    pub weight: f64,
}

/// 组队列那一版,按队列原序。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Playlist {
    pub entries: Vec<PlaylistEntry>,
}

impl Playlist {
    pub fn duration_of(
        &self,
        entry_id: i64,
    ) -> Option<u64> {
        self.entry(entry_id).map(|entry| entry.duration_us)
    }

    fn entry(
        &self,
        entry_id: i64,
    ) -> Option<&PlaylistEntry> {
        self.entries
            .iter()
            .find(|entry| entry.id == entry_id)
    }

    /// 这一条要不要跳过(#167)。不在列表里的当作不跳。
    fn is_skipped(&self, entry_id: i64) -> bool {
        self.entry(entry_id)
            .is_some_and(|entry| entry.skipped)
    }

    fn contains(&self, entry_id: i64) -> bool {
        self.entry(entry_id).is_some()
    }

    fn natural(&self) -> Vec<i64> {
        self.entries.iter().map(|entry| entry.id).collect()
    }
}

/// 意图被拒的原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// 发意图的那台不在组里。
    NotMember,
    /// 组里还没有歌,控制条没什么可控。
    Idle,
    /// 要切到的那一条不在组队列这一版里。
    NoSuchEntry,
    /// 拿着的不是组此刻那一版:期间有人换了歌。
    Stale,
}

impl Now {
    /// 挂钟 `now` 这一刻媒体在哪。锚点之前与暂停时停在锚点那个位置;不超过这一首的长度。
    pub fn position_at(
        &self,
        now: i64,
        duration_us: u64,
    ) -> u64 {
        if !self.playing || now <= self.anchor_wall_us {
            return self.position_us.min(duration_us);
        }
        (self.position_us
            + (now - self.anchor_wall_us) as u64)
            .min(duration_us)
    }

    /// 这一首放完的那一刻(挂钟)。暂停时没有。
    pub fn boundary(
        &self,
        duration_us: u64,
    ) -> Option<i64> {
        self.playing.then(|| {
            self.anchor_wall_us
                + duration_us
                    .saturating_sub(self.position_us)
                    as i64
        })
    }

    /// 兜底推进的那一刻:按元数据放完,再过 [`ADVANCE_GRACE_US`]。暂停时没有。
    pub fn deadline(
        &self,
        duration_us: u64,
    ) -> Option<i64> {
        self.boundary(duration_us)
            .map(|end| end + ADVANCE_GRACE_US)
    }

    /// 从这一刻起,放第 `entry_id` 条的开头。
    fn start(&mut self, entry_id: i64, at: i64) {
        self.entry_id = entry_id;
        self.position_us = 0;
        self.anchor_wall_us = at;
        self.playing = true;
        self.play_event = None;
    }

    /// 播放次序:随机时是记下的那份,否则是队列原序。
    fn sequence(&self, list: &Playlist) -> Vec<i64> {
        if self.shuffled && !self.order.is_empty() {
            self.order.clone()
        } else {
            list.natural()
        }
    }

    fn neighbour(
        &self,
        list: &Playlist,
        step: isize,
    ) -> Option<i64> {
        let sequence = self.sequence(list);
        let at = sequence
            .iter()
            .position(|id| *id == self.entry_id)?
            as isize;
        let len = sequence.len() as isize;
        for offset in 1..=len {
            let next = at + step * offset;
            let index = if (0..len).contains(&next) {
                next
            } else if self.loop_mode == LoopModeDto::All {
                next.rem_euclid(len)
            } else {
                return None;
            };
            let candidate = sequence[index as usize];
            if !list.is_skipped(candidate) {
                return Some(candidate);
            }
        }
        None
    }

    /// 预告的自然放完之后那一条:单曲循环是它自己,其余照次序。随机的列表循环放着这一轮
    /// 最后一首时没有 —— 下一轮的次序回卷时才洗,与 `app_core::Queue::peek_next` 同一条。
    pub fn follower(&self, list: &Playlist) -> Option<i64> {
        if self.loop_mode == LoopModeDto::One {
            return Some(self.entry_id);
        }
        if self.round_over(list) {
            return None;
        }
        self.neighbour(list, 1)
    }

    /// 随机的列表循环放到了这一轮末尾。
    fn round_over(&self, list: &Playlist) -> bool {
        self.shuffled
            && self.loop_mode == LoopModeDto::All
            && self.at_end(list)
    }

    /// 往前走到哪一条(不管单曲循环);这一轮放完了就先重洗开新一轮。
    fn onward(
        &mut self,
        list: &Playlist,
        seed: u64,
    ) -> Option<i64> {
        if !self.round_over(list) {
            return self.neighbour(list, 1);
        }
        let mut order =
            shuffled_after(list, Vec::new(), seed);
        // 第一首要可放;有别的可放时不是刚放完的那首
        let playable = |id: &i64| !list.is_skipped(*id);
        let first = order
            .iter()
            .position(|id| {
                *id != self.entry_id && playable(id)
            })
            .or_else(|| order.iter().position(playable))?;
        order[..=first].rotate_right(1);
        let entry_id = order[0];
        self.order = order;
        Some(entry_id)
    }

    /// 当前条目之后没有可放条目,忽略循环回卷;不在次序中的条目不算末尾。
    pub fn at_end(&self, list: &Playlist) -> bool {
        let sequence = self.sequence(list);
        let Some(at) = sequence
            .iter()
            .position(|id| *id == self.entry_id)
        else {
            return false;
        };
        sequence[at + 1..]
            .iter()
            .all(|id| list.is_skipped(*id))
    }
}

/// `before` 这一段播放(这一首长 `duration_us`)到 `after` 这一版结束了没有;结束了交出它
/// 听到了第几微秒,服务端据此判「听过」(见 `crate::heard`)。
///
/// 结束是:组散了、换了一条、从头重起(单曲循环、「上一首」回到开头),或放到这一首末尾
/// 停下。暂停、跳转、续播、提前开走都还是同一段,不算。听了多久按时间线上的位置算 ——
/// 组里没有逐秒累计,往前拖过去的那一段也算进去。
pub fn ended(
    before: &Now,
    duration_us: u64,
    after: Option<&Now>,
    at: i64,
) -> Option<u64> {
    let over = after.is_none_or(|after| {
        after.entry_id != before.entry_id
            || (after.playing
                && after.position_us == 0
                && after.anchor_wall_us
                    != before.anchor_wall_us)
            || (before.playing
                && !after.playing
                && after.position_us >= duration_us)
    });
    over.then(|| before.position_at(at, duration_us))
}

impl Group {
    pub fn includes(&self, device: &str) -> bool {
        self.members.iter().any(|id| id == device)
    }

    /// 组散了:没有成员。
    pub fn is_vacant(&self) -> bool {
        self.members.is_empty()
    }

    fn member(&self, device: &str) -> Result<(), Refusal> {
        if self.includes(device) {
            Ok(())
        } else {
            Err(Refusal::NotMember)
        }
    }

    fn now_mut(&mut self) -> Result<&mut Now, Refusal> {
        self.now.as_mut().ok_or(Refusal::Idle)
    }

    /// 暂停,位置停在挂钟 `at` 那一刻。
    pub fn pause(
        &mut self,
        device: &str,
        list: &Playlist,
        at: i64,
    ) -> Result<(), Refusal> {
        self.member(device)?;
        let now = self.now_mut()?;
        halt(now, list, at);
        Ok(())
    }

    /// 从停着的位置接着放,锚在 `at` 之后 [`LEAD_US`]。放到队尾停下的,从这一首开头重放。
    pub fn resume(
        &mut self,
        device: &str,
        list: &Playlist,
        at: i64,
    ) -> Result<(), Refusal> {
        self.member(device)?;
        let now = self.now_mut()?;
        if now.playing {
            return Ok(());
        }
        let duration =
            list.duration_of(now.entry_id).unwrap_or(0);
        if now.position_us >= duration {
            now.position_us = 0;
        }
        now.playing = true;
        now.anchor_wall_us = at + LEAD_US;
        Ok(())
    }

    /// 跳到 `position_us`。
    pub fn seek(
        &mut self,
        device: &str,
        position_us: u64,
        at: i64,
    ) -> Result<(), Refusal> {
        self.member(device)?;
        let now = self.now_mut()?;
        now.position_us = position_us;
        now.anchor_wall_us =
            if now.playing { at + LEAD_US } else { at };
        Ok(())
    }

    /// 下一首(`step` = 1)或上一首(-1)。到头又不循环时:下一首不动,上一首回到开头。
    pub fn step(
        &mut self,
        device: &str,
        list: &Playlist,
        step: isize,
        at: i64,
    ) -> Result<(), Refusal> {
        self.member(device)?;
        let now = self.now_mut()?;
        if step < 0
            && !now.playing
            && list.duration_of(now.entry_id)
                == Some(now.position_us)
            && !list.is_skipped(now.entry_id)
        {
            now.start(now.entry_id, at + START_WAIT_US);
            return Ok(());
        }
        let target = if step > 0 {
            now.onward(list, at as u64)
        } else {
            now.neighbour(list, step)
        };
        match target {
            Some(entry_id) => {
                now.start(entry_id, at + START_WAIT_US)
            }
            None if step < 0 => {
                let entry_id = now.entry_id;
                now.start(entry_id, at + START_WAIT_US);
            }
            None => {}
        }
        Ok(())
    }

    /// 切到组队列 `queue` 那一版(`list`)的第 `entry_id` 条,从头放。
    pub fn jump(
        &mut self,
        device: &str,
        queue: (i64, i64),
        list: &Playlist,
        entry_id: i64,
        at: i64,
        seed: u64,
    ) -> Result<(), Refusal> {
        self.member(device)?;
        if !list.contains(entry_id) {
            return Err(Refusal::NoSuchEntry);
        }
        self.place(
            queue,
            list,
            entry_id,
            (0, true),
            at + START_WAIT_US,
            seed,
        );
        Ok(())
    }

    /// 组从发起那台本机正在放的那一份接着放(`position_us`、在不在放),锚在 `at`。
    /// 还是本机起播的那一段,起播事件 `play_event` 跟着过来。
    pub fn seed(
        &mut self,
        queue: (i64, i64),
        list: &Playlist,
        entry_id: i64,
        from: (u64, bool),
        at: i64,
        play_event: Option<i64>,
    ) -> Result<(), Refusal> {
        if !list.contains(entry_id) {
            return Err(Refusal::NoSuchEntry);
        }
        self.place(queue, list, entry_id, from, at, 0);
        if let Some(now) = &mut self.now {
            now.play_event = play_event;
        }
        Ok(())
    }

    /// 摆上一条:沿用手上的随机与循环开关;换了一批就重洗次序。
    fn place(
        &mut self,
        queue: (i64, i64),
        list: &Playlist,
        entry_id: i64,
        (position_us, playing): (u64, bool),
        anchor_wall_us: i64,
        seed: u64,
    ) {
        let (queue_id, revision) = queue;
        let held = self.now.take();
        let (shuffled, loop_mode) = held.as_ref().map_or(
            (SHUFFLE_BY_DEFAULT, LoopModeDto::Off),
            |now| (now.shuffled, now.loop_mode),
        );
        let same_batch = held.as_ref().is_some_and(|now| {
            (now.queue_id, now.revision)
                == (queue_id, revision)
        });
        let order = match held {
            Some(now) if same_batch => now.order,
            _ if shuffled => {
                shuffled_after(list, vec![entry_id], seed)
            }
            _ => Vec::new(),
        };
        self.now = Some(Now {
            queue_id,
            revision,
            entry_id,
            playing,
            position_us,
            anchor_wall_us,
            shuffled,
            loop_mode,
            order,
            play_event: None,
        });
    }

    /// 组队列从 `from` 续成了 `to`,多出 `added` 这几条(电台续歌,#165)。在放的这一条与
    /// 时间线不动;随机时新条目排在次序末尾。
    pub fn extend(
        &mut self,
        device: &str,
        from: (i64, i64),
        to: (i64, i64),
        added: &[i64],
    ) -> Result<(), Refusal> {
        self.member(device)?;
        let now = self.now_mut()?;
        if (now.queue_id, now.revision) != from {
            return Err(Refusal::Stale);
        }
        (now.queue_id, now.revision) = to;
        if now.shuffled {
            now.order.extend_from_slice(added);
        }
        Ok(())
    }

    /// 随机开关。打开时只洗当前这首之后的,已放过的留在原位(与 `app_core::Queue::shuffle`
    /// 同一条),从关到开时「已放过的」按队列原序算;关上回到原序。
    pub fn shuffle(
        &mut self,
        device: &str,
        list: &Playlist,
        on: bool,
        seed: u64,
    ) -> Result<(), Refusal> {
        self.member(device)?;
        let now = self.now_mut()?;
        now.order = if on {
            let mut played = now.sequence(list);
            let through = played
                .iter()
                .position(|id| *id == now.entry_id)
                .map_or(0, |at| at + 1);
            played.truncate(through);
            shuffled_after(list, played, seed)
        } else {
            Vec::new()
        };
        now.shuffled = on;
        Ok(())
    }

    pub fn set_loop(
        &mut self,
        device: &str,
        mode: LoopModeDto,
    ) -> Result<(), Refusal> {
        self.member(device)?;
        self.now_mut()?.loop_mode = mode;
        Ok(())
    }

    /// 改在 `outputs` 这几台出声。发的那台与新的出声设备都成为成员。
    pub fn set_outputs(
        &mut self,
        device: &str,
        outputs: Vec<String>,
    ) {
        let mut outputs = outputs;
        dedup(&mut outputs);
        for id in std::iter::once(device.to_owned())
            .chain(outputs.iter().cloned())
        {
            if !self.includes(&id) {
                self.members.push(id);
            }
        }
        self.outputs = outputs;
    }

    /// 本机退出组。它自己停;其余出声设备照放(掉线规则在 [`Self::pause_if_silent`])。
    pub fn leave(&mut self, device: &str) {
        self.members.retain(|id| id != device);
        self.outputs.retain(|id| id != device);
        if self.members.is_empty() {
            self.outputs.clear();
            self.now = None;
        }
    }

    /// 在放却没有一台出声设备在线:立刻暂停,位置停在 `at`(用户:「设备退出了首先
    /// 自动暂停,不要一直放」)。返回有没有改。
    pub fn pause_if_silent(
        &mut self,
        list: &Playlist,
        online: impl Fn(&str) -> bool,
        at: i64,
    ) -> bool {
        let sounding =
            self.outputs.iter().any(|id| online(id));
        match self.now.as_mut() {
            Some(now) if now.playing && !sounding => {
                halt(now, list, at);
                true
            }
            _ => false,
        }
    }

    /// 出声设备 `device` 报它真正放完了第 `entry_id` 条,手上那一版是 `version`(#142 AC-9)。
    ///
    /// 先到的那一台推进,后到的同一份报告因为版本或条目已经变了而作废 —— `(version, entry_id)`
    /// 就是去重的键。下一首锚在「现在 + [`START_WAIT_US`]」,各台一起开始。不循环又放到队尾就停在
    /// 这一首的末尾。返回有没有改。
    pub fn advance(
        &mut self,
        device: &str,
        list: &Playlist,
        entry_id: i64,
        version: i64,
        at: i64,
    ) -> Result<bool, Refusal> {
        if !self.outputs.iter().any(|id| id == device) {
            return Err(Refusal::NotMember);
        }
        let current = self.version;
        let Some(now) = self.now.as_mut() else {
            return Ok(false);
        };
        if version != current
            || now.entry_id != entry_id
            || !now.playing
        {
            return Ok(false);
        }
        step_on(now, list, at, at as u64);
        Ok(true)
    }

    /// 出声设备 `device` 报它手上第 `entry_id` 条已经备好、随时能出声,手上那一版是
    /// `version`(#154)。`ready` 是这一版里报过就绪的全部设备(含它)。
    ///
    /// 在线的出声设备都在 `ready` 里,而起播还在「`at` + [`LEAD_US`]」之后,就把起播提前到
    /// 那一刻:大家都好了就不必干等到 [`START_WAIT_US`] 的上限。掉线的不等;报的不是此刻
    /// 那一版、那一条,或者已经开走、暂停着,什么都不动。返回有没有改。
    pub fn ready(
        &mut self,
        device: &str,
        ready: &[String],
        entry_id: i64,
        version: i64,
        online: impl Fn(&str) -> bool,
        at: i64,
    ) -> Result<bool, Refusal> {
        if !self.outputs.iter().any(|id| id == device) {
            return Err(Refusal::NotMember);
        }
        let everyone = self
            .outputs
            .iter()
            .filter(|id| online(id))
            .all(|id| ready.contains(id));
        let current = self.version;
        let Some(now) = self.now.as_mut() else {
            return Ok(false);
        };
        let start = at + LEAD_US;
        if version != current
            || now.entry_id != entry_id
            || !now.playing
            || !everyone
            || now.anchor_wall_us <= start
        {
            return Ok(false);
        }
        now.anchor_wall_us = start;
        Ok(true)
    }

    /// 兜底:元数据时长到了、又过了 [`ADVANCE_GRACE_US`] 还没有一台报放完,服务端自己推进,
    /// 下一首锚在「现在 + [`START_WAIT_US`]」。返回有没有改。
    pub fn roll(
        &mut self,
        list: &Playlist,
        at: i64,
    ) -> bool {
        let Some(now) = self.now.as_mut() else {
            return false;
        };
        let duration =
            list.duration_of(now.entry_id).unwrap_or(0);
        match now.deadline(duration) {
            // 种子取到期时刻而不是 `at`:只读的 GET 也走这里、不落库,几次读与随后
            // 续播任务落的那一版要洗出同一个次序
            Some(deadline) if at >= deadline => {
                step_on(now, list, at, deadline as u64);
                true
            }
            _ => false,
        }
    }
}

/// 这一首在 `at` 放完了:换到接下来那一条,[`START_WAIT_US`] 之后开始;没有接下来的就停在
/// 这一首的末尾。`seed` 只在开新一轮时用。
fn step_on(
    now: &mut Now,
    list: &Playlist,
    at: i64,
    seed: u64,
) {
    let start = at + START_WAIT_US;
    let next = if now.loop_mode == LoopModeDto::One {
        Some(now.entry_id)
    } else {
        now.onward(list, seed)
    };
    match next {
        Some(entry_id) => now.start(entry_id, start),
        None => {
            now.playing = false;
            now.position_us =
                list.duration_of(now.entry_id).unwrap_or(0);
            now.anchor_wall_us = start;
        }
    }
}

/// 停下,位置取 `at` 那一刻。
fn halt(now: &mut Now, list: &Playlist, at: i64) {
    let duration =
        list.duration_of(now.entry_id).unwrap_or(u64::MAX);
    now.position_us = now.position_at(at, duration);
    now.anchor_wall_us = at;
    now.playing = false;
}

fn dedup(ids: &mut Vec<String>) {
    let mut seen = Vec::new();
    ids.retain(|id| {
        if seen.contains(id) {
            false
        } else {
            seen.push(id.clone());
            true
        }
    });
}

/// 一份随机次序:`head` 原样在前,其余按权重洗在后面([`shuffle::order`])。
fn shuffled_after(
    list: &Playlist,
    mut head: Vec<i64>,
    seed: u64,
) -> Vec<i64> {
    let held: HashSet<i64> = head.iter().copied().collect();
    let rest: Vec<&PlaylistEntry> = list
        .entries
        .iter()
        .filter(|entry| !held.contains(&entry.id))
        .collect();
    let weights: Vec<f64> =
        rest.iter().map(|entry| entry.weight).collect();
    head.extend(
        shuffle::order(&weights, seed)
            .into_iter()
            .map(|index| rest[index].id),
    );
    head
}

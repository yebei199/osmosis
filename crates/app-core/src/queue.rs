//! 播放队列:当前那一批歌与其中的位置(见 `CONTEXT.md`「队列」)。
//!
//! 批就是音乐页最近一次装进列表的东西,换一批就整个换队列。
//! 随机是对整批洗一次牌,一轮内不重复。循环关着时放完即停,不自作主张
//! 再来一轮;列表循环在队尾回卷(随机开着就重洗一轮),单曲循环只管
//! 播完时的自动推进,手动「下一首」照样前进。
//!
//! 这里洗的是等概率;偏向喜欢的次序由服务端排,经 [`Queue::unplayed`] 问、
//! [`Queue::arrange`] 收(`docs/adr/0051`)。
//!
//! 洗牌的随机种子由调用方传入:本 crate 要能编到 wasm 且保持确定性可测,
//! 不引 `rand` —— `ui` 那侧用 `RandomState` 造种子,一行的事。

use std::collections::VecDeque;

use contract::TrackDto;

/// 循环模式。三态与 MPRIS 的 `LoopStatus`(None/Playlist/Track)
/// 及安卓 `REPEAT_MODE` 一一对应,上报时无损。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LoopMode {
    /// 放完即停,队列的原始语义。
    #[default]
    Off,
    /// 列表循环:队尾回卷再来一轮。
    All,
    /// 单曲循环:只管自动推进,手动「下一首」照样前进。
    One,
}

/// 还没放的那一段,与取它那一刻的洗牌号:问服务端要次序时记下,答回来时原样交回。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unplayed {
    deal: u64,
    /// 这一段的曲目下标(指向 [`Queue::tracks`]),按此刻的播放次序。
    pub indices: Vec<usize>,
}

/// 当前播放队列。
///
/// `order` 是"播放次序":顺序模式下是恒等排列,随机模式下是洗过的排列。
/// 曲目本身永远按批的原始顺序存在 `tracks` 里 —— 关随机要能回到原序,
/// 原序就不能在洗牌时被破坏。
#[derive(Debug, Default)]
pub struct Queue {
    tracks: Vec<TrackDto>,
    /// 播放次序,存 `tracks` 的下标。
    order: Vec<usize>,
    /// 在 `order` 里的位置。`order` 非空时恒有效。
    cursor: usize,
    /// 手动回退走实际经过的曲目，包括自动续播跨过若干项的情况。
    previous: VecDeque<usize>,
    /// 已经放完，游标仍留在队尾供电台追加。回退先重放最后出声的那首。
    exhausted: bool,
    /// 随机开着没有。与循环一样是用户意图:换批([`Self::replace`])保留它。
    ///
    /// 真相住在这儿而不是界面上:接进系统媒体控件之后,拨开关的人可能在锁屏、
    /// 在桌面外壳、也可能在 app 自己的控制条上,而它们都只是这一位的投影。
    /// 存两份的话,总有一份会先变。
    shuffled: bool,
    /// 循环模式。换批([`Self::replace`])保留它,跟人不跟批。
    loop_mode: LoopMode,
    /// 列表循环回卷过几次。
    ///
    /// 随机开着时**每一轮重新洗**,所以「第几轮」与那一轮的排列要一起看:
    /// 只报排列的话,服务端分不清「又洗了一次」与「还没动」
    /// (`docs/adr/0031` 六)。换批清零 —— 它是这一批的属性。
    round: u64,
    /// 换过几次批。只增不减,看的人拿它判断「还是不是那一批」,不必把整批
    /// 比一遍(队列页每秒一趟,#137 ⑥)。
    batch: u64,
    /// 洗牌号:播放次序被整个重排一次就加一。对不上说明问出去的那一段已经过时。
    deal: u64,
}

impl Queue {
    /// 以一批歌建队列,从第 `start` 首开始放。
    ///
    /// `start` 越界时压到最后一首:它来自界面上的一次点击,越界只可能是
    /// 列表刚被替换的竞态,放最后一首总比 panic 强。
    pub fn new(
        tracks: Vec<TrackDto>,
        start: usize,
    ) -> Self {
        let order: Vec<usize> = (0..tracks.len()).collect();
        let cursor =
            start.min(tracks.len().saturating_sub(1));
        Self {
            tracks,
            order,
            cursor,
            previous: VecDeque::new(),
            exhausted: false,
            shuffled: false,
            loop_mode: LoopMode::Off,
            round: 0,
            batch: 0,
            deal: 0,
        }
    }

    /// 换一批:整个队列被替换,旧批与旧次序消失。随机与循环跟人不跟批,都保留;
    /// 随机开着就当场洗第 `start` 首之后的那些,`seed` 只在这时用到。
    pub fn replace(
        &mut self,
        tracks: Vec<TrackDto>,
        start: usize,
        seed: u64,
    ) {
        let shuffled = self.shuffled;
        let loop_mode = self.loop_mode;
        let batch = self.batch + 1;
        let deal = self.deal + 1;
        *self = Self::new(tracks, start);
        self.loop_mode = loop_mode;
        self.batch = batch;
        self.deal = deal;
        if shuffled {
            // 从头洗整批:点中的那首在前,批里排在它前面的也还没放过。
            self.order.swap(0, self.cursor);
            self.cursor = 0;
            self.shuffle(seed);
        }
    }

    /// 这是第几批。每次 [`Self::replace`] 加一;洗牌、跳转、推进都不动它。
    pub fn batch(&self) -> u64 {
        self.batch
    }

    /// 正在放的那首。空批时是 `None`。
    pub fn current(&self) -> Option<&TrackDto> {
        self.tracks.get(*self.order.get(self.cursor)?)
    }

    /// 这一批歌,按**原始顺序**。
    ///
    /// 遥控时被控端要把整个队列报给遥控器(`docs/adr/0030`),而报的是这一份
    /// 而不是界面上那个列表 —— 用户可以一边听着队列一边翻别的歌单,
    /// 两者那时根本不是一回事。
    pub fn tracks(&self) -> &[TrackDto] {
        &self.tracks
    }

    /// 真正移除命中条目，保留其余条目的播放次序和当前曲位置。
    pub fn retain(
        &mut self,
        mut keep: impl FnMut(&TrackDto) -> bool,
    ) -> bool {
        let old_index = self.index();
        let mut indices = vec![None; self.tracks.len()];
        let mut kept = Vec::new();
        for (index, track) in self.tracks.iter().enumerate()
        {
            if keep(track) {
                indices[index] = Some(kept.len());
                kept.push(track.clone());
            }
        }
        if kept.len() == self.tracks.len() {
            return false;
        }
        let current =
            indices.get(old_index).copied().flatten();
        let next_cursor = self.order
            [..self.cursor.min(self.order.len())]
            .iter()
            .filter(|index| indices[**index].is_some())
            .count();
        self.order = self
            .order
            .iter()
            .filter_map(|index| indices[*index])
            .collect();
        self.cursor = current
            .and_then(|index| {
                self.order
                    .iter()
                    .position(|item| *item == index)
            })
            .unwrap_or_else(|| {
                next_cursor
                    .min(self.order.len().saturating_sub(1))
            });
        self.previous = self
            .previous
            .iter()
            .filter_map(|i| indices[*i])
            .collect();
        self.tracks = kept;
        self.deal += 1;
        true
    }

    /// 正在放的那首在 [`Self::tracks`] 里的下标。空批时是 0。
    ///
    /// 不是 `cursor`:那是在**播放次序**里的位置,随机开着时与原始顺序对不上。
    pub fn index(&self) -> usize {
        self.order.get(self.cursor).copied().unwrap_or(0)
    }

    /// 手动「下一首」。循环关着或单曲循环时**放完即停**:队尾之后是
    /// `None`,位置不动;列表循环时队尾回卷再来一轮,`seed` 供回卷重洗
    /// (没开随机就用不上)。
    ///
    /// 名字就叫 `next`:它是控制条上那个「下一首」,领域词优先。
    /// 不实现 `Iterator` —— 队列可以 `previous` 回头,迭代器语义反而是误导。
    /// (曾有一个压 `should_implement_trait` 的 `#[expect]`;clippy 1.97 起
    /// 带参数的 `next` 不再触发那条 lint,expect 落空反而变成错误,遂删。)
    pub fn next(&mut self, seed: u64) -> Option<&TrackDto> {
        self.next_skipping(seed, |_| false)
    }

    fn step_next(
        &mut self,
        seed: u64,
    ) -> Option<&TrackDto> {
        if self.cursor + 1 >= self.order.len() {
            if self.loop_mode != LoopMode::All
                || self.order.is_empty()
            {
                return None;
            }
            self.rewind(seed);
            return self.current();
        }
        self.cursor += 1;
        self.current()
    }

    /// 播完一首时的自动推进。与手动 [`Self::next`] 只差一处:
    /// 单曲循环时留在本曲重放,手动则照样前进。
    pub fn advance_auto(
        &mut self,
        seed: u64,
    ) -> Option<&TrackDto> {
        self.advance_auto_skipping(seed, |_| false)
    }

    fn step_auto(
        &mut self,
        seed: u64,
    ) -> Option<&TrackDto> {
        if self.loop_mode == LoopMode::One {
            return self.current();
        }
        self.step_next(seed)
    }

    /// 手动「下一首」,跳过 `skip` 认出的那些(#161):屏蔽规则可能是这批歌
    /// 装进队列之后才建的,只能在前进这一刻再认一次。
    pub fn next_skipping(
        &mut self,
        seed: u64,
        skip: impl Fn(&TrackDto) -> bool,
    ) -> Option<&TrackDto> {
        self.skipping(seed, skip, Self::step_next)
    }

    /// 自动推进,跳过 `skip` 认出的那些。单曲循环时正放着的这首被屏蔽了,
    /// 不再重放它,照手动「下一首」往下走。
    pub fn advance_auto_skipping(
        &mut self,
        seed: u64,
        skip: impl Fn(&TrackDto) -> bool,
    ) -> Option<&TrackDto> {
        self.skipping(seed, skip, Self::step_auto)
    }

    /// 先走 `first` 一步,落在被跳过的歌上就改走「下一首」接着找。最多试一整批:
    /// 列表循环下整批都被屏蔽时,再找下去就是死循环,那等于放完了。
    fn skipping(
        &mut self,
        seed: u64,
        skip: impl Fn(&TrackDto) -> bool,
        first: fn(&mut Self, u64) -> Option<&TrackDto>,
    ) -> Option<&TrackDto> {
        let origin = (!self.exhausted
            && self.current().is_some())
        .then(|| self.index());
        let round = self.round;
        let mut step = first;
        let mut found = false;
        for _ in 0..=self.tracks.len() {
            let Some(track) = step(self, seed) else {
                break;
            };
            if !skip(track) {
                found = true;
                break;
            }
            step = Self::step_next;
        }
        if found
            && self.shuffled
            && self.round != round
            && let Some(last) = origin
        {
            self.lead_with_another(last, seed, &skip);
        }
        if let Some(index) = origin
            && (!found || index != self.index())
        {
            if self.previous.len() >= self.tracks.len() {
                self.previous.pop_front();
            }
            self.previous.push_back(index);
        }
        self.exhausted = !found;
        if found { self.current() } else { None }
    }

    /// 回卷:列表循环在队尾之后开新一轮。
    ///
    /// 随机开着就重洗**整批** —— 每一轮都是新排列,「随机」不退化成
    /// 固定的循环序。新一轮里整批都算未放过,所以不走 [`Self::shuffle`]
    /// 的"只洗未放段"。
    fn rewind(&mut self, seed: u64) {
        self.cursor = 0;
        self.round += 1;
        if !self.shuffled {
            return;
        }
        self.deal += 1;
        self.order = (0..self.tracks.len()).collect();
        let mut state = seed;
        scramble(&mut self.order, &mut state);
    }

    /// 新一轮落在刚放完的那首上时,与后面一首放得出来的别的歌对调;没有就照放。
    /// 要在跳过屏蔽之后判:落到哪一首由跳过的结果定。
    fn lead_with_another(
        &mut self,
        last: usize,
        seed: u64,
        skip: &impl Fn(&TrackDto) -> bool,
    ) {
        let last = &self.tracks[last];
        let repeats =
            |track: &TrackDto| same_song(track, last);
        if !self.current().is_some_and(repeats) {
            return;
        }
        let others: Vec<usize> = (self.cursor + 1
            ..self.order.len())
            .filter(|slot| {
                let track = &self.tracks[self.order[*slot]];
                !skip(track) && !repeats(track)
            })
            .collect();
        if others.is_empty() {
            return;
        }
        // 种子取反:别和重洗用同一串数
        let mut state = !seed;
        let pick = others[(splitmix(&mut state) as usize)
            % others.len()];
        self.order.swap(self.cursor, pick);
    }

    /// 循环模式。真相住在这儿,界面与系统媒体控件都只是投影。
    pub fn loop_mode(&self) -> LoopMode {
        self.loop_mode
    }

    /// 设循环模式。
    pub fn set_loop_mode(&mut self, mode: LoopMode) {
        self.loop_mode = mode;
    }

    /// 下一首是谁,但**不推进**队列。
    ///
    /// 预取要用:备下一首的时候当前这首还在放,游标一动 `current()` 就跟着变,
    /// 界面和播放器都会以为已经换歌了。判据与 [`Self::advance_auto`] 一致:
    /// 单曲循环预取的就是本曲;队尾之后循环关着是 `None`;列表循环+未随机
    /// 是批序第一首;列表循环+随机也是 `None` —— 下一轮的次序回卷时才洗
    /// 出来,预取不假装知道。
    pub fn peek_next(&self) -> Option<&TrackDto> {
        self.peek_next_skipping(|_| false)
    }

    /// 同 [`Self::peek_next`],跳过 `skip` 认出的那些 —— 与
    /// [`Self::advance_auto_skipping`] 会落到的是同一首。
    pub fn peek_next_skipping(
        &self,
        skip: impl Fn(&TrackDto) -> bool,
    ) -> Option<&TrackDto> {
        let stay = (self.loop_mode == LoopMode::One)
            .then_some(self.cursor);
        let wraps = self.loop_mode == LoopMode::All
            && !self.shuffled;
        let again =
            if wraps { self.order.len() } else { 0 };
        stay.into_iter()
            .chain(self.cursor + 1..self.order.len())
            .chain(0..again)
            .filter_map(|slot| {
                self.tracks.get(*self.order.get(slot)?)
            })
            .find(|track| !skip(track))
    }

    /// 手动「上一首」,与组里服务端那份同一条规则(`server::syncplay::group::timeline`
    /// 的 `step`,两边各写一份,服务端有对拍测试钉住):
    ///
    /// - 先退到刚才实际放过的那首；刚建批、没有经过的记录时按队列次序退。
    ///   往回跳过屏蔽，列表循环在队首回卷到队尾；
    /// - 往回再没有可放的(队首、其余都被跳过):回到这一首开头。
    ///
    /// 交出的是接下来该从头放的那首 —— 回到开头时就是当前这首。空批是 `None`。
    pub fn back(
        &mut self,
        skip: impl Fn(&TrackDto) -> bool,
    ) -> Option<&TrackDto> {
        let len = self.order.len();
        self.exhausted = false;
        while let Some(index) = self.previous.pop_back() {
            if !skip(&self.tracks[index]) {
                self.cursor = self
                    .order
                    .iter()
                    .position(|slot| *slot == index)?;
                return self.current();
            }
        }
        for offset in 1..=len {
            let Some(at) = self
                .cursor
                .checked_sub(offset)
                .or_else(|| {
                    (self.loop_mode == LoopMode::All)
                        .then(|| self.cursor + len - offset)
                })
            else {
                break;
            };
            if !skip(&self.tracks[self.order[at]]) {
                self.cursor = at;
                break;
            }
        }
        self.current()
    }

    /// 开随机:洗**未放过**的那一段。
    ///
    /// 已放过的(含当前这首)留在原位 —— 这同时保证了两件事:
    /// 当前曲目不被打断,已放过的这一轮不再出现。
    pub fn shuffle(&mut self, seed: u64) {
        // 先立标志再看洗不洗得动:一首歌的批洗起来是空操作,而"用户开着随机"
        // 是另一回事。报成关的,界面上的开关会自己弹回去。
        self.shuffled = true;
        self.deal += 1;
        if self.order.len() < 2 {
            return;
        }
        let mut state = seed;
        scramble(
            &mut self.order[self.cursor + 1..],
            &mut state,
        );
    }

    /// 关随机:回到批的原始顺序,从当前曲目所在处继续。
    pub fn unshuffle(&mut self) {
        self.shuffled = false;
        self.deal += 1;
        let Some(&current) = self.order.get(self.cursor)
        else {
            return;
        };
        self.order = (0..self.tracks.len()).collect();
        self.cursor = current;
    }

    /// 还没放的那一段(当前这首之后),问服务端要次序用。
    pub fn unplayed(&self) -> Unplayed {
        Unplayed {
            deal: self.deal,
            indices: self
                .order
                .get(self.cursor + 1..)
                .unwrap_or_default()
                .to_vec(),
        }
    }

    /// 收下服务端排好的次序,`answer` 是 `asked.indices` 下标的一个排列。问出去之后
    /// 重排过、或 `answer` 不是排列,就不动、返回 `false`。
    ///
    /// 问的这段时间里队列可能走过、跳过:只重排此刻还在当前这首之后、又问过的那些
    /// 位置,已经放过的不拉回来;没问过的(电台续上的、回退让出来的)留在原位。
    pub fn arrange(
        &mut self,
        asked: &Unplayed,
        answer: &[u32],
    ) -> bool {
        if asked.deal != self.deal {
            return false;
        }
        let Some(picked) =
            permutation_of(answer, asked.indices.len())
        else {
            return false;
        };
        let len = self.tracks.len();
        let from = (self.cursor + 1).min(self.order.len());
        let ahead = &mut self.order[from..];
        let mut still = vec![false; len];
        for &index in ahead.iter() {
            still[index] = true;
        }
        let sorted: Vec<usize> = picked
            .into_iter()
            .map(|at| asked.indices[at])
            .filter(|&index| still[index])
            .collect();
        let mut wanted = vec![false; len];
        for &index in &sorted {
            wanted[index] = true;
        }
        let slots =
            ahead.iter_mut().filter(|slot| wanted[**slot]);
        for (slot, index) in slots.zip(sorted) {
            *slot = index;
        }
        true
    }

    /// 随机开着没有。界面上那个开关与系统媒体控件上的都读它。
    pub fn is_shuffled(&self) -> bool {
        self.shuffled
    }

    /// 跳到批里的第 `index` 首,**不动排列**。
    ///
    /// 与 [`Self::replace`] 的区别正是这一句:`replace` 会重建整批、
    /// 随机开着就重洗,于是从队列页点一行会顺带换掉播放次序 —— 用户点的是
    /// 「放这一首」,不是「重洗一次」。
    ///
    /// 找的是这一首在 `order` 里的位置,所以随机开着时也对得上。
    /// 越界或不在排列里就什么都不做并返回 `None`。
    pub fn jump_to(
        &mut self,
        index: usize,
    ) -> Option<&TrackDto> {
        let at = self
            .order
            .iter()
            .position(|slot| *slot == index)?;
        self.previous.clear();
        self.cursor = at;
        self.exhausted = false;
        self.current()
    }

    /// 照别处给的播放次序接着放:主端交接时，新主端照上一任洗好的那一份往下放，不按自己的
    /// 另起一套(#137 ⑤,次序随共同计划下发)。
    ///
    /// `order` 必须是 [`Self::tracks`] 下标的一个排列，不是就什么都不动、返回 `false`。
    /// 当前这一首在新次序里的位置成为游标 —— 正在放的不被打断。
    pub fn restore_order(
        &mut self,
        order: Vec<usize>,
        shuffled: bool,
    ) -> bool {
        if !is_permutation(&order, self.tracks.len()) {
            return false;
        }
        let current = self.order.get(self.cursor).copied();
        self.order = order;
        self.cursor = current
            .and_then(|current| {
                self.order
                    .iter()
                    .position(|&index| index == current)
            })
            .unwrap_or(0);
        self.shuffled = shuffled;
        self.deal += 1;
        true
    }

    /// 播放次序:存的是 [`Self::tracks`] 的下标。
    ///
    /// 只读出去,不让改 —— 它是这个类型自己算出来的东西,外面拿它去**报告**
    /// (`docs/adr/0031` 六:显式保存排列,不让两端凭 seed 猜),不是去改。
    pub fn order(&self) -> &[usize] {
        &self.order
    }

    /// 往队尾续一批(电台续取,#159):**不换批**,当前这首与已排的次序都不动。
    ///
    /// 已在队列里的(按平台与 id 认)不再进,返回真正续上了几首。随机开着时
    /// 新来的照到达顺序排在最后 —— 它们本来就是平台刚推的,没有可洗的先后。
    pub fn append(
        &mut self,
        tracks: Vec<TrackDto>,
    ) -> usize {
        let before = self.tracks.len();
        for track in tracks {
            let known = self
                .tracks
                .iter()
                .any(|held| same_song(held, &track));
            if !known {
                self.order.push(self.tracks.len());
                self.tracks.push(track);
            }
        }
        self.tracks.len() - before
    }

    /// 当前这首之后还排着几首。空批是 0。
    pub fn remaining(&self) -> usize {
        self.order.len().saturating_sub(self.cursor + 1)
    }

    /// 列表循环回卷过几次。见 [`Self::round`] 的说明。
    pub const fn round(&self) -> u64 {
        self.round
    }
}

/// 同一首歌:按平台与 id 认。
fn same_song(a: &TrackDto, b: &TrackDto) -> bool {
    a.platform == b.platform && a.id == b.id
}

/// `order` 是不是 `0..len` 的一个排列。
fn is_permutation(order: &[usize], len: usize) -> bool {
    let mut seen = vec![false; len];
    order.len() == len
        && order.iter().all(|&index| {
            index < len
                && !std::mem::replace(
                    &mut seen[index],
                    true,
                )
        })
}

/// 把服务端给的次序读成 `0..len` 的排列;不是排列(老服务端、坏数据)就是 `None`。
pub fn permutation_of(
    answer: &[u32],
    len: usize,
) -> Option<Vec<usize>> {
    let order: Vec<usize> =
        answer.iter().map(|&at| at as usize).collect();
    is_permutation(&order, len).then_some(order)
}

/// Fisher-Yates + splitmix64。手写而不引 `rand`:本 crate 要编到 wasm,
/// 而这里要的只是"一个由 seed 完全决定的排列",两个函数就够。
fn scramble(slots: &mut [usize], state: &mut u64) {
    for i in (1..slots.len()).rev() {
        let j = (splitmix(state) as usize) % (i + 1);
        slots.swap(i, j);
    }
}

/// splitmix64:够小、够散、完全确定。不是密码学随机,洗歌单也不需要是。
fn splitmix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[cfg(test)]
mod tests;

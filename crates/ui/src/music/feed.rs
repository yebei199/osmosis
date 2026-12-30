//! 封面、网点浓度与歌词的推送口:各自记住上一次给过什么,只在真的变了时才推。

use super::*;

/// 渲染循环从音乐这一侧取的几样。
pub(crate) struct Feeds {
    pub(crate) audio: crate::viz::Source,
    pub(crate) lyrics: LyricFeed,
    pub(crate) cover: CoverFeed,
    pub(crate) ink: InkFeed,
    pub(crate) rhythm: RhythmFeed,
    pub(crate) debut: Debut,
}

/// 换了一份歌词时交给界面的全部内容。
pub(crate) struct LyricSheet {
    pub(crate) generation: u64,
    pub(crate) rows: Vec<crate::LyricRow>,
    /// 有没有哪一行带译文。
    pub(crate) translated: bool,
    /// 这首的歌词还没取回来:眼下没有行,不等于这首没有歌词。
    pub(crate) pending: bool,
}

/// 交给化字的是哪一份歌词:行表的代际,与带不带译文。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct VerseEdition {
    generation: u64,
    glossed: bool,
}

/// 正在放的封面的取用口:播放页每帧问它「这一帧封面该怎么办」。
///
/// 播放页有两样要它:3D 场景与流动背景。取的只有渲染循环一处,取出来再分给两边。
///
/// 只在换歌那一帧交出动作,取走即回到"没消息" —— 一张封面是兆级的字节,
/// 每帧搬一次过 seam 纯属白耗。
///
/// 三态而不是"有没有新图":换歌与拿到新图之间隔着几百毫秒的网络,而封面
/// 常常根本拿不到(CDN 会过期)。只有"有没有新图"的话,这两种情况长得一样,
/// 场景就会一直挂着上一首(见 `crate::viz::CoverUpdate`)。
#[derive(Clone, Default)]
pub(crate) struct CoverFeed {
    pending: Rc<RefCell<crate::viz::CoverUpdate>>,
    /// 摆着的那张封面从哪来,与它是第几张。换歌之后、新的到之前没有地址。
    origin: Rc<RefCell<(u64, Option<String>)>>,
}

impl CoverFeed {
    /// 接下来 [`Self::replace`] 的那张封面的地址。远近图按它去取。
    pub(crate) fn came_from(&self, url: &str) {
        let mut origin = self.origin.borrow_mut();
        origin.0 += 1;
        origin.1 = Some(url.to_owned());
    }

    /// 摆着的是第几张、从哪个地址来。没有封面、或不知道从哪来是 `None`。
    pub(crate) fn origin(&self) -> Option<(u64, String)> {
        let origin = self.origin.borrow();
        Some((origin.0, origin.1.clone()?))
    }

    /// 有没有动作在等人取。渲染循环据此决定定格时也要画一帧播放页。
    pub(crate) fn pending(&self) -> bool {
        !matches!(
            *self.pending.borrow(),
            crate::viz::CoverUpdate::Unchanged
        )
    }

    /// 取走这一帧的动作,取完回到 [`crate::viz::CoverUpdate::Unchanged`]。
    pub(crate) fn take(&self) -> crate::viz::CoverUpdate {
        core::mem::take(&mut *self.pending.borrow_mut())
    }

    /// 换歌了:先让场景撤下旧图,别挂着上一首的图等新图。
    ///
    /// 排上队就经 pace 放行一小段(#153):渲染循环可能正定格着,没人叫醒的话
    /// 这个动作要等到下一次触摸才被取走。
    pub(crate) fn clear(&self, ui: &MainWindow) {
        self.origin.borrow_mut().1 = None;
        *self.pending.borrow_mut() =
            crate::viz::CoverUpdate::Clear;
        crate::runtime::pace::settle(ui);
    }

    /// 新封面解出来了:排上队等下一帧取走。上一个动作还没被取走就直接顶掉 ——
    /// 场景只显示当前这一首,过期的封面排队也没人要。
    pub(crate) fn replace(
        &self,
        ui: &MainWindow,
        pixels: std::sync::Arc<crate::viz::CoverPixels>,
    ) {
        *self.pending.borrow_mut() =
            crate::viz::CoverUpdate::Show(pixels);
        crate::runtime::pace::settle(ui);
    }
}

/// 海报网点浓度的取用口,规矩同 [`CoverFeed`]:换了要印的图才有一份,取走即回到「没消息」。
///
/// 两态就够:没有图可印是一份空的浓度,与「没有消息」本来就分得开。
#[derive(Clone, Default)]
pub(crate) struct InkFeed {
    pending: Rc<RefCell<Option<Vec<u8>>>>,
}

impl InkFeed {
    pub(crate) fn pending(&self) -> bool {
        self.pending.borrow().is_some()
    }

    pub(crate) fn take(&self) -> Option<Vec<u8>> {
        self.pending.borrow_mut().take()
    }

    /// 海报换了要印的图。没被取走的上一份直接顶掉;放行一小段让重印走完。
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn replace(
        &self,
        ui: &MainWindow,
        ink: Vec<u8>,
    ) {
        *self.pending.borrow_mut() = Some(ink);
        crate::runtime::pace::settle(ui);
    }
}

/// 歌词的取用口:播放页每帧问它「换了一份没有」「唱到第几行」。
///
/// 行表随换歌整批替换,`generation` 随之自增 —— 整首歌词只在代际变了时才过一次界面,
/// 平常每帧只比一个数。每帧重建行表会把整页标脏,播放页的省电门就白设了。
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone)]
pub(crate) struct LyricFeed {
    pub(super) lines:
        Rc<RefCell<Vec<app_core::LyricLineDto>>>,
    generation: Rc<std::cell::Cell<u64>>,
    pending: Rc<std::cell::Cell<bool>>,
    pub(super) player:
        Arc<Result<audio::Player, audio::AudioError>>,
    /// 测试定的播放位置:没有声卡也能换句、跳转。
    #[cfg(test)]
    staged: Rc<std::cell::Cell<Option<i64>>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl LyricFeed {
    /// 手上还没有歌词的一份,唱到哪由 `player` 的播放位置定。
    pub(super) fn new(
        player: Arc<
            Result<audio::Player, audio::AudioError>,
        >,
    ) -> Self {
        Self {
            lines: Rc::default(),
            generation: Rc::default(),
            pending: Rc::default(),
            player,
            #[cfg(test)]
            staged: Rc::default(),
        }
    }

    /// 没有播放器、也没有歌词的一份。给不经 `music::bind` 的测试用。
    #[cfg(test)]
    pub(crate) fn silent() -> Self {
        Self::new(Arc::new(Err(audio::AudioError::Device(
            "测试里没有声卡".to_owned(),
        ))))
    }

    /// 当作歌放到了第 `at_ms` 毫秒。
    #[cfg(test)]
    pub(crate) fn stage_at(&self, at_ms: i64) {
        self.staged.set(Some(at_ms));
    }

    /// 此刻听到第几毫秒。没播放器时给 `None`。
    pub(crate) fn position_ms(&self) -> Option<i64> {
        #[cfg(test)]
        if let Some(at_ms) = self.staged.get() {
            return Some(at_ms);
        }
        let player = self.player.as_ref().as_ref().ok()?;
        Some(player.heard().as_millis() as i64)
    }

    /// 唱到第几行。没歌词、还在前奏、或没播放器时给 `None`。
    pub(crate) fn current(&self) -> Option<usize> {
        app_core::current_line(
            &self.lines.borrow(),
            self.position_ms()?,
        )
    }

    /// 到这一刻为止已经开始、已经结束了几句。不认次序,平台的行表会乱序、重叠。
    pub(crate) fn passed(
        &self,
        at_ms: i64,
    ) -> (usize, usize) {
        let lines = self.lines.borrow();
        let count =
            |edge: fn(&app_core::LyricLineDto) -> i64| {
                lines
                    .iter()
                    .filter(|line| edge(line) <= at_ms)
                    .count()
            };
        (
            count(|line| line.start_ms),
            count(|line| line.end_ms),
        )
    }

    /// 手上这份歌词是哪一份。`glossed`:译文开着。
    pub(crate) fn edition(
        &self,
        glossed: bool,
    ) -> VerseEdition {
        VerseEdition {
            generation: self.generation.get(),
            glossed,
        }
    }

    /// 整首歌词,交给化字去拼。每次都重造,换了一份([`Self::edition`])才该来取。
    pub(crate) fn verses(
        &self,
        glossed: bool,
    ) -> Rc<[crate::VizVerse]> {
        self.lines
            .borrow()
            .iter()
            .map(|line| crate::VizVerse {
                start_ms: line.start_ms,
                end_ms: line.end_ms,
                text: line.text.clone(),
                gloss: line
                    .translation
                    .clone()
                    .filter(|_| glossed),
            })
            .collect()
    }

    /// 手上这份与界面摆着的(`seen` 是它的代际)不是同一份时,整份交出来。
    pub(crate) fn sheet(
        &self,
        seen: Option<u64>,
    ) -> Option<LyricSheet> {
        let generation = self.generation.get();
        if seen == Some(generation) {
            return None;
        }
        let lines = self.lines.borrow();
        Some(LyricSheet {
            generation,
            rows: lines
                .iter()
                .map(|line| crate::LyricRow {
                    text: line.text.as_str().into(),
                    translation: line
                        .translation
                        .as_deref()
                        .unwrap_or_default()
                        .into(),
                })
                .collect(),
            translated: lines
                .iter()
                .any(|line| line.translation.is_some()),
            pending: self.pending.get(),
        })
    }

    /// 换歌:先清空(旧歌词配新歌比空着更误导),并记下新的还在路上。
    pub(super) fn expect(&self) {
        self.pending.set(true);
        self.put(Vec::new());
    }

    /// 有定论了:取回来的行,或者空的(没有歌词、取不到、停下了)。
    pub(crate) fn settle(
        &self,
        lines: Vec<app_core::LyricLineDto>,
    ) {
        self.pending.set(false);
        self.put(lines);
    }

    fn put(&self, lines: Vec<app_core::LyricLineDto>) {
        *self.lines.borrow_mut() = lines;
        self.generation.set(self.generation.get() + 1);
    }
}

/// wasm 上没有播放器,也就没有歌词可跟。恒给 `None`,调用方无需平台判断。
#[cfg(target_arch = "wasm32")]
#[derive(Clone, Default)]
pub(crate) struct LyricFeed;

#[cfg(target_arch = "wasm32")]
impl LyricFeed {
    pub(crate) fn position_ms(&self) -> Option<i64> {
        None
    }

    pub(crate) fn current(&self) -> Option<usize> {
        None
    }

    pub(crate) fn passed(
        &self,
        _at_ms: i64,
    ) -> (usize, usize) {
        (0, 0)
    }

    pub(crate) fn edition(
        &self,
        glossed: bool,
    ) -> VerseEdition {
        VerseEdition {
            generation: 0,
            glossed,
        }
    }

    pub(crate) fn verses(
        &self,
        _glossed: bool,
    ) -> Rc<[crate::VizVerse]> {
        Rc::default()
    }

    pub(crate) fn sheet(
        &self,
        _seen: Option<u64>,
    ) -> Option<LyricSheet> {
        None
    }
}

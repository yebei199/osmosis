//! 封面、网点浓度与歌词的推送口:各自记住上一次给过什么,只在真的变了时才推。

use super::*;

/// 渲染循环从音乐这一侧取的四样。
pub(crate) struct Feeds {
    pub(crate) audio: crate::viz::Source,
    pub(crate) lyrics: LyricFeed,
    pub(crate) cover: CoverFeed,
    pub(crate) ink: InkFeed,
}

/// `LyricFeed::window` 交出的一窗歌词:
/// (代际, 焦点行号, 各行的 (相对偏移, 原文, 译文), 全曲有没有译文)。
/// 起别名不只为了压 clippy 的 type_complexity:原生与 wasm 两个 `window`
/// 必须同型,写两遍元组等于留一处能悄悄岔开的地方。
pub(crate) type LyricWindow =
    (u64, usize, Vec<(i32, String, String)>, bool);

/// 正在放的封面的取用口:播放页每帧问它「这一帧封面该怎么办」。
///
/// 播放页有两样要它:3D 场景与流动背景。取的只有渲染循环一处,取出来再分给两边。
///
/// 只在换歌那一帧交出动作,取走即回到"没消息" —— 一张封面是兆级的字节,
/// 每帧搬一次过 seam 纯属白耗(见 `crates/render3d::cloud`)。
///
/// 三态而不是"有没有新图":换歌与拿到新图之间隔着几百毫秒的网络,而封面
/// 常常根本拿不到(CDN 会过期)。只有"有没有新图"的话,这两种情况长得一样,
/// 点云就会一直挂着上一首(见 `crate::viz::CoverUpdate`)。
#[derive(Clone, Default)]
pub(crate) struct CoverFeed {
    pending: Rc<RefCell<crate::viz::CoverUpdate>>,
}

impl CoverFeed {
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

    /// 换歌了:先让点云退回渐变,别挂着上一首的图等新图。
    ///
    /// 排上队就经 pace 放行一小段(#153):渲染循环可能正定格着,没人叫醒的话
    /// 这个动作要等到下一次触摸才被取走。
    pub(crate) fn clear(&self, ui: &MainWindow) {
        *self.pending.borrow_mut() =
            crate::viz::CoverUpdate::Clear;
        crate::runtime::pace::settle(ui);
    }

    /// 新封面解出来了:排上队等下一帧取走。上一个动作还没被取走就直接顶掉 ——
    /// 点云只显示当前这一首,过期的封面排队也没人要。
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

/// 海报网点浓度的取用口,规矩同 [`CoverFeed`]:换了封面才有一份,取走即回到「没消息」。
///
/// 两态就够:没有封面是一份空的浓度,与「没有消息」本来就分得开。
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

    /// 海报换了封面。没被取走的上一份直接顶掉;放行一小段让重印走完。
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

/// 歌词的取用口:播放页每帧问它「现在该显示哪一行」。
///
/// 行表随换歌整批替换,`generation` 随之自增 —— 调用方靠 `(generation, 行号)`
/// 判断该不该推新值:每帧无脑推会把属性标脏,播放页的省电门就白设了。
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone)]
pub(crate) struct LyricFeed {
    pub(super) lines:
        Rc<RefCell<Vec<app_core::LyricLineDto>>>,
    pub(super) generation: Rc<std::cell::Cell<u64>>,
    pub(super) player:
        Arc<Result<audio::Player, audio::AudioError>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl LyricFeed {
    /// 没有播放器、也没有歌词的一份。给不经 `music::bind` 的测试用。
    #[cfg(test)]
    pub(crate) fn silent() -> Self {
        Self {
            lines: Rc::new(RefCell::new(Vec::new())),
            generation: Rc::new(std::cell::Cell::new(0)),
            player: Arc::new(Err(
                audio::AudioError::Device(
                    "测试里没有声卡".to_owned(),
                ),
            )),
        }
    }

    /// 当前该显示的 (代际, 行号, 原文, 译文)。没歌词、还在前奏、或没播放器时给 `None`。
    pub(crate) fn current(
        &self,
    ) -> Option<(u64, usize, String, String)> {
        let player = self.player.as_ref().as_ref().ok()?;
        let position = player.position().as_millis() as i64;
        let lines = self.lines.borrow();
        let index =
            app_core::current_line(&lines, position)?;
        let line = lines.get(index)?;
        Some((
            self.generation.get(),
            index,
            line.text.clone(),
            line.translation.clone().unwrap_or_default(),
        ))
    }

    /// 歌词页要画的那一窗行,连同「有没有译文」。
    ///
    /// `browse` 是拖动浏览叠在当前行上的偏移。窗口怎么取归
    /// `app_core::window`,这里只负责把行表接上去。
    pub(crate) fn window(
        &self,
        browse: i32,
    ) -> Option<LyricWindow> {
        let (generation, current, _, _) = self.current()?;
        let lines = self.lines.borrow();
        let window =
            app_core::window(&lines, current, browse);
        if window.is_empty() {
            return None;
        }

        let rows = (window.first
            ..window.first + window.len())
            .filter_map(|index| {
                let line = lines.get(index)?;
                Some((
                    window.offset_of(index)?,
                    line.text.clone(),
                    line.translation
                        .clone()
                        .unwrap_or_default(),
                ))
            })
            .collect::<Vec<_>>();
        let translated = lines
            .iter()
            .any(|line| line.translation.is_some());

        Some((generation, window.focus, rows, translated))
    }

    /// 换歌:先清空(旧歌词配新歌比空着更误导),取到再整批换上并递增代际。
    pub(super) fn replace(
        &self,
        lines: Vec<app_core::LyricLineDto>,
    ) {
        *self.lines.borrow_mut() = lines;
        self.generation.set(self.generation.get() + 1);
    }
}

/// wasm 上没有播放器,也就没有位置可读。恒给 `None`,调用方无需平台判断。
#[cfg(target_arch = "wasm32")]
#[derive(Clone, Default)]
pub(crate) struct LyricFeed;

#[cfg(target_arch = "wasm32")]
impl LyricFeed {
    pub(crate) fn current(
        &self,
    ) -> Option<(u64, usize, String, String)> {
        None
    }

    pub(crate) fn window(
        &self,
        _browse: i32,
    ) -> Option<LyricWindow> {
        None
    }
}

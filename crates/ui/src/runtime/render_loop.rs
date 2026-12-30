//! 帧驱动:挂在 Slint 的渲染通知上,每帧组装参数、驱动显卡画的三块画面、推结果回界面,
//! 再按各块交回的需求决定要不要下一帧(按需渲染,#153,`docs/adr/0035`)。

use std::rc::Rc;

use web_time::Instant;

use crate::Poster;
use crate::Shell;
use crate::Theme;
use crate::Viz;
use crate::runtime::frame_stats::{
    FrameAccounting, fps, stall,
};
use crate::runtime::pace::{Demand, Pace};
use crate::*;

mod canvas;
mod depth;
mod scene;

use canvas::Canvas;
use depth::DepthDesk;
use scene::{Scene, Taken};

/// 海报照着画的那份输入。
#[derive(Clone, Copy, PartialEq)]
struct Sheet {
    colors: PressColors,
    layout: PressLayout,
    pointer: Option<[f32; 2]>,
    scale: f32,
}

impl Sheet {
    fn read(ui: &MainWindow) -> Self {
        let poster = ui.global::<Poster>();
        let tone = ui.global::<Theme>().get_page();
        let at = poster.get_layout();
        let rgb = |color: slint::Color| {
            [color.red(), color.green(), color.blue()]
                .map(|channel| f32::from(channel) / 255.0)
        };
        Self {
            colors: PressColors {
                field: rgb(tone.field),
                deep: rgb(tone.deep),
                glow: rgb(tone.glow),
                print: rgb(tone.print),
                // 被推亮的点往主按钮那种浅色走:同一个色相,已经在这张海报上
                bright: rgb(tone.solid),
            },
            layout: PressLayout {
                width: at.width,
                height: at.height,
                sheet: [
                    at.sheet_x,
                    at.sheet_y,
                    at.sheet_width,
                    at.sheet_height,
                ],
                art: [at.art_x, at.art_y, at.art_half],
                text_edge: at.text_edge,
            },
            pointer: poster.get_pointer_in().then(|| {
                [
                    poster.get_pointer_x(),
                    poster.get_pointer_y(),
                ]
            }),
            scale: ui.window().scale_factor(),
        }
    }
}

/// 一帧的全部跨帧状态。渲染通知每帧调一次 [`FrameLoop::frame`]。
pub(crate) struct FrameLoop {
    painter: Box<dyn Painter>,
    pace: Rc<Pace>,
    poster: Canvas<Sheet>,
    flow: Canvas<slint::PhysicalSize>,
    /// 流动背景停画期间到的封面消息,只留最后一条,等它再画时补上。
    flow_owed: CoverUpdate,
    scene: Scene,
    depth: DepthDesk,
    lyric: super::lyric_push::LyricPush,
    feeds: music::Feeds,
    size: Option<slint::PhysicalSize>,
}

impl FrameLoop {
    pub(crate) fn new(
        painter: Box<dyn Painter>,
        pace: Rc<Pace>,
        feeds: music::Feeds,
    ) -> Self {
        Self {
            painter,
            pace,
            poster: Canvas::default(),
            flow: Canvas::default(),
            flow_owed: CoverUpdate::default(),
            scene: Scene::default(),
            depth: DepthDesk::default(),
            lyric: Default::default(),
            feeds,
            size: None,
        }
    }

    /// 画一帧,交回要不要下一帧。
    ///
    /// 要下一帧的只有两种:有东西在过渡(`busy`:刚换了图、还没收住、纹理还没就绪),
    /// 或者活跃期内有常驻的环境动效。其余时候让 Slint 空闲 ——
    /// 属性变了它自己会重绘,不经属性就改了画面的到达走 `runtime::pace` 叫醒。
    pub(crate) fn frame(
        &mut self,
        ui: &MainWindow,
        now: Instant,
    ) -> bool {
        // 窗口换了尺寸(拖窗口、转屏):各张纹理都要按新尺寸重来,当作一次输入。
        let size = ui.window().size();
        if self
            .size
            .replace(size)
            .is_some_and(|last| last != size)
        {
            self.pace.touch(now);
        }
        let playing =
            ui.global::<Player>().get_is_playing();
        self.pace.set_playing(playing, now);

        self.lyric.tick(ui, &self.feeds.lyrics);
        // 两处至多一处在屏上:播放页盖住整个窗口。
        let poster = self.poster_frame(ui, now, playing);
        let play_page =
            self.play_page_frame(ui, now, playing);
        let live = self.pace.live(now);
        poster.next_frame(live)
            || play_page.next_frame(live)
    }

    /// 海报的底(docs/adr/0044)。展开着、没被播放页盖住才画。
    fn poster_frame(
        &mut self,
        ui: &MainWindow,
        now: Instant,
        playing: bool,
    ) -> Demand {
        let poster = ui.global::<Poster>();
        if !poster.get_on_screen() {
            self.poster.rest();
            return Demand::default();
        }
        let sheet = Sheet::read(ui);
        let Some(delta) = self.poster.due(
            &sheet,
            self.feeds.ink.pending(),
            playing,
            &self.pace,
            now,
        ) else {
            return Demand::default();
        };
        let painted = self.painter.press(&PressControls {
            delta,
            playing,
            audio: viz::payload(&self.feeds.audio),
            // 只在要画的这一帧取:海报不在屏上时取走,回来就还印着上一页的封面
            ink: self.feeds.ink.take(),
            colors: sheet.colors,
            layout: sheet.layout,
            pointer: sheet.pointer,
            scale: sheet.scale,
        });
        let demand = self.poster.painted(sheet, &painted);
        poster.set_painted(painted.image);
        demand
    }

    /// 播放页的两块:3D 场景(当前选的那个效果),与它底下的流动背景。
    ///
    /// 只在播放页开着时走。两块各自说自己这一帧要不要画;自己铺满底的效果下面没有流动背景。
    fn play_page_frame(
        &mut self,
        ui: &MainWindow,
        now: Instant,
        playing: bool,
    ) -> Demand {
        let open = ui.global::<Player>().get_has_track()
            && ui.global::<Shell>().get_play_page_open();
        if !open {
            // 定格与收起期间的时间不补:恢复那一帧从定格处接着走。
            self.scene.rest();
            self.flow.rest();
            return Demand::default();
        }
        let vz = ui.global::<Viz>();
        let size = ui.window().size();
        self.depth.follow(ui, &self.feeds.cover);
        let news = self.feeds.cover.pending();
        if news {
            // 定格时换封面也得走完过渡,不管这个效果底下有没有流动背景
            self.pace.settle(now);
        }
        let flow = self.flow_due(
            vz.get_viz_effect(),
            size,
            news,
            playing,
            now,
        );
        let scene = self.scene.due(
            ui,
            &self.feeds.lyrics,
            playing,
            self.pace.live(now),
            news || self.depth.pending(),
        );
        let mut demand = Demand {
            busy: false,
            ambient: true,
        };
        if scene.is_none() && flow.is_none() {
            return demand;
        }

        // 频谱与封面一帧只取一次,两块分着用:取频谱会让包络衰减一格,封面取走就没了。
        // 有封面在等时场景必定画;流动背景停着没画的话先替它记下。
        let audio = viz::payload(&self.feeds.audio);
        let cover = self.feeds.cover.take();
        if cover.is_news() && flow.is_none() {
            self.flow_owed = cover.clone();
        }
        if let Some(delta) = flow {
            let owed = std::mem::take(&mut self.flow_owed);
            let painted =
                self.painter.flow(&FlowControls {
                    delta,
                    playing,
                    audio,
                    still: owed.is_news(),
                    cover: if cover.is_news() {
                        cover.clone()
                    } else {
                        owed
                    },
                    width: size.width,
                    height: size.height,
                });
            demand.busy |=
                self.flow.painted(size, &painted).busy;
            vz.set_flow(painted.image);
        }
        if let Some((cue, audio)) = scene.zip(audio) {
            let song = ui.global::<Player>().get_now_id();
            let depth = self.depth.take();
            if matches!(depth, DepthUpdate::Show(_)) {
                self.feeds.debut.depth(now);
            }
            demand.busy |= self.scene.paint(
                ui,
                self.painter.as_mut(),
                &self.feeds.lyrics,
                cue,
                Taken {
                    rhythm: self.feeds.rhythm.of(&song),
                    song,
                    audio,
                    cover,
                    depth,
                },
                now,
            );
        }
        demand
    }

    /// 流动背景这一帧画不画,画的话离上一次几秒。效果自己铺满底时它停着,连表一起停。
    fn flow_due(
        &mut self,
        effect: i32,
        size: slint::PhysicalSize,
        news: bool,
        playing: bool,
        now: Instant,
    ) -> Option<f32> {
        if viz::effect::paints_its_ground(effect) {
            self.flow.rest();
            return None;
        }
        self.flow.due(
            &size,
            news || self.flow_owed.is_news(),
            playing,
            &self.pace,
            now,
        )
    }
}

/// 同 [`run`],但额外驱动显卡画的三块画面。带 bevy 的端(桌面 / android)走这里。
///
/// `painter` 是这一端的画法(见 [`Painter`]):海报的底、播放页的场景与流动背景。
/// 只在各自看得见、又该动的那一帧才调它,交回的图推进界面的 `painted`、`viz-scene`、`flow`。
///
/// 调用前平台入口必须已经用**共享的** wgpu device 配好 Slint 后端,否则画出来的纹理
/// 不属于 Slint 的 device,采样不出来。
///
/// `media` 交出这一端的系统媒体控件后端(见 [`MediaControls`] 与 `docs/adr/0020`)。
/// 它收到的 [`MediaHooks`] 要等窗口与播放器都造好才存在,所以是这里回头调它,
/// 而不是入口先造好塞进来。没有实现的端传 [`NoControls`]。
pub fn run_with_renderers(
    painter: impl Painter + 'static,
    media: impl FnOnce(MediaHooks) -> Box<dyn MediaControls>,
) {
    // 连的是哪个后端烘在编译期,日志第一屏写明:debug 连本机、release 连生产,
    // 装错包时这一行就能看出来,不必等点歌报错。桌面与安卓都走这里。
    log::info!("服务端: {}", api::base_url());
    let (ui, pace, feeds, frames) = build_ui(media);
    // 关掉时不建定时器(理由同 [`run`])。整个 Option 搬进下面的通知回调,Timer 随回调
    // 活到事件循环结束。
    let fps = fps_enabled().then(|| fps::start(&ui));
    let _stall = crate::stall_enabled().then(stall::start);

    // 一帧的账:回调里(我们:组装参数 + 驱动渲染器)与回调外(Slint 重绘整个
    // 界面 + 呈现)各占多少 —— 只有这个比值能说明该往哪边使劲。
    let mut frame_acct = FrameAccounting::default();
    let mut frame_loop =
        FrameLoop::new(Box::new(painter), pace, feeds);

    let weak = ui.as_weak();
    // 帧驱动挂在**渲染通知**上,不是定时器:渲染通知由 Slint 真正的重绘周期派发,
    // 原生上是 vsync。要不要下一帧由 FrameLoop 按需决定(#153);不要的时候 Slint
    // 空闲,属性变化、输入与 `runtime::pace` 的叫醒会再把它拉起来。
    // 后台自然暂停:安卓切后台、桌面最小化时平台不再派发重绘。
    //
    // 回调与其捕获的闭包由窗口持有,活到事件循环结束。
    ui.window()
        .set_rendering_notifier(move |state, _| {
            // AfterRendering 落在 Slint 画完的那一刻,是「在画」与「空等」的分界。
            if matches!(
                state,
                RenderingState::AfterRendering
            ) {
                frame_acct.end_rendering();
                frames.drawn();
                return;
            }
            if !matches!(
                state,
                RenderingState::BeforeRendering
            ) {
                return;
            }
            if let Some((frames, _)) = &fps {
                frames.set(frames.get() + 1);
            }
            frame_acct.begin_frame();
            let Some(ui) = weak.upgrade() else { return };
            let asked_next =
                frame_loop.frame(&ui, Instant::now());
            if asked_next {
                ui.window().request_redraw();
            }
            frame_acct.end_callback(asked_next);
        })
        .expect("渲染后端必须支持渲染通知");

    ui.run().expect("event loop failed");
}

#[cfg(test)]
mod tests;

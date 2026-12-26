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

/// 播放页时钟:活跃期内累加;定格、收起再展开时从定格处继续,不跳变。
#[derive(Default)]
struct VizClock {
    time: f32,
    last: Option<Instant>,
}

impl VizClock {
    fn advance(&mut self, now: Instant) {
        if let Some(last) = self.last {
            self.time +=
                now.duration_since(last).as_secs_f32();
        }
        self.last = Some(now);
    }
}

/// 连着这么多帧交不出图就不再为它要帧:多半是导入永久失败了,一直等下去手机会满帧发热。
/// 别的原因来的帧照样再试。
const PATIENCE: u32 = 120;

/// 一块整面画布(海报、流动背景)什么时候画、走了多久。`I` 是它照着画的那份输入。
///
/// 该画的只有四种:放着歌且在活跃期内;没在放歌、上一帧说还没收住;输入变了;
/// 手上还没有图。其余时候画面停着,时钟也停着。
struct Canvas<I> {
    /// 上一帧画于何时。没画就清掉,停着与离屏的那段时间因此不补。
    last: Option<Instant>,
    /// 屏上那张图照着哪份输入画的;还没有图是 `None`。
    shown: Option<I>,
    /// 连着几帧交不出图了。
    blanks: u32,
    settling: bool,
    playing: bool,
}

impl<I> Default for Canvas<I> {
    fn default() -> Self {
        Self {
            last: None,
            shown: None,
            blanks: 0,
            settling: false,
            playing: false,
        }
    }
}

impl<I: PartialEq> Canvas<I> {
    /// 这一帧该画就交回离上一次画过了多少秒。`news`:有不在 `inputs` 里的消息在等人取。
    fn due(
        &mut self,
        inputs: &I,
        news: bool,
        playing: bool,
        pace: &Pace,
        now: Instant,
    ) -> Option<f32> {
        // 刚停下的那一帧必须画:画的那一侧由此才知道停了,才说得出要不要收住
        let stopped =
            std::mem::replace(&mut self.playing, playing)
                && !playing;
        let changed = self
            .shown
            .as_ref()
            .is_some_and(|shown| shown != inputs);
        if changed || news {
            // 换色、换封面是一段过渡,放着歌定格时也得走完;消息离屏时到的,那次放行早过了
            pace.settle(now);
        }
        let moving = if playing {
            pace.live(now)
        } else {
            self.settling
        };
        let blank = self.shown.is_none();
        if !(moving || stopped || changed || news || blank)
        {
            self.last = None;
            return None;
        }
        Some(self.last.replace(now).map_or(0.0, |last| {
            now.duration_since(last).as_secs_f32()
        }))
    }

    /// 记下画出来的结果,交回它要不要下一帧。
    fn painted(
        &mut self,
        inputs: I,
        painted: &Painted,
    ) -> Demand {
        let blank = painted.image.size().width == 0;
        self.shown = (!blank).then_some(inputs);
        self.blanks =
            if blank { self.blanks + 1 } else { 0 };
        self.settling = painted.settling;
        let waiting = blank && self.blanks < PATIENCE;
        Demand {
            busy: waiting
                || (!self.playing && self.settling),
            ambient: self.playing,
        }
    }

    /// 看不见了:停表。
    fn rest(&mut self) {
        self.last = None;
    }
}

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
    viz: VizClock,
    poster: Canvas<Sheet>,
    flow: Canvas<slint::PhysicalSize>,
    /// 屏上那帧场景是照着哪个摆法画的。
    placed: Option<VizPlacement>,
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
            viz: VizClock::default(),
            poster: Canvas::default(),
            flow: Canvas::default(),
            placed: None,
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

    /// 播放页的两块:3D 场景(当前效果:封面实物或封面点云),与它底下的流动背景。
    ///
    /// 只在播放页开着时走:场景是一整帧 bevy 全绘。
    ///
    /// 按需渲染的规矩(#153):活跃期内动。定格时有封面在等、纹理还没有、或封面正移到
    /// 另一种版式的位置上,照样画。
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
            self.viz.last = None;
            self.flow.rest();
            return Demand::default();
        }
        let vz = ui.global::<Viz>();
        let size = ui.window().size();
        let news = self.feeds.cover.pending();
        let flow = self
            .flow
            .due(&size, news, playing, &self.pace, now);
        let live = self.pace.live(now);
        let needs_scene = live
            || news
            || vz.get_viz_scene().size().width == 0
            || self.placed != Some(placement(&vz));
        let mut demand = Demand {
            busy: false,
            ambient: true,
        };
        if !needs_scene {
            self.viz.last = None;
        }
        if !needs_scene && flow.is_none() {
            return demand;
        }

        // 频谱与封面一帧只取一次,两块分着用:取频谱会让包络衰减一格,封面取走就没了。
        // 有封面在等时两块必定都画,所以谁也不会漏掉换封面的消息。
        let audio = viz::payload(&self.feeds.audio);
        let cover = self.feeds.cover.take();
        if let Some(delta) = flow {
            let painted =
                self.painter.flow(&FlowControls {
                    delta,
                    playing,
                    audio,
                    cover: cover.clone(),
                    width: size.width,
                    height: size.height,
                });
            demand.busy |=
                self.flow.painted(size, &painted).busy;
            vz.set_flow(painted.image);
        }
        if needs_scene && let Some(audio) = audio {
            demand.busy |= self
                .scene_frame(ui, now, live, audio, cover);
        }
        demand
    }

    /// 画一帧 3D 场景。画出来了就要再一帧让它上屏。
    fn scene_frame(
        &mut self,
        ui: &MainWindow,
        now: Instant,
        live: bool,
        audio: [u8; VIZ_AUDIO_BYTES],
        cover: CoverUpdate,
    ) -> bool {
        if live {
            self.viz.advance(now);
        } else {
            self.viz.last = None;
        }
        let vz = ui.global::<Viz>();
        let size = ui.window().size();
        let placement = placement(&vz);
        self.placed = Some(placement);
        let Some(scene) = self.painter.scene(
            &VizControls {
                time: self.viz.time,
                audio,
                cover,
                pointer: VizPointer {
                    x: vz.get_viz_pointer_x(),
                    y: vz.get_viz_pointer_y(),
                    down: vz.get_viz_pointer_down(),
                    active: vz.get_viz_pointer_active(),
                },
                effect: vz.get_viz_effect(),
                placement,
            },
            size.width,
            size.height,
        ) else {
            return false;
        };
        vz.set_viz_scene(scene);
        true
    }
}

/// 界面此刻要把封面摆在哪、多大。
fn placement(viz: &Viz<'_>) -> VizPlacement {
    let CoverPlacement { x, y, side } = viz.get_placement();
    VizPlacement { x, y, side }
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
            if frame_loop.frame(&ui, Instant::now()) {
                ui.window().request_redraw();
            }
            frame_acct.end_callback();
        })
        .expect("渲染后端必须支持渲染通知");

    ui.run().expect("event loop failed");
}

#[cfg(test)]
mod tests {
    use core::time::Duration;
    use std::cell::{Cell, RefCell};

    use api::settings::AmbientStop;
    use similar_asserts::assert_eq;

    use super::*;
    use crate::runtime::pace::{self, AMBIENT_IDLE};
    use crate::viz::CoverUpdate;

    /// 1×1 的一张图:渲染器「渲出来了」的样子。
    fn drawn() -> slint::Image {
        slint::Image::from_rgba8(slint::SharedPixelBuffer::<
            slint::Rgba8Pixel,
        >::new(1, 1))
    }

    /// 封面动作的代号:0 无、1 清空、2 换图。
    fn cover_code(cover: &CoverUpdate) -> u8 {
        match cover {
            CoverUpdate::Unchanged => 0,
            CoverUpdate::Clear => 1,
            CoverUpdate::Show(_) => 2,
        }
    }

    /// 一块画布被叫去画的账,与它下一次该怎么答。
    #[derive(Default)]
    struct Board {
        /// 每一次画收到的 `delta`。
        deltas: RefCell<Vec<f32>>,
        settling: Cell<bool>,
        /// 交回空图(还画不出来)的模式。
        blank: Cell<bool>,
    }

    impl Board {
        fn paint(&self, delta: f32) -> Painted {
            self.deltas.borrow_mut().push(delta);
            Painted {
                image: if self.blank.get() {
                    slint::Image::default()
                } else {
                    drawn()
                },
                settling: self.settling.get(),
            }
        }

        fn count(&self) -> usize {
            self.deltas.borrow().len()
        }

        fn last_delta(&self) -> f32 {
            self.deltas
                .borrow()
                .last()
                .copied()
                .expect("一次都没画")
        }
    }

    /// 三块画面各被调了几次、最后收到什么。
    #[derive(Default)]
    struct Calls {
        scene: Cell<usize>,
        /// 场景交回空图(纹理还没就绪)的模式。
        blank: Cell<bool>,
        /// 场景每一次画时封面摆在哪。
        placements: RefCell<Vec<VizPlacement>>,
        /// 场景与流动背景最近一次收到的封面动作,见 [`cover_code`]。
        scene_cover: Cell<u8>,
        flow_cover: Cell<u8>,
        press: Board,
        flow: Board,
        /// 海报收到过的浓度,按到达次序。
        inks: RefCell<Vec<Vec<u8>>>,
        pointer: Cell<Option<[f32; 2]>>,
    }

    /// 只记账的假画家。
    struct Recorder(Rc<Calls>);

    impl Painter for Recorder {
        fn scene(
            &mut self,
            controls: &VizControls,
            _: u32,
            _: u32,
        ) -> Option<slint::Image> {
            let calls = &self.0;
            calls.scene.set(calls.scene.get() + 1);
            calls
                .scene_cover
                .set(cover_code(&controls.cover));
            calls
                .placements
                .borrow_mut()
                .push(controls.placement);
            Some(if calls.blank.get() {
                slint::Image::default()
            } else {
                drawn()
            })
        }

        fn press(
            &mut self,
            controls: &PressControls,
        ) -> Painted {
            let calls = &self.0;
            calls
                .inks
                .borrow_mut()
                .extend(controls.ink.clone());
            calls.pointer.set(controls.pointer);
            calls.press.paint(controls.delta)
        }

        fn flow(
            &mut self,
            controls: &FlowControls,
        ) -> Painted {
            let calls = &self.0;
            calls
                .flow_cover
                .set(cover_code(&controls.cover));
            calls.flow.paint(controls.delta)
        }
    }

    /// 登录、停在首页的一扇无头窗口,外加它的帧驱动与节拍。
    fn setup()
    -> (MainWindow, FrameLoop, Rc<Pace>, Rc<Calls>) {
        i_slint_backend_testing::init_no_event_loop();
        let ui = MainWindow::new().expect("建不出主窗口");
        ui.global::<Session>().set_logged_in(true);
        let pace = pace::bind(&ui);
        // bind 会读本机的设置文件;测试钉在默认值,不随开发机上存的值变。
        pace.set_stop(
            AmbientStop::default(),
            Instant::now(),
        );
        let calls = Rc::new(Calls::default());
        let frame_loop = FrameLoop::new(
            Box::new(Recorder(calls.clone())),
            pace.clone(),
            music::Feeds {
                audio: Some(
                    audio::spectrum::Analyzer::new(),
                ),
                lyrics: music::LyricFeed::silent(),
                cover: music::CoverFeed::default(),
                ink: music::InkFeed::default(),
            },
        );
        (ui, frame_loop, pace, calls)
    }

    /// 空闲时限之后的某一刻。
    fn idle() -> Instant {
        Instant::now() + AMBIENT_IDLE * 2
    }

    /// 首页静止一个定格时长以后:画完最后一帧就不再要下一帧,Slint 进入空闲 ——
    /// 这正是手机前台发烫的那一处(#153)。
    #[test]
    fn a_still_home_page_stops_asking_for_frames() {
        let (ui, mut frame_loop, _, calls) = setup();

        frame_loop.frame(&ui, Instant::now());
        let later = idle();
        frame_loop.frame(&ui, later);
        let rendered = calls.scene.get();

        assert!(
            !frame_loop.frame(&ui, later),
            "静止了还在要帧"
        );
        assert_eq!(
            calls.scene.get(),
            rendered,
            "静止了还在渲"
        );
    }

    /// 播放页开着、手上有歌:点云的那一扇。
    fn open_play_page(ui: &MainWindow) {
        ui.global::<Player>().set_has_track(true);
        ui.global::<Shell>().set_play_page_open(true);
    }

    /// 定格之后任何输入立即恢复满帧。
    #[test]
    fn user_input_resumes_frames() {
        let (ui, mut frame_loop, _, _) = setup();
        open_play_page(&ui);
        frame_loop.frame(&ui, idle());
        assert!(!frame_loop.frame(&ui, idle()));

        ui.global::<Shell>().invoke_user_input();

        assert!(
            frame_loop.frame(&ui, Instant::now()),
            "摸了一下,点云该回来"
        );
    }

    /// 播放页上一个定格时长没人碰:点云定格,不再要帧;活跃期内它一直在动。
    #[test]
    fn the_point_cloud_stops_after_the_idle_limit() {
        let (ui, mut frame_loop, _, calls) = setup();
        open_play_page(&ui);
        ui.global::<Player>().set_is_playing(true);

        frame_loop.frame(&ui, Instant::now());
        assert!(frame_loop.frame(&ui, Instant::now()));
        assert!(
            calls.scene.get() >= 2,
            "活跃期内点云每帧都该渲"
        );

        frame_loop.frame(&ui, idle());
        let frozen = calls.scene.get();
        let flowed = calls.flow.count();
        assert!(!frame_loop.frame(&ui, idle()));
        assert_eq!(
            calls.scene.get(),
            frozen,
            "定格了点云还在渲"
        );
        assert_eq!(
            calls.flow.count(),
            flowed,
            "定格了背景还在流"
        );
    }

    /// 设置页选了「一直动」:放着歌就过了默认停止时间也照样出帧;暂停收住后定格;
    /// 恢复播放立即接着渲。
    #[test]
    fn never_stopping_keeps_the_play_page_moving() {
        let (ui, mut frame_loop, pace, calls) = setup();
        pace.set_stop(AmbientStop::Never, Instant::now());
        open_play_page(&ui);
        ui.global::<Player>().set_is_playing(true);
        frame_loop.frame(&ui, Instant::now());

        let before = calls.scene.get();
        let late = idle();
        assert!(
            frame_loop.frame(&ui, late),
            "放着歌该一直要帧"
        );
        assert!(
            calls.scene.get() > before,
            "放着歌播放页该接着渲"
        );

        ui.global::<Player>().set_is_playing(false);
        assert!(
            frame_loop.frame(&ui, late),
            "刚暂停该再走一小段"
        );
        let after = late + Duration::from_secs(5);
        frame_loop.frame(&ui, after);
        let paused = calls.scene.get();
        assert!(
            !frame_loop.frame(&ui, after),
            "暂停了该定格"
        );
        assert_eq!(calls.scene.get(), paused);

        ui.global::<Player>().set_is_playing(true);
        assert!(
            frame_loop.frame(&ui, after),
            "恢复播放该立即接着动"
        );
        assert!(calls.scene.get() > paused);
    }

    /// 没有海报的页(搜索)放着歌也不要帧,哪怕正在活跃期里:那里没有跟着音乐动的画面。
    #[test]
    fn playing_on_a_page_without_a_poster_asks_for_no_frames()
     {
        let (ui, mut frame_loop, _, calls) = setup();
        ui.global::<Shell>().set_destination(2);
        ui.global::<Player>().set_has_track(true);
        ui.global::<Player>().set_is_playing(true);

        frame_loop.frame(&ui, Instant::now());

        assert!(
            !frame_loop.frame(&ui, Instant::now()),
            "没有海报的页放着歌还在要帧"
        );
        assert_eq!(calls.scene.get(), 0);
        assert_eq!(calls.flow.count(), 0);
        assert_eq!(calls.press.count(), 0);
    }

    // ── 海报的底 ──

    /// 停在「我喜欢」:页头是展开的海报。
    fn open_poster(ui: &MainWindow) {
        ui.global::<Shell>().set_destination(6);
        ui.global::<Poster>().set_folded(false);
    }

    /// 停在海报页、放着歌,第一帧已经画好。末一项是画它的那一刻。
    fn playing_poster()
    -> (MainWindow, FrameLoop, Rc<Calls>, Instant) {
        let (ui, mut frame_loop, _, calls) = setup();
        open_poster(&ui);
        ui.global::<Player>().set_is_playing(true);
        let start = Instant::now();
        frame_loop.frame(&ui, start);
        (ui, frame_loop, calls, start)
    }

    /// 放着歌,海报每一帧都画,也一直要下一帧。
    #[test]
    fn a_poster_moves_while_playing() {
        let (ui, mut frame_loop, calls, start) =
            playing_poster();

        for step in 1..3 {
            assert!(frame_loop.frame(
                &ui,
                start + Duration::from_millis(step * 16)
            ));
        }

        let deltas = calls.press.deltas.borrow().clone();
        assert_eq!(deltas, [0.0, 0.016, 0.016]);
        assert_eq!(
            ui.global::<Poster>()
                .get_painted()
                .size()
                .width,
            1,
            "画好的图没推到界面上"
        );
        assert_eq!(calls.scene.get(), 0);
        assert_eq!(calls.flow.count(), 0);
    }

    /// 暂停之后还没收住就接着画;收住那一帧画完就停,不再要帧也不再画。
    #[test]
    fn a_paused_poster_settles_then_stops() {
        let (ui, mut frame_loop, calls, start) =
            playing_poster();

        ui.global::<Player>().set_is_playing(false);
        calls.press.settling.set(true);
        // 收住比短放行还久也要走完,不停在半路。
        for secs in [1, 2, 3] {
            assert!(
                frame_loop.frame(
                    &ui,
                    start + Duration::from_secs(secs)
                ),
                "第 {secs} 秒还没收住,不该停帧"
            );
        }

        calls.press.settling.set(false);
        let end = start + Duration::from_secs(4);
        assert!(!frame_loop.frame(&ui, end));
        let painted = calls.press.count();
        assert!(!frame_loop.frame(&ui, end));
        assert_eq!(
            calls.press.count(),
            painted,
            "收住了还在画"
        );
    }

    /// 放着歌到了停止时间:停在当前画面,一帧也不要。
    #[test]
    fn the_poster_stops_at_the_idle_limit() {
        let (ui, mut frame_loop, calls, _) =
            playing_poster();
        let painted = calls.press.count();

        assert!(!frame_loop.frame(&ui, idle()));
        assert_eq!(calls.press.count(), painted);

        ui.global::<Shell>().invoke_user_input();
        assert!(
            frame_loop.frame(&ui, Instant::now()),
            "摸了一下,海报该接着动"
        );
    }

    /// 收起的海报看不见那块底:不画、不要帧;再展开从停下处接着走,不补中间的时间。
    #[test]
    fn a_folded_poster_asks_for_no_frames() {
        let (ui, mut frame_loop, calls, start) =
            playing_poster();

        ui.global::<Poster>().set_folded(true);
        assert!(
            !frame_loop
                .frame(&ui, start + Duration::from_secs(1))
        );
        assert_eq!(calls.press.count(), 1);

        ui.global::<Poster>().set_folded(false);
        assert!(
            frame_loop.frame(
                &ui,
                start + Duration::from_secs(20)
            )
        );
        assert_eq!(calls.press.last_delta(), 0.0);
    }

    /// 播放页盖住之后海报不再画,换成流动背景在画;收起回来时钟不跳。
    #[test]
    fn the_play_page_takes_over_from_the_poster() {
        let (ui, mut frame_loop, calls, start) =
            playing_poster();

        open_play_page(&ui);
        assert!(
            frame_loop
                .frame(&ui, start + Duration::from_secs(5))
        );
        assert_eq!(calls.press.count(), 1);
        assert_eq!(calls.flow.count(), 1);

        ui.global::<Shell>().set_play_page_open(false);
        frame_loop
            .frame(&ui, start + Duration::from_secs(9));
        assert_eq!(calls.press.count(), 2);
        assert_eq!(calls.press.last_delta(), 0.0);
        assert_eq!(calls.flow.count(), 1);
    }

    /// 静止的海报换了颜色、尺寸或指针:照新的画一次,画完接着静止。
    #[test]
    fn a_still_poster_repaints_only_when_its_inputs_change()
    {
        let (ui, mut frame_loop, _, calls) = setup();
        open_poster(&ui);
        let poster = ui.global::<Poster>();
        let at = idle();
        frame_loop.frame(&ui, at);
        assert!(!frame_loop.frame(&ui, at));
        assert_eq!(calls.press.count(), 1);

        let theme = ui.global::<Theme>();
        theme.set_dark(!theme.get_dark());
        assert!(!frame_loop.frame(&ui, at));
        assert_eq!(calls.press.count(), 2, "换了颜色");

        let mut layout = poster.get_layout();
        layout.width += 100.0;
        poster.set_layout(layout);
        assert!(!frame_loop.frame(&ui, at));
        assert_eq!(calls.press.count(), 3, "换了尺寸");

        poster.set_pointer_x(12.0);
        poster.set_pointer_y(34.0);
        poster.set_pointer_in(true);
        assert!(!frame_loop.frame(&ui, at));
        assert_eq!(calls.press.count(), 4, "指针进来了");
        assert_eq!(calls.pointer.get(), Some([12.0, 34.0]));

        assert!(!frame_loop.frame(&ui, at));
        assert_eq!(calls.press.count(), 4, "没变还在画");
    }

    /// 新封面的浓度等海报看得见才取走,而且只交一次。
    #[test]
    fn ink_waits_until_the_poster_is_on_screen() {
        let (ui, mut frame_loop, _, calls) = setup();
        open_poster(&ui);
        frame_loop.frame(&ui, Instant::now());
        ui.global::<Poster>().set_folded(true);
        frame_loop.feeds.ink.replace(&ui, vec![7]);
        frame_loop.frame(&ui, Instant::now());
        assert!(calls.inks.borrow().is_empty());

        ui.global::<Poster>().set_folded(false);
        frame_loop.frame(&ui, idle());
        frame_loop.frame(&ui, idle());
        assert_eq!(*calls.inks.borrow(), [vec![7]]);
    }

    /// 还画不出图时不许停帧,哪怕没在放歌、早过了活跃期。
    #[test]
    fn a_blank_canvas_keeps_frames_coming() {
        let (ui, mut frame_loop, _, calls) = setup();
        open_poster(&ui);
        calls.press.blank.set(true);
        assert!(frame_loop.frame(&ui, idle()));
        assert!(frame_loop.frame(&ui, idle()));
        calls.press.blank.set(false);
        assert!(!frame_loop.frame(&ui, idle()));

        open_play_page(&ui);
        calls.flow.blank.set(true);
        frame_loop.frame(&ui, idle());
        assert!(frame_loop.frame(&ui, idle()));
        calls.flow.blank.set(false);
        assert!(!frame_loop.frame(&ui, idle()));
    }

    // ── 播放页的流动背景 ──

    /// 没在放歌时换封面:渐变没走完就一直画,走完就停。
    #[test]
    fn the_flow_finishes_its_cover_change_while_paused() {
        let (ui, mut frame_loop, _, calls) = setup();
        open_play_page(&ui);
        frame_loop.frame(&ui, idle());
        assert!(!frame_loop.frame(&ui, idle()));

        frame_loop.feeds.cover.clear(&ui);
        calls.flow.settling.set(true);
        let at = idle();
        assert!(frame_loop.frame(&ui, at));
        assert_eq!(calls.flow_cover.get(), 1);
        assert!(frame_loop.frame(&ui, at));

        calls.flow.settling.set(false);
        let end = at + Duration::from_secs(5);
        frame_loop.frame(&ui, end);
        let painted = calls.flow.count();
        assert!(!frame_loop.frame(&ui, end));
        assert_eq!(calls.flow.count(), painted);
    }

    /// 换歌时封面异步到达:定格中的循环被叫醒,3D 场景与流动背景都收到新封面。
    #[test]
    fn a_cover_arriving_while_frozen_reaches_both_canvases()
    {
        let (ui, mut frame_loop, pace, calls) = setup();
        ui.global::<Player>().set_has_track(true);
        ui.global::<Shell>().set_play_page_open(true);
        frame_loop.frame(&ui, Instant::now());
        let later = idle();
        frame_loop.frame(&ui, later);
        assert!(!frame_loop.frame(&ui, later));
        let scenes = calls.scene.get();

        // 封面到了:它经 pace 放行一小段,循环在那一段里把封面交出去。
        frame_loop.feeds.cover.replace(
            &ui,
            std::sync::Arc::new(VizCover {
                width: 1,
                height: 1,
                rgba: vec![0; 4],
            }),
        );
        assert!(
            pace.live(Instant::now()),
            "封面到了没叫醒循环"
        );
        assert!(frame_loop.frame(&ui, Instant::now()));

        assert!(calls.scene.get() > scenes);
        assert_eq!(
            calls.scene_cover.get(),
            2,
            "新封面没交到场景手上"
        );
        assert_eq!(
            calls.flow_cover.get(),
            2,
            "新封面没交到流动背景手上"
        );
    }

    /// 暂停定格之后换版式:封面一路画到新位置上,到了就停。
    #[test]
    fn a_frozen_scene_follows_the_cover_to_its_new_place() {
        let (ui, mut frame_loop, _, calls) = setup();
        open_play_page(&ui);
        let later = idle();
        frame_loop.frame(&ui, later);
        frame_loop.frame(&ui, later);
        assert!(!frame_loop.frame(&ui, later));
        calls.placements.borrow_mut().clear();

        let path =
            [0.30, 0.24, 0.13].map(|x| CoverPlacement {
                x,
                y: 0.4,
                side: 0.3,
            });
        for at in path {
            ui.global::<Viz>().set_placement(at);
            assert!(
                frame_loop.frame(&ui, later),
                "画了新的一帧就要再一帧让它上屏"
            );
        }
        assert!(
            !frame_loop.frame(&ui, later),
            "封面到位了还在要帧"
        );

        let drawn: Vec<f32> = calls
            .placements
            .borrow()
            .iter()
            .map(|at| at.x)
            .collect();
        assert_eq!(drawn, [0.30, 0.24, 0.13]);
    }

    /// 纹理还没就绪(渲染器交回空图)时不许停帧,哪怕已经定格 ——
    /// 冻在空图上,那块画面就永远是空的(首帧冻结那一类 bug)。
    #[test]
    fn a_texture_that_is_not_ready_keeps_frames_coming() {
        let (ui, mut frame_loop, _, calls) = setup();
        calls.blank.set(true);
        open_play_page(&ui);

        assert!(
            frame_loop.frame(&ui, idle()),
            "点云纹理还没到手,不该停帧"
        );

        calls.blank.set(false);
        frame_loop.frame(&ui, idle());
        assert!(
            !frame_loop.frame(&ui, idle()),
            "纹理到手之后该停下"
        );
    }
}

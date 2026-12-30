use core::time::Duration;
use std::cell::{Cell, RefCell};

use api::settings::AmbientStop;
use similar_asserts::assert_eq;

use super::*;
use crate::runtime::pace::{self, AMBIENT_IDLE};
use crate::viz::CoverUpdate;

/// 效果自己铺满底时流动背景怎么停、怎么接回来。
mod grounds;
/// 化字什么时候画、收到什么歌词。
mod words;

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

/// 场景有一次画时收到的、与字有关的那几样。
struct Shot {
    time: f32,
    position_ms: i64,
    still: bool,
    /// 这一次给了整份歌词的话,就是那一份。
    verses: Option<Vec<VizVerse>>,
    /// 这一次给了节奏的话,它有几段;还没听出来是 0 段。
    passages: Option<usize>,
    /// 给的节奏是接着同一首歌的。
    refines: bool,
    presence: f32,
}

/// 三块画面各被调了几次、最后收到什么。
#[derive(Default)]
struct Calls {
    scene: Cell<usize>,
    /// 场景交回空图(纹理还没就绪)的模式。
    blank: Cell<bool>,
    /// 场景说自己还没收住的模式。
    settling: Cell<bool>,
    shots: RefCell<Vec<Shot>>,
    /// 场景每一次画时封面摆在哪。
    placements: RefCell<Vec<VizPlacement>>,
    /// 场景每一次画时收到的:封面动作的代号,与有没有远近图。
    depths: RefCell<Vec<(u8, bool)>>,
    /// 场景与流动背景最近一次收到的封面动作,见 [`cover_code`]。
    scene_cover: Cell<u8>,
    flow_cover: Cell<u8>,
    /// 流动背景最近一次换封面是不是直接到位。
    flow_still: Cell<bool>,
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
    ) -> Option<Painted> {
        let calls = &self.0;
        calls.scene.set(calls.scene.get() + 1);
        calls.scene_cover.set(cover_code(&controls.cover));
        calls.depths.borrow_mut().push((
            cover_code(&controls.cover),
            matches!(controls.depth, DepthUpdate::Show(_)),
        ));
        calls
            .placements
            .borrow_mut()
            .push(controls.placement);
        calls.shots.borrow_mut().push(Shot {
            time: controls.time,
            position_ms: controls.position_ms,
            still: controls.still,
            verses: match &controls.lyrics {
                VizLyrics::Unchanged => None,
                VizLyrics::Show(verses) => {
                    Some(verses.to_vec())
                }
            },
            passages: match &controls.rhythm {
                VizRhythm::Unchanged => None,
                VizRhythm::Show(all) => Some(
                    all.as_ref().map_or(0, |all| all.len()),
                ),
                VizRhythm::Refine(all) => Some(all.len()),
            },
            refines: matches!(
                controls.rhythm,
                VizRhythm::Refine(_)
            ),
            presence: controls.words.presence,
        });
        Some(Painted {
            image: if calls.blank.get() {
                slint::Image::default()
            } else {
                drawn()
            },
            settling: calls.settling.get(),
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

    fn flow(&mut self, controls: &FlowControls) -> Painted {
        let calls = &self.0;
        calls.flow_cover.set(cover_code(&controls.cover));
        calls.flow_still.set(controls.still);
        calls.flow.paint(controls.delta)
    }
}

/// 登录、停在首页的一扇无头窗口,外加它的帧驱动与节拍。
fn setup() -> (MainWindow, FrameLoop, Rc<Pace>, Rc<Calls>) {
    i_slint_backend_testing::init_no_event_loop();
    let ui = MainWindow::new().expect("建不出主窗口");
    ui.global::<Session>().set_logged_in(true);
    viz::effect::tell_grounds(&ui);
    let pace = pace::bind(&ui);
    // bind 会读本机的设置文件;测试钉在默认值,不随开发机上存的值变。
    pace.set_stop(AmbientStop::default(), Instant::now());
    let calls = Rc::new(Calls::default());
    let frame_loop = FrameLoop::new(
        Box::new(Recorder(calls.clone())),
        pace.clone(),
        music::Feeds {
            audio: Some(audio::spectrum::Analyzer::new()),
            lyrics: music::LyricFeed::silent(),
            cover: music::CoverFeed::default(),
            ink: music::InkFeed::default(),
            rhythm: music::RhythmFeed::default(),
            debut: music::Debut::default(),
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
    assert_eq!(calls.scene.get(), rendered, "静止了还在渲");
}

/// 播放页开着、手上有歌。
fn open_play_page(ui: &MainWindow) {
    ui.global::<Player>().set_has_track(true);
    ui.global::<Shell>().set_play_page_open(true);
}

/// 同上,效果是封面实物:底下垫着流动背景。
fn open_sleeve_page(ui: &MainWindow) {
    open_play_page(ui);
    ui.global::<Viz>().set_viz_effect(1);
}

/// 随便一张封面。
fn some_cover() -> std::sync::Arc<VizCover> {
    std::sync::Arc::new(VizCover {
        width: 1,
        height: 1,
        rgba: vec![0; 4],
    })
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
        "摸了一下,场景该接着动"
    );
}

/// 播放页上一个定格时长没人碰:场景定格,不再要帧;活跃期内它一直在动。
#[test]
fn the_scene_stops_after_the_idle_limit() {
    let (ui, mut frame_loop, _, calls) = setup();
    open_sleeve_page(&ui);
    ui.global::<Player>().set_is_playing(true);

    frame_loop.frame(&ui, Instant::now());
    assert!(frame_loop.frame(&ui, Instant::now()));
    assert!(
        calls.scene.get() >= 2,
        "活跃期内场景每帧都该渲"
    );

    frame_loop.frame(&ui, idle());
    let frozen = calls.scene.get();
    let flowed = calls.flow.count();
    assert!(!frame_loop.frame(&ui, idle()));
    assert_eq!(
        calls.scene.get(),
        frozen,
        "定格了场景还在渲"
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
    assert!(!frame_loop.frame(&ui, after), "暂停了该定格");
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
fn playing_on_a_page_without_a_poster_asks_for_no_frames() {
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
        ui.global::<Poster>().get_painted().size().width,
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
    let (ui, mut frame_loop, calls, _) = playing_poster();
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
        frame_loop
            .frame(&ui, start + Duration::from_secs(20))
    );
    assert_eq!(calls.press.last_delta(), 0.0);
}

/// 播放页盖住之后海报不再画,换成流动背景在画;收起回来时钟不跳。
#[test]
fn the_play_page_takes_over_from_the_poster() {
    let (ui, mut frame_loop, calls, start) =
        playing_poster();

    open_sleeve_page(&ui);
    assert!(
        frame_loop
            .frame(&ui, start + Duration::from_secs(5))
    );
    assert_eq!(calls.press.count(), 1);
    assert_eq!(calls.flow.count(), 1);

    ui.global::<Shell>().set_play_page_open(false);
    frame_loop.frame(&ui, start + Duration::from_secs(9));
    assert_eq!(calls.press.count(), 2);
    assert_eq!(calls.press.last_delta(), 0.0);
    assert_eq!(calls.flow.count(), 1);
}

/// 静止的海报换了颜色、尺寸或指针:照新的画一次,画完接着静止。
#[test]
fn a_still_poster_repaints_only_when_its_inputs_change() {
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

    open_sleeve_page(&ui);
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
    open_sleeve_page(&ui);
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
fn a_cover_arriving_while_frozen_reaches_both_canvases() {
    let (ui, mut frame_loop, pace, calls) = setup();
    open_sleeve_page(&ui);
    frame_loop.frame(&ui, Instant::now());
    let later = idle();
    frame_loop.frame(&ui, later);
    assert!(!frame_loop.frame(&ui, later));
    let scenes = calls.scene.get();

    // 封面到了:它经 pace 放行一小段,循环在那一段里把封面交出去。
    frame_loop.feeds.cover.replace(&ui, some_cover());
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

    let path = [0.30, 0.24, 0.13].map(|x| CoverPlacement {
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
        "场景的纹理还没到手,不该停帧"
    );

    calls.blank.set(false);
    frame_loop.frame(&ui, idle());
    assert!(
        !frame_loop.frame(&ui, idle()),
        "纹理到手之后该停下"
    );
}

/// 选中走进封面,`https://cdn/1.jpg` 那张封面刚有着落。
fn enter_the_cover(
    ui: &MainWindow,
    frame_loop: &mut FrameLoop,
) {
    open_play_page(ui);
    ui.global::<Viz>().set_viz_effect(3);
    frame_loop.feeds.cover.came_from("https://cdn/1.jpg");
}

/// 眼下这张封面的远近图取到了。
fn deliver_depth(ui: &MainWindow, frame_loop: &FrameLoop) {
    let (turn, _) = frame_loop
        .feeds
        .cover
        .origin()
        .expect("刚摆上一张封面");
    depth::tests::deliver(&frame_loop.depth, ui, turn);
}

/// 远近图到了:定格着也补画一帧交给场景,交一次就没了。封面先到,它才轮得上。
#[test]
fn a_depth_map_reaches_the_frozen_scene_once() {
    let (ui, mut frame_loop, _, calls) = setup();
    enter_the_cover(&ui, &mut frame_loop);
    frame_loop.feeds.cover.replace(&ui, some_cover());
    let later = idle();
    frame_loop.frame(&ui, later);
    // 换封面放行的那一小段过去之后。
    let later = later + Duration::from_secs(5);
    frame_loop.frame(&ui, later);
    assert!(!frame_loop.frame(&ui, later));
    calls.depths.borrow_mut().clear();

    deliver_depth(&ui, &frame_loop);
    assert!(frame_loop.frame(&ui, later));
    frame_loop.frame(&ui, later);

    let seen = calls.depths.borrow().clone();
    assert_eq!(seen.first(), Some(&(0, true)));
    assert!(seen[1..].iter().all(|(_, depth)| !depth));
}

/// 取到了还没交出去就换了歌:上一张的远近图不跟着新封面走。
#[test]
fn a_depth_map_never_outlives_its_cover() {
    let (ui, mut frame_loop, _, calls) = setup();
    enter_the_cover(&ui, &mut frame_loop);
    frame_loop.frame(&ui, Instant::now());
    deliver_depth(&ui, &frame_loop);

    frame_loop.feeds.cover.clear(&ui);
    frame_loop.frame(&ui, Instant::now());

    let seen = calls.depths.borrow().clone();
    assert_eq!(seen.last(), Some(&(1, false)));
}

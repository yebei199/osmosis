//! 按需渲染的节拍(#153,`docs/adr/0035`):渲染循环什么时候要下一帧,以及
//! 不经 Slint 属性就改了画面的那些到达怎么叫醒它。
//!
//! 两半:
//! - **每帧的需求** [`Demand`]:渲染器交回「我还在过渡 / 我有东西没画完」(`busy`,
//!   无条件要下一帧)与「我有常驻的环境动效」(`ambient`,只在活跃期内要)。
//! - **活跃期** [`Pace`]:放歌时,用户最近一次输入起一个停止时间([`AMBIENT_IDLE`] 是默认值)
//!   之内算活跃;没在放歌时,暂停、输入、换歌换封面都只放行 [`SETTLE`]。过了就定格。
//!
//! 唤醒只有三个入口,全是 `Shell` 上的回调:`user-input`(`.slint` 的输入探针喊)、
//! `settle` 与 `wake`(Rust 侧经 [`settle`] / [`wake`] 喊)。上一代按需渲染败在
//! 「每个动效各发明一套冻结与唤醒」,这里把唤醒收成一处,谁改了画面谁就走这一处。

use core::time::Duration;
use std::cell::Cell;
use std::rc::Rc;

use slint::ComponentHandle;
use web_time::Instant;

use api::settings::{
    AMBIENT_STOP_DEFAULT_MINUTES, AmbientStop,
};

use crate::{MainWindow, Shell};

/// 默认的动效停止时间:连续这么久没有用户输入,常驻的环境动效就定格。
/// 设置页能改(见 [`Pace::set_stop`])。
pub const AMBIENT_IDLE: Duration = Duration::from_secs(
    AMBIENT_STOP_DEFAULT_MINUTES as u64 * 60,
);

/// 短放行的长度:换歌换封面、暂停、暂停中的一次输入。要盖住换封面的渐变(点云与海报
/// 0.9 秒、流动背景 1.1 秒)与纹理上传,也要盖住拖动松手后的动作:1.5 秒时封套回弹与点云惯性都已衰到千分之一以下。
pub const SETTLE: Duration = Duration::from_millis(1500);

/// 一帧里渲染器交回的需求。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Demand {
    /// 无论活不活跃都要下一帧:这一帧刚换了图(差一帧才上屏)、过渡还没走完、
    /// 纹理还没就绪、还有封面没传完。都是有尽头的。
    pub busy: bool,
    /// 画面里有常驻的环境动效,活跃期内要一直动下去。
    pub ambient: bool,
}

impl Demand {
    /// 要不要下一帧。
    pub fn next_frame(self, live: bool) -> bool {
        self.busy || (live && self.ambient)
    }
}

/// 环境动效此刻该不该动。放歌时看停止时间(或一直动),没在放歌时只看短放行。
fn ambient_live(
    playing: bool,
    never_stops: bool,
    now: Instant,
    idle_until: Instant,
    brief_until: Instant,
) -> bool {
    if playing {
        never_stops || now < idle_until
    } else {
        now < brief_until
    }
}

/// 活跃期的截止时刻。渲染循环与 `Shell` 的三个回调共享同一份。
#[derive(Debug)]
pub struct Pace {
    /// 放歌时活到什么时候。
    live_until: Cell<Instant>,
    /// 没在放歌时活到什么时候。
    brief_until: Cell<Instant>,
    playing: Cell<bool>,
    /// 一次输入之后活多久。
    idle: Cell<Duration>,
    /// 放歌时不按无操作时间停(设置页「一直动」)。
    never_stops: Cell<bool>,
}

impl Pace {
    /// 开局算一次输入:首屏的动效先走一段,首帧不冻在还没就绪的纹理上。
    pub fn new(now: Instant) -> Self {
        Self {
            live_until: Cell::new(now + AMBIENT_IDLE),
            brief_until: Cell::new(now + SETTLE),
            playing: Cell::new(false),
            idle: Cell::new(AMBIENT_IDLE),
            never_stops: Cell::new(false),
        }
    }

    /// 换停止时间,当场生效:活跃期从 `now` 起按新值重算,改短也照缩。
    /// [`AmbientStop::Never`] 时跟着播放走。
    pub fn set_stop(
        &self,
        stop: AmbientStop,
        now: Instant,
    ) {
        let idle = stop.idle().unwrap_or(AMBIENT_IDLE);
        self.idle.set(idle);
        self.never_stops.set(stop == AmbientStop::Never);
        self.live_until.set(now + idle);
    }

    /// 每帧报一次放没放歌。刚停下时放行 [`SETTLE`] 收住画面。
    ///
    /// 恢复播放不续停止时间:换歌加载时也会停一下再放,续了的话连着放歌就永远到不了点。
    pub fn set_playing(&self, playing: bool, now: Instant) {
        if self.playing.replace(playing) && !playing {
            self.settle(now);
        }
    }

    /// 用户动了:放歌时从 `now` 起再活一个停止时间,没在放歌时只放行一小段。
    pub fn touch(&self, now: Instant) {
        extend(&self.live_until, now + self.idle.get());
        extend(&self.brief_until, now + SETTLE);
    }

    /// 状态变了、要一小段过渡:放行到 `now + SETTLE`,不缩短已有的活跃期。
    pub fn settle(&self, now: Instant) {
        extend(&self.live_until, now + SETTLE);
        extend(&self.brief_until, now + SETTLE);
    }

    /// `now` 还在活跃期内吗。
    pub fn live(&self, now: Instant) -> bool {
        ambient_live(
            self.playing.get(),
            self.never_stops.get(),
            now,
            self.live_until.get(),
            self.brief_until.get(),
        )
    }
}

/// 截止时刻只往后推,不缩短。
fn extend(deadline: &Cell<Instant>, until: Instant) {
    if until > deadline.get() {
        deadline.set(until);
    }
}

/// 把 `Shell` 的三个回调接到一份 [`Pace`] 上,交回它给渲染循环读。
///
/// 三个回调都顺手请求一次重绘:活跃期只有在有帧的时候才被读到。
pub fn bind(ui: &MainWindow) -> Rc<Pace> {
    let pace = Rc::new(Pace::new(Instant::now()));
    bind_stop(ui, &pace);
    let redraw = {
        let weak = ui.as_weak();
        move || {
            if let Some(ui) = weak.upgrade() {
                ui.window().request_redraw();
            }
        }
    };
    let shell = ui.global::<Shell>();
    {
        let (pace, redraw) = (pace.clone(), redraw.clone());
        shell.on_user_input(move || {
            pace.touch(Instant::now());
            redraw();
        });
    }
    {
        let (pace, redraw) = (pace.clone(), redraw.clone());
        shell.on_settle(move || {
            pace.settle(Instant::now());
            redraw();
        });
    }
    shell.on_wake(redraw);
    pace
}

/// 设置页的「动效停止时间」:启动时从 `api::settings` 恢复,改了就生效并落盘。
/// 界面上是分钟数,0 表示一直动。
fn bind_stop(ui: &MainWindow, pace: &Rc<Pace>) {
    let chosen = api::settings::load().ambient_stop;
    pace.set_stop(chosen, Instant::now());
    ui.global::<Shell>().set_ambient_stop_minutes(
        i32::from(u16::from(chosen)),
    );
    let (weak, pace) = (ui.as_weak(), pace.clone());
    ui.global::<Shell>().on_ambient_stop_chosen(
        move |minutes| {
            let Ok(minutes) = u64::try_from(minutes) else {
                return;
            };
            let stop = AmbientStop::from_minutes(minutes);
            pace.set_stop(stop, Instant::now());
            if let Some(ui) = weak.upgrade() {
                ui.global::<Shell>()
                    .set_ambient_stop_minutes(i32::from(
                        u16::from(stop),
                    ));
                ui.window().request_redraw();
            }
            api::settings::save(&api::settings::Settings {
                ambient_stop: stop,
                ..api::settings::load()
            });
        },
    );
}

/// 画面变了、只要一帧:缩略图到货这类。
pub fn wake(ui: &MainWindow) {
    ui.global::<Shell>().invoke_wake();
}

/// 状态变了、要一小段过渡:换歌、换封面。
pub fn settle(ui: &MainWindow) {
    ui.global::<Shell>().invoke_settle();
}

#[cfg(test)]
mod tests {
    use similar_asserts::assert_eq;

    use super::*;

    const MS: Duration = Duration::from_millis(1);

    /// 正在放歌的节拍。
    fn playing(now: Instant) -> Pace {
        let pace = Pace::new(now);
        pace.set_playing(true, now);
        pace
    }

    /// 开局那一刻算一次输入:首屏的动效先走,到了空闲时限才定格。
    #[test]
    fn a_fresh_pace_is_live_until_the_idle_limit() {
        let t0 = Instant::now();
        let pace = playing(t0);

        assert!(pace.live(t0));
        assert!(pace.live(t0 + AMBIENT_IDLE - MS));
        assert!(
            !pace.live(t0 + AMBIENT_IDLE),
            "整个定格时长没人碰,环境动效该定格了"
        );
    }

    /// 定格之后任何输入立即恢复,并且从那一刻起重新计满一个定格时长。
    #[test]
    fn user_input_revives_ambient_motion() {
        let t0 = Instant::now();
        let pace = playing(t0);
        let later = t0 + AMBIENT_IDLE * 3;
        assert!(!pace.live(later));

        pace.touch(later);

        assert!(pace.live(later));
        assert!(pace.live(later + AMBIENT_IDLE - MS));
        assert!(!pace.live(later + AMBIENT_IDLE));
    }

    const MINUTE: Duration = Duration::from_secs(60);

    fn stop(minutes: u64) -> AmbientStop {
        AmbientStop::from_minutes(minutes)
    }

    /// 默认值下,停在一小时整:前一毫秒还在动,后一毫秒已停。
    #[test]
    fn the_default_stops_after_an_hour() {
        let t0 = Instant::now();
        let pace = playing(t0);

        assert!(pace.live(t0 + MINUTE * 60 - MS));
        assert!(!pace.live(t0 + MINUTE * 60 + MS));
    }

    /// 已经停下的,改长之后从改的那一刻起按新值重新算。
    #[test]
    fn a_longer_stop_revives_from_the_change() {
        let t0 = Instant::now();
        let pace = playing(t0);
        pace.set_stop(stop(10), t0);
        let t1 = t0 + MINUTE * 20;
        assert!(!pace.live(t1));

        pace.set_stop(stop(180), t1);

        assert!(pace.live(t1 + MINUTE * 180 - MS));
        assert!(!pace.live(t1 + MINUTE * 180 + MS));
    }

    /// 正在动的,改短之后按新值停,旧的长活跃期不留着。
    #[test]
    fn a_shorter_stop_applies_at_once() {
        let t0 = Instant::now();
        let pace = playing(t0);
        pace.set_stop(stop(180), t0);
        let t1 = t0 + MINUTE * 30;

        pace.set_stop(stop(10), t1);

        assert!(pace.live(t1 + MINUTE * 10 - MS));
        assert!(!pace.live(t1 + MINUTE * 10 + MS));
        pace.touch(t1 + MINUTE * 40);
        assert!(!pace.live(t1 + MINUTE * 50 + MS));
    }

    /// 「一直动」放着歌就不停;改回分钟数又按时停。
    #[test]
    fn never_keeps_moving_while_playing() {
        let t0 = Instant::now();
        let pace = playing(t0);

        pace.set_stop(AmbientStop::Never, t0);
        assert!(pace.live(t0 + MINUTE * 1500));

        pace.set_stop(stop(10), t0);
        assert!(!pace.live(t0 + MINUTE * 10 + MS));
    }

    /// 暂停后再走一个 SETTLE 就停,两种模式一样。
    #[test]
    fn pausing_stops_after_the_settle() {
        for mode in [stop(60), AmbientStop::Never] {
            let t0 = Instant::now();
            let pace = playing(t0);
            pace.set_stop(mode, t0);
            let t1 = t0 + MINUTE;

            pace.set_playing(false, t1);
            // 之后每帧照样报「没在放」,不能把放行往后推。
            pace.set_playing(false, t1 + SETTLE - MS);

            assert!(
                pace.live(t1 + SETTLE - MS),
                "{mode:?}"
            );
            assert!(
                !pace.live(t1 + SETTLE + MS),
                "{mode:?}"
            );
        }
    }

    /// 暂停中拨弄画面只放行一小段,不续满停止时间。
    #[test]
    fn input_while_paused_only_grants_a_settle() {
        let t0 = Instant::now();
        let pace = Pace::new(t0);
        let t1 = t0 + MINUTE;
        assert!(!pace.live(t1));

        pace.touch(t1);

        assert!(pace.live(t1 + SETTLE - MS));
        assert!(!pace.live(t1 + SETTLE + MS));
    }

    /// 停止时间内恢复播放立即接着动。
    #[test]
    fn resuming_moves_at_once() {
        let t0 = Instant::now();
        let pace = playing(t0);
        pace.set_playing(false, t0 + MINUTE);
        let t1 = t0 + MINUTE * 5;
        assert!(!pace.live(t1));

        pace.set_playing(true, t1);

        assert!(pace.live(t1));
    }

    /// 换歌加载那一下的停与放不续停止时间。
    #[test]
    fn a_track_change_does_not_restart_the_stop_time() {
        let t0 = Instant::now();
        let pace = playing(t0);
        let t1 = t0 + MINUTE * 59;

        pace.set_playing(false, t1);
        pace.set_playing(true, t1 + MS);

        assert!(!pace.live(t0 + MINUTE * 60 + MS));
    }

    /// 放歌与否两条路各看各的截止时刻。
    #[test]
    fn the_rule_reads_the_deadline_that_matches_playback() {
        let t0 = Instant::now();
        let later = t0 + MINUTE;

        assert!(ambient_live(true, false, t0, later, t0));
        assert!(!ambient_live(
            true, false, later, later, t0
        ));
        assert!(ambient_live(true, true, later, t0, t0));
        assert!(!ambient_live(false, true, t0, later, t0));
        assert!(ambient_live(false, false, t0, t0, later));
    }

    /// 换歌换封面只放行一小段:走完过渡就定格,不当成一次完整的输入。
    #[test]
    fn a_state_change_only_grants_a_short_settle() {
        let t0 = Instant::now();
        let pace = playing(t0);
        let idle = t0 + AMBIENT_IDLE * 3;

        pace.settle(idle);

        assert!(pace.live(idle + SETTLE - MS));
        assert!(!pace.live(idle + SETTLE));
    }

    /// 活跃期里来一次换歌,不能把剩下的活跃期截短。
    #[test]
    fn a_state_change_never_shortens_a_live_window() {
        let t0 = Instant::now();
        let pace = playing(t0);

        pace.settle(t0);

        assert!(pace.live(t0 + AMBIENT_IDLE - MS));
    }

    /// 过渡中(busy)无论活不活跃都要下一帧;环境动效只在活跃期内要;
    /// 什么都没有就不要 —— 这是「静止零重绘」的那一格。
    #[test]
    fn demand_decides_the_next_frame() {
        let still = Demand::default();
        let ambient = Demand {
            busy: false,
            ambient: true,
        };
        let busy = Demand {
            busy: true,
            ambient: false,
        };

        assert_eq!(still.next_frame(true), false);
        assert_eq!(ambient.next_frame(true), true);
        assert_eq!(ambient.next_frame(false), false);
        assert_eq!(busy.next_frame(false), true);
    }

    /// 三个回调各自落到活跃期上:输入续一个停止时长,换歌只续一小段,wake 不动活跃期。
    #[test]
    fn the_shell_callbacks_drive_the_pace() {
        i_slint_backend_testing::init_no_event_loop();
        let ui = MainWindow::new().expect("建不出主窗口");
        let pace = bind(&ui);
        // bind 读的是本机设置文件,钉回默认。
        pace.set_stop(
            AmbientStop::default(),
            Instant::now(),
        );
        pace.set_playing(true, Instant::now());
        pace.live_until.set(Instant::now());
        pace.brief_until.set(Instant::now());

        wake(&ui);
        assert!(
            !pace.live(Instant::now()),
            "wake 只要一帧,不开活跃期"
        );

        settle(&ui);
        assert!(pace.live(Instant::now()));
        assert!(!pace.live(Instant::now() + SETTLE * 2));

        ui.global::<Shell>().invoke_user_input();
        assert!(pace.live(Instant::now() + SETTLE * 2));
        assert!(
            !pace.live(Instant::now() + AMBIENT_IDLE * 2)
        );
    }
}

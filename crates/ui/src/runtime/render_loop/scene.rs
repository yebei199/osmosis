//! 播放页的场景什么时候画、照着什么画(`docs/adr/0035`、`docs/adr/0047`)。
//!
//! 动着的时候逐帧画。停着的时候只补画:屏上那帧照着画的输入([`Look`])变了哪一样才画一帧。

use std::sync::Arc;

use web_time::Instant;

use crate::Viz;
use crate::music::{LyricFeed, VerseEdition};
use crate::viz::effect;
use crate::*;

use super::canvas::PATIENCE;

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

/// 按下暂停之后读到的位置还会往前挪一点(一帧的间隔、声卡里剩的那截)。差得比这多才是跳转。
const DRIFT_MS: u64 = 200;

/// 歌放到哪,换句是飞过去还是直接到位。
struct Playhead {
    at_ms: i64,
    still: bool,
}

impl Default for Playhead {
    /// 一打开就停着的话没有哪一句正飞到一半,直接到位。
    fn default() -> Self {
        Self {
            at_ms: 0,
            still: true,
        }
    }
}

impl Playhead {
    /// 暂停就停在按下那一刻,飞到一半的留在半路;其间跳转或换了歌词,没有「半路」可接,直接到位。
    fn follow(
        &mut self,
        position: i64,
        playing: bool,
        ambient: bool,
        replaced: bool,
    ) {
        if playing {
            self.at_ms = position;
            self.still = !ambient;
            return;
        }
        let sought =
            position.abs_diff(self.at_ms) > DRIFT_MS;
        if sought {
            self.at_ms = position;
        }
        self.still |= sought || replaced;
    }
}

/// 屏上那帧照着画的输入。停着时哪一样变了就补画一帧。
#[derive(Clone, Copy, PartialEq)]
struct Look {
    size: slint::PhysicalSize,
    effect: i32,
    placement: VizPlacement,
    /// 只有把歌词画进场景的效果才有。
    words: Option<Wording>,
}

/// 画面里的字由什么定。
#[derive(Clone, Copy, PartialEq)]
struct Wording {
    stage: VizWordStage,
    edition: VerseEdition,
    /// 已经开始、已经结束了几句:换句与进间奏都会动它。
    passed: (usize, usize),
    /// 没在放歌时位置只会因为跳转而变。
    paused_at: Option<i64>,
    still: bool,
}

/// 这一帧要画:照着什么画,画面此刻在不在动。
pub(super) struct Cue {
    look: Look,
    moving: bool,
}

/// 一帧场景要的东西里,由渲染循环取来的几样。前两样与流动背景分着用。
pub(super) struct Taken {
    pub(super) audio: [u8; VIZ_AUDIO_BYTES],
    pub(super) cover: CoverUpdate,
    pub(super) depth: DepthUpdate,
    /// 在放的是哪一首,与它的节奏;还没听出来是 `None`。
    pub(super) song: slint::SharedString,
    pub(super) rhythm: Option<Arc<[VizStretch]>>,
}

/// 场景的跨帧状态。
#[derive(Default)]
pub(super) struct Scene {
    clock: VizClock,
    head: Playhead,
    /// 屏上那帧照着哪份输入画的;还没有图是 `None`。
    shown: Option<Look>,
    /// 交给场景的是哪一份歌词。
    given: Option<VerseEdition>,
    /// 交给场景的是哪一首的哪一份节奏。
    song: slint::SharedString,
    beat: Option<Arc<[VizStretch]>>,
    settling: bool,
    /// 连着几帧交不出图了。
    blanks: u32,
}

impl Scene {
    /// 看不见了:停表。
    pub(super) fn rest(&mut self) {
        self.clock.last = None;
    }

    /// 这一帧要不要画。`live`:在活跃期内;`news`:有封面或远近图在等人取。
    pub(super) fn due(
        &mut self,
        ui: &MainWindow,
        lyrics: &LyricFeed,
        playing: bool,
        live: bool,
        news: bool,
    ) -> Option<Cue> {
        let viz = ui.global::<Viz>();
        let worded = effect::sings(viz.get_viz_effect());
        // 「动态效果」关着,画歌词的那两个只换句,不逐帧动。
        let ambient = live
            && (!worded
                || ui.global::<Shell>().get_motion_on());
        let edition =
            lyrics.edition(viz.get_translation_on());
        self.head.follow(
            lyrics.position_ms().unwrap_or_default(),
            playing,
            ambient,
            self.given != Some(edition),
        );
        let look = Look {
            size: ui.window().size(),
            effect: viz.get_viz_effect(),
            placement: placement(&viz),
            words: worded.then(|| Wording {
                stage: word_stage(&viz),
                edition,
                passed: lyrics.passed(self.head.at_ms),
                paused_at: (!playing)
                    .then_some(self.head.at_ms),
                still: self.head.still,
            }),
        };
        // 换封面、弹回要走完,哪怕活跃期先到了头。
        let moving = ambient || self.settling;
        if !moving {
            self.clock.last = None;
        }
        (moving || news || self.shown != Some(look))
            .then_some(Cue { look, moving })
    }

    /// 画一帧,交回要不要下一帧。画出来了就要再一帧让它上屏。
    pub(super) fn paint(
        &mut self,
        ui: &MainWindow,
        painter: &mut dyn Painter,
        lyrics: &LyricFeed,
        cue: Cue,
        taken: Taken,
        now: Instant,
    ) -> bool {
        let Cue { look, moving } = cue;
        if moving {
            self.clock.advance(now);
        }
        let viz = ui.global::<Viz>();
        let Some(painted) = painter.scene(
            &VizControls {
                time: self.clock.time,
                position_ms: self.head.at_ms,
                still: self.head.still,
                audio: taken.audio,
                cover: taken.cover,
                depth: taken.depth,
                pointer: pointer(&viz),
                effect: look.effect,
                lyrics: self.hand_over(
                    lyrics,
                    viz.get_translation_on(),
                ),
                rhythm: self
                    .hand_beat(taken.song, taken.rhythm),
                placement: look.placement,
                words: word_stage(&viz),
            },
            look.size.width,
            look.size.height,
        ) else {
            return false;
        };
        let busy = self.painted(look, &painted);
        viz.set_viz_scene(painted.image);
        busy
    }

    /// 换了一份歌词才整份交出去。
    fn hand_over(
        &mut self,
        lyrics: &LyricFeed,
        glossed: bool,
    ) -> VizLyrics {
        let edition = lyrics.edition(glossed);
        if self.given.replace(edition) == Some(edition) {
            VizLyrics::Unchanged
        } else {
            VizLyrics::Show(lyrics.verses(glossed))
        }
    }

    /// 换了一份节奏才整份交出去,说清是换了歌还是同一首听得更全了。
    fn hand_beat(
        &mut self,
        song: slint::SharedString,
        heard: Option<Arc<[VizStretch]>>,
    ) -> VizRhythm {
        let continues = self.song == song;
        self.song = song;
        let same = match (&self.beat, &heard) {
            (Some(given), Some(heard)) => {
                Arc::ptr_eq(given, heard)
            }
            (None, None) => true,
            _ => false,
        };
        if same {
            return VizRhythm::Unchanged;
        }
        self.beat.clone_from(&heard);
        match heard {
            Some(heard) if continues => {
                VizRhythm::Refine(heard)
            }
            heard => VizRhythm::Show(heard),
        }
    }

    /// 记下画出来的结果。交不出图的话等 [`PATIENCE`] 帧,再不行就等别的原因来的帧。
    fn painted(
        &mut self,
        look: Look,
        painted: &Painted,
    ) -> bool {
        let blank = painted.image.size().width == 0;
        self.shown = (!blank).then_some(look);
        self.settling = painted.settling;
        self.blanks =
            if blank { self.blanks + 1 } else { 0 };
        self.blanks < PATIENCE
    }
}

/// 界面此刻要把封面摆在哪、多大。
fn placement(viz: &Viz<'_>) -> VizPlacement {
    let CoverPlacement { x, y, side } = viz.get_placement();
    VizPlacement { x, y, side }
}

/// 界面此刻要把字摆在哪、多大、显几成。
fn word_stage(viz: &Viz<'_>) -> VizWordStage {
    let WordStage {
        line_y,
        size,
        gloss_size,
        width,
        presence,
        top,
        bottom,
        next_y,
        open,
    } = viz.get_word_stage();
    VizWordStage {
        line_y,
        size,
        gloss_size,
        width,
        presence,
        top,
        bottom,
        next_y,
        open,
    }
}

fn pointer(viz: &Viz<'_>) -> VizPointer {
    VizPointer {
        x: viz.get_viz_pointer_x(),
        y: viz.get_viz_pointer_y(),
        down: viz.get_viz_pointer_down(),
        active: viz.get_viz_pointer_active(),
    }
}

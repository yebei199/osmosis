//! 一块整面画布什么时候画、走了多久。海报与流动背景共用。

use web_time::Instant;

use crate::Painted;
use crate::runtime::pace::{Demand, Pace};

/// 连着这么多帧交不出图就不再为它要帧:多半是导入永久失败了,一直等下去手机会满帧发热。
/// 别的原因来的帧照样再试。
pub(super) const PATIENCE: u32 = 120;

/// 一块整面画布(海报、流动背景)什么时候画、走了多久。`I` 是它照着画的那份输入。
///
/// 该画的只有四种:放着歌且在活跃期内;没在放歌、上一帧说还没收住;输入变了;
/// 手上还没有图。其余时候画面停着,时钟也停着。
pub(super) struct Canvas<I> {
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
    pub(super) fn due(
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
    pub(super) fn painted(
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
    pub(super) fn rest(&mut self) {
        self.last = None;
    }
}

//! 镜头的走法:一段开唱前走进封面里,每唱一句再往里一步,唱完退回来。
//! 只看歌放到哪,暂停、跳转都不用另外处理。长度的单位是半个窗高,原点在窗口中心,y 朝上。

use bevy::math::Vec2;

use crate::curve::smoothstep;
use crate::lyric::script::Section;

/// 一句提前多久从远处浮上来,秒。镜头的那一步与它同时起。
pub(super) const LEAD: f32 = 0.42;
/// 一段唱完时镜头往里走了多远;刚走进去时走了多远。1 是走到封面最近处的跟前。
const REACH: f32 = 0.4;
const DOORSTEP: f32 = 0.08;
/// 远近换成移动的快慢:最远处也动这么多,最近处再多动这么多。与着色器的同名常量一致。
const FAR: f32 = 0.3125;
const SPAN: f32 = 0.6875;
/// 铺满整窗时比窗口再大一点,镜头晃的时候不露边。
const COVERING: f32 = 1.04;

/// 没有歌词的歌:一趟走进去再退出来要多久,秒。
const STROLL: f32 = 48.0;

/// 镜头走到哪了。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Walk {
    /// 0 是看着整张封面,1 是封面铺满整窗。
    pub inside: f32,
    pub push: f32,
}

/// 动效停着时镜头停在这儿。
const PARKED: Walk = Walk {
    inside: 1.0,
    push: DOORSTEP,
};

impl Walk {
    fn deeper(inside: f32, steps: f32) -> Self {
        Self {
            inside,
            push: inside
                * (DOORSTEP + (REACH - DOORSTEP) * steps),
        }
    }
}

/// 歌放到第 `t` 秒时镜头在哪。`presence` 是字有多显:展开整栏歌词时镜头跟着字一起退回来。
pub(super) fn walk(
    sections: &[Section],
    t: f32,
    still: bool,
    presence: f32,
) -> Walk {
    if sections.is_empty() {
        return if still { PARKED } else { stroll(t) };
    }
    let walk =
        if still { PARKED } else { singing(sections, t) };
    Walk {
        inside: walk.inside * presence,
        push: walk.push * presence,
    }
}

/// 两段挨得近时前一段还没退完后一段已经在走,取走得深的,中间不断。
pub(super) fn singing(
    sections: &[Section],
    t: f32,
) -> Walk {
    sections.iter().map(|section| visit(section, t)).fold(
        Walk::default(),
        |a, b| Walk {
            inside: a.inside.max(b.inside),
            push: a.push.max(b.push),
        },
    )
}

fn visit(section: &Section, t: f32) -> Walk {
    let stays = &section.stays;
    let [Some(first), Some(last)] =
        [stays.first(), stays.last()]
    else {
        return Walk::default();
    };
    let into =
        smoothstep(first.from - 2.4, first.from + 0.3, t);
    let out = if section.ends {
        smoothstep(last.to - 0.1, last.to + 2.5, t)
    } else {
        0.0
    };
    let taken: f32 = stays
        .iter()
        .map(|stay| {
            smoothstep(stay.from - LEAD, stay.from + 0.9, t)
        })
        .sum();
    Walk::deeper(
        into * (1.0 - out),
        taken / stays.len() as f32,
    )
}

/// 没有歌词:先看一会儿整张封面,慢慢走进去,再退出来,一趟接一趟。
fn stroll(t: f32) -> Walk {
    let t = t.rem_euclid(STROLL);
    let into = smoothstep(6.0, 18.0, t);
    let out = smoothstep(34.0, 46.0, t);
    Walk::deeper(
        into * (1.0 - out),
        smoothstep(6.0, 34.0, t),
    )
}

/// 封面摆成什么样。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pose {
    pub walk: Walk,
    /// 封面中心在窗口的哪儿,半边长多少。
    pub centre: Vec2,
    pub half: f32,
    /// 对着封面的哪一点看,单位是封面的半边长。
    pub focus: Vec2,
}

impl Pose {
    /// 间奏时照界面说的摆在 `centre`、半边长 `framed`,走进去就铺满整窗,对着 `focus` 看。
    pub(super) fn new(
        walk: Walk,
        aspect: f32,
        (centre, framed): (Vec2, f32),
        focus: Vec2,
    ) -> Self {
        let full = aspect.max(1.0) * COVERING;
        let half = framed + (full - framed) * walk.inside;
        // 铺满之后窗口只看得到封面的一部分:对着前景看,又不露出封面的边。
        let slack = (Vec2::ONE
            - Vec2::new(aspect, 1.0) / half)
            .max(Vec2::ZERO);
        Self {
            walk,
            centre: centre * (1.0 - walk.inside),
            half,
            focus: focus.clamp(-slack, slack) * walk.inside,
        }
    }

    /// 窗口上的一点,隔着远近为 `deep` 的那一层看过去,落在封面的哪儿:-1..1,y 朝上。
    /// 与着色器里沿视线找的是同一条式子,不算晃动。
    pub(super) fn through(
        &self,
        at: Vec2,
        deep: f32,
    ) -> Vec2 {
        let nearer =
            1.0 - self.walk.push * (FAR + SPAN * deep);
        self.focus + (at - self.centre) / self.half * nearer
    }
}

#[cfg(test)]
mod tests;

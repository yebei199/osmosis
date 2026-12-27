//! 封面的色相 → 深浅两套主题下的一整套颜色(`theme.slint` 的 `ToneSet`)。
//!
//! 对比度靠构造保证:先定底,再让字从中意的明度往黑或白走,走到够为止。底都定得
//! 离那个尽头足够远,所以一定走得到 —— 与封面是什么颜色无关(docs/adr/0044 规则 3)。
//! 黄绿单独取明度等取舍移植自 Twilight Echo 的 `echo_kit.rs`(Apache-2.0,见 NOTICE)。

use slint::Color;

use super::palette::{Hue, linear};
use crate::{Tone, ToneSet};

type Rgb = [u8; 3];

const BLACK: Rgb = [0; 3];
const WHITE: Rgb = [255; 3];

/// 正文与按钮上的字(WCAG AA)。
const TEXT: f64 = 4.5;
/// 一块实底与它周围分得开(WCAG 1.4.11)。
const SHAPE: f64 = 3.0;

/// 只找到一个色相时,配色用它的邻色。
const COMPANION: f64 = 40.0;

/// 一套主题里与封面无关的那几样。中性底与 `theme.slint` 的 window / surface / raised
/// 手工对齐。
struct Scheme {
    dark: bool,
    grounds: [Rgb; 3],
    /// 选中的淡底有多浓。
    wash: f64,
}

const LIGHT: Scheme = Scheme {
    dark: false,
    grounds: [[0xf4, 0xf4, 0xf6], WHITE, WHITE],
    wash: 0.10,
};

const DARK: Scheme = Scheme {
    dark: true,
    grounds: [
        [0x14, 0x15, 0x17],
        [0x1c, 0x1d, 0x20],
        [0x23, 0x24, 0x28],
    ],
    wash: 0.14,
};

/// 描边有多浓,两套主题相同。
const LINE: f64 = 0.45;

/// 一张封面的颜色。没有色相(灰封面)就是 `None`,由界面退回兜底的绿。
pub fn tones_of(hues: &[Hue]) -> Option<ToneSet> {
    let lead = *hues.first()?;
    let mate = hues
        .get(1)
        .copied()
        .unwrap_or_else(|| lead.turned(COMPANION));
    Some(duotone(lead, mate))
}

/// 双色印刷的两种颜色定出的一整套:`lead` 铺底,`mate` 印网点。
pub fn duotone(lead: Hue, mate: Hue) -> ToneSet {
    ToneSet {
        tinted: true,
        light: tone(lead, mate, &LIGHT),
        dark: tone(lead, mate, &DARK),
    }
}

fn tone(lead: Hue, mate: Hue, scheme: &Scheme) -> Tone {
    with_accents(poster(lead, mate, scheme), lead, scheme)
}

/// 海报:深底浅字,第二种颜色印网点、做主按钮,像双色印刷。
///
/// 底色在 `field`、`glow`、`deep` 之间流动,字对三种都要够:着色器只取它们的凸组合,
/// 亮不过其中最亮的那一种。
fn poster(lead: Hue, mate: Hue, scheme: &Scheme) -> Tone {
    let depth = if scheme.dark { 0.36 } else { 0.43 };
    let chroma = if scheme.dark { 0.125 } else { 0.145 };
    let shadow = lead.in_shadow();
    // 底对白字留足 7:1、5:1,浅色的字往白走就一定够得着
    let ground = |hue| {
        Ink(hue, depth, chroma)
            .darkened_until(&[WHITE], 7.0)
    };
    let field = ground(shadow);
    let glow = ground(mate.in_shadow());
    // 彩度照样要满,由色域去收:压暗又收彩就成了黑
    let deep = Ink(shadow, depth - 0.12, chroma).rgb();
    let grounds = [field, glow, deep];
    let soft = Ink(shadow, depth + 0.08, chroma * 0.85)
        .darkened_until(&[WHITE], 5.0);
    // 黄与绿压到别的颜色那么深就成了土色,网点要再亮一档
    let lift = if mate.is_sunny() { 0.40 } else { 0.28 };
    let solid = Ink(mate, 0.90, 0.10)
        .lightened_until(&grounds, TEXT);
    Tone {
        field: opaque(field),
        glow: opaque(glow),
        deep: opaque(deep),
        field_text: opaque(
            Ink(lead, 0.98, 0.012).lightened_until(
                &[field, glow, deep, soft],
                TEXT,
            ),
        ),
        field_dim: opaque(
            Ink(lead, 0.84, 0.045)
                .lightened_until(&grounds, TEXT),
        ),
        field_soft: opaque(soft),
        solid: opaque(solid),
        solid_text: opaque(
            Ink(shadow, 0.26, 0.09)
                .darkened_until(&[solid], TEXT),
        ),
        print: opaque(Ink(mate, depth + lift, 0.17).rgb()),
        ..Tone::default()
    }
}

/// 补上中性底上用的那五样。
fn with_accents(
    poster: Tone,
    lead: Hue,
    scheme: &Scheme,
) -> Tone {
    let (accent, accent_text) = accent_pair(lead, scheme);
    // 选中的那一行垫着淡底,在放的歌名压在它上面也要读得清
    let washed = scheme
        .grounds
        .map(|ground| over(accent, scheme.wash, ground));
    let under = [scheme.grounds, washed].concat();
    let ink = if scheme.dark {
        Ink(lead, 0.80, 0.13).lightened_until(&under, TEXT)
    } else {
        Ink(lead, 0.54, 0.13).darkened_until(&under, TEXT)
    };
    Tone {
        accent: opaque(accent),
        accent_text: opaque(accent_text),
        accent_ink: opaque(ink),
        accent_wash: translucent(accent, scheme.wash),
        accent_line: translucent(accent, LINE),
        ..poster
    }
}

/// 中性底上的实底,与压在它上面的字。
fn accent_pair(lead: Hue, scheme: &Scheme) -> (Rgb, Rgb) {
    let dark_text = |accent: Rgb| {
        Ink(lead, 0.25, 0.05)
            .darkened_until(&[accent], TEXT)
    };
    if scheme.dark {
        let lightness =
            if lead.is_sunny() { 0.82 } else { 0.76 };
        let accent = Ink(lead, lightness, 0.13)
            .lightened_until(&scheme.grounds, SHAPE);
        return (accent, dark_text(accent));
    }
    if lead.is_sunny() {
        // 黄绿压到能托白字就成了橄榄色,停在刚好看得见的地方,配深字
        let accent = Ink(lead, 0.68, 0.15)
            .darkened_until(&scheme.grounds, SHAPE);
        return (accent, dark_text(accent));
    }
    let accent = Ink(lead, 0.56, 0.15)
        .darkened_until(&[WHITE], TEXT);
    let text = Ink(lead, 0.985, 0.01)
        .lightened_until(&[accent], TEXT);
    (accent, text)
}

/// 一种墨:色相、OkLab 明度、想要的彩度(屏幕显示不出时自动收)。
#[derive(Clone, Copy)]
struct Ink(Hue, f64, f64);

impl Ink {
    /// 一步走多少明度。
    const STEP: f64 = 0.005;

    /// 往黑走,直到与每一种底的对比度都够。
    fn darkened_until(
        self,
        grounds: &[Rgb],
        ratio: f64,
    ) -> Rgb {
        self.walk(-Self::STEP, grounds, ratio)
    }

    /// 往白走,直到与每一种底的对比度都够。
    fn lightened_until(
        self,
        grounds: &[Rgb],
        ratio: f64,
    ) -> Rgb {
        self.walk(Self::STEP, grounds, ratio)
    }

    /// 对比度按落到 8 位之后的颜色算,屏幕上看到的就是量过的那个。
    fn walk(
        self,
        step: f64,
        grounds: &[Rgb],
        ratio: f64,
    ) -> Rgb {
        let Self(hue, mut lightness, chroma) = self;
        while (0.0..=1.0).contains(&lightness) {
            let rgb = Self(hue, lightness, chroma).rgb();
            if grounds.iter().all(|ground| {
                contrast(rgb, *ground) >= ratio
            }) {
                return rgb;
            }
            lightness += step;
        }
        if step < 0.0 { BLACK } else { WHITE }
    }

    /// 落到 sRGB。超出色域只收彩度,色相与明度不变。
    fn rgb(self) -> Rgb {
        let Self(hue, lightness, chroma) = self;
        let (sin, cos) =
            hue.degrees().to_radians().sin_cos();
        let at = |chroma: f64| {
            linear_rgb(
                lightness,
                cos * chroma,
                sin * chroma,
            )
        };
        let shown = |rgb: [f64; 3]| {
            rgb.iter()
                .all(|v| (-0.0005..=1.0005).contains(v))
        };
        if shown(at(chroma)) {
            return at(chroma).map(encoded);
        }
        let (mut fits, mut spills) = (0.0, chroma);
        for _ in 0..12 {
            let middle = (fits + spills) / 2.0;
            if shown(at(middle)) {
                fits = middle;
            } else {
                spills = middle;
            }
        }
        at(fits).map(encoded)
    }
}

/// OkLab → 线性 sRGB,可能落在色域外。
fn linear_rgb(l: f64, a: f64, b: f64) -> [f64; 3] {
    let long =
        (l + 0.396_337_777_4 * a + 0.215_803_757_3 * b)
            .powi(3);
    let medium =
        (l - 0.105_561_345_8 * a - 0.063_854_172_8 * b)
            .powi(3);
    let short =
        (l - 0.089_484_177_5 * a - 1.291_485_548_0 * b)
            .powi(3);
    [
        4.076_741_662_1 * long - 3.307_711_591_3 * medium
            + 0.230_969_929_2 * short,
        -1.268_438_004_6 * long + 2.609_757_401_1 * medium
            - 0.341_319_396_5 * short,
        -0.004_196_086_3 * long - 0.703_418_614_7 * medium
            + 1.707_614_701_0 * short,
    ]
}

/// 线性光强 → sRGB 一个通道。
fn encoded(linear: f64) -> u8 {
    let v = linear.clamp(0.0, 1.0);
    let v = if v <= 0.003_130_8 {
        12.92 * v
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    (v * 255.0).round() as u8
}

/// WCAG 2 的对比度。
fn contrast(x: Rgb, y: Rgb) -> f64 {
    let luminance = |rgb: Rgb| {
        let [r, g, b] = rgb.map(linear);
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let (x, y) = (luminance(x), luminance(y));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// 半透明的 `top` 叠在 `ground` 上看到的颜色。
fn over(top: Rgb, alpha: f64, ground: Rgb) -> Rgb {
    std::array::from_fn(|i| {
        (f64::from(top[i]) * alpha
            + f64::from(ground[i]) * (1.0 - alpha))
            .round() as u8
    })
}

fn opaque([r, g, b]: Rgb) -> Color {
    Color::from_rgb_u8(r, g, b)
}

fn translucent([r, g, b]: Rgb, alpha: f64) -> Color {
    let alpha = (alpha * 255.0).round() as u8;
    Color::from_argb_u8(alpha, r, g, b)
}

#[cfg(test)]
mod tests {
    use super::super::palette::hues_of;
    // 逐个点名:`BLACK`、`WHITE` 与被测模块里的同名常量不是一回事
    use super::super::palette::swatches::{
        BLACK, CLEAR, DEEP_BLUE, GREY, NEON_GREEN,
        NEON_PINK, RED, SIDE, WHITE, YELLOW, stripes,
    };
    use super::*;

    /// WCAG 2.x 的相对亮度与对比度,照规范原文另写一份,不用被测的那份。
    fn wcag(x: Color, y: Color) -> f64 {
        fn channel(c: u8) -> f64 {
            let c = f64::from(c) / 255.0;
            if c <= 0.039_28 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }
        fn luminance(c: Color) -> f64 {
            0.2126 * channel(c.red())
                + 0.7152 * channel(c.green())
                + 0.0722 * channel(c.blue())
        }
        let (x, y) = (luminance(x), luminance(y));
        let (light, dark) =
            if x > y { (x, y) } else { (y, x) };
        (light + 0.05) / (dark + 0.05)
    }

    fn neutral(dark: bool) -> [Color; 3] {
        let hex = |v: u32| {
            Color::from_argb_encoded(0xff00_0000 | v)
        };
        if dark {
            [hex(0x141517), hex(0x1c1d20), hex(0x232428)]
        } else {
            [hex(0xf4f4f6), hex(0xffffff), hex(0xffffff)]
        }
    }

    #[track_caller]
    fn assert_readable(
        tone: &Tone,
        dark: bool,
        what: &str,
    ) {
        let grounds = [tone.field, tone.glow, tone.deep];
        let mut pairs = vec![
            (
                "主字压次要按钮",
                tone.field_text,
                tone.field_soft,
            ),
            ("主按钮的字", tone.solid_text, tone.solid),
            ("实底上的字", tone.accent_text, tone.accent),
        ];
        pairs.extend(neutral(dark).map(|ground| {
            ("中性底上的字", tone.accent_ink, ground)
        }));
        // 底在三种颜色之间流动,流到哪一种字都要读得清
        for ground in grounds {
            pairs.extend([
                ("主字压海报底", tone.field_text, ground),
                ("次要字压海报底", tone.field_dim, ground),
            ]);
        }
        for (pair, text, ground) in pairs {
            let ratio = wcag(text, ground);
            assert!(
                ratio >= 4.5,
                "{what} dark={dark} {pair}: {ratio}"
            );
        }
        for ground in grounds {
            let apart = wcag(tone.solid, ground);
            assert!(
                apart >= 3.0,
                "{what} dark={dark} 主按钮融进了海报底: {apart}"
            );
        }
        // 播放条铺的是深色那一档的暗部,开着的图标与放过的网点压在它上面(theme.slint 的 `strip`)
        if dark {
            let lit = wcag(tone.accent_ink, tone.deep);
            assert!(
                lit >= 4.5,
                "{what} 条上的强调色: {lit}"
            );
        }
        let white = Color::from_rgb_u8(255, 255, 255);
        let glow = wcag(tone.glow, white);
        assert!(
            glow >= 7.0,
            "{what} dark={dark} 亮的那种底太亮: {glow}"
        );
        // 暗的那种:看得出比底暗,又还是一种颜色,不是黑
        assert!(
            wcag(tone.deep, white)
                > 1.15 * wcag(tone.field, white),
            "{what} dark={dark} 暗部与底分不开"
        );
        let channels = [
            tone.deep.red(),
            tone.deep.green(),
            tone.deep.blue(),
        ];
        let spread = channels
            .iter()
            .max()
            .copied()
            .unwrap_or(0)
            - channels.iter().min().copied().unwrap_or(0);
        assert!(
            spread >= 24,
            "{what} dark={dark} 暗部发黑: {channels:?}"
        );
    }

    fn cover(colors: &[[u8; 4]]) -> Option<ToneSet> {
        tones_of(&hues_of(&stripes(colors), SIDE, SIDE))
    }

    #[test]
    fn every_coloured_cover_stays_readable() {
        let covers: [(&str, &[[u8; 4]]); 7] = [
            ("纯黄", &[YELLOW]),
            ("霓虹绿", &[NEON_GREEN]),
            ("霓虹粉", &[NEON_PINK]),
            ("深蓝", &[DEEP_BLUE]),
            ("双色", &[RED, DEEP_BLUE]),
            (
                "两种都是黄绿",
                &[[255, 200, 0, 255], NEON_GREEN],
            ),
            ("三色", &[RED, NEON_GREEN, DEEP_BLUE]),
        ];
        for (name, colors) in covers {
            let tones =
                cover(colors).unwrap_or_else(|| {
                    panic!("{name}没取到色")
                });
            assert!(tones.tinted);
            assert_readable(&tones.light, false, name);
            assert_readable(&tones.dark, true, name);
        }
    }

    /// 配色只看色相,所以把色相走一整圈就是走遍了所有封面。
    #[test]
    fn every_hue_stays_readable() {
        for lead in 0..360 {
            for turn in [45, 120, 180, 240, 315] {
                let hues = [lead, lead + turn]
                    .map(|deg| Hue::new(f64::from(deg)));
                let tones = tones_of(&hues)
                    .expect("有色相就该有颜色");
                let name = format!("{lead}° 配 +{turn}°");
                assert_readable(&tones.light, false, &name);
                assert_readable(&tones.dark, true, &name);
            }
        }
    }

    #[test]
    fn a_colourless_cover_has_no_tones() {
        for color in [GREY, BLACK, WHITE, CLEAR] {
            assert!(cover(&[color]).is_none(), "{color:?}");
        }
    }

    /// 黄封面的海报底是棕,不是橄榄:红比绿多出一截。
    #[test]
    fn a_yellow_poster_is_brown_not_olive() {
        let tones = cover(&[YELLOW]).expect("黄是有颜色的");
        for field in [tones.light.field, tones.dark.field] {
            assert!(
                f64::from(field.red())
                    > 1.4 * f64::from(field.green()),
                "{field:?}"
            );
        }
    }

    /// 海报底用占得最多的那个色相,网点与流动的亮色用第二个。
    #[test]
    fn the_strongest_hue_makes_the_field() {
        let tone = cover(&[DEEP_BLUE, DEEP_BLUE, RED])
            .expect("有颜色")
            .light;
        assert!(tone.field.blue() > tone.field.red());
        assert!(tone.print.red() > tone.print.blue());
        assert!(tone.glow.red() > tone.glow.blue());
        assert!(tone.deep.blue() > tone.deep.red());
    }
}

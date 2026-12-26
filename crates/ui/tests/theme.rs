//! 色板的对比度。无头跑,与 controls.rs 同一套路。
//!
//! 这些断言盖的是**眼睛盖不住的那一类错**:深浅两套里同一对前景/背景,人只会
//! 逐屏看自己想得到的那几处,而算术不会漏。本文件的由来正是漏掉的那两处 ——
//! `accent-text` 在浅色下压浅底(整排控制键消失),以及播放页的深字压深底
//! (歌名 1.23:1)。两次都是改完很久才被看见的。
//!
//! 判据取 WCAG AA 的 4.5:1(正文)。大字本可放宽到 3:1,但这里不分大小 ——
//! 一个色板 token 会被用在多大的字上,不由色板决定。
//!
//! **盖不住什么,先说清楚:**
//!
//! - **派生色**。界面上不少颜色是 `accent.darker(0.4)` / `overlay.with-alpha(..)`
//!   这样现算的(HoverButton 的三态底就是),而这里只读得到色板上那些具名 token。
//!   派生那一档仍然只能靠眼睛。
//! - **半透明叠在什么上**。`surface.with-alpha(0.67)` 的实际观感取决于它压着谁,
//!   而那由布局决定,不由色板决定。毛玻璃例外:它按「背后什么颜色都可能」量。
//! - **好不好看**。4.5:1 只保证读得出来。

use ui::{MainWindow, Theme};

use i_slint_backend_testing as testing;
use slint::ComponentHandle;

/// WCAG 的相对亮度。
fn luminance(c: slint::Color) -> f32 {
    let channel = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(c.red())
        + 0.7152 * channel(c.green())
        + 0.0722 * channel(c.blue())
}

/// 半透明的前景叠在背景上之后的颜色(沉浸层的弱字是带 alpha 的白)。
fn over(
    fg: slint::Color,
    bg: slint::Color,
) -> slint::Color {
    let a = f32::from(fg.alpha()) / 255.0;
    let mix = |f: u8, b: u8| {
        (f32::from(f) * a + f32::from(b) * (1.0 - a))
            .round() as u8
    };
    slint::Color::from_rgb_u8(
        mix(fg.red(), bg.red()),
        mix(fg.green(), bg.green()),
        mix(fg.blue(), bg.blue()),
    )
}

/// WCAG 的对比度,1.0 到 21.0。前景带 alpha 时先叠到背景上。
fn contrast(fg: slint::Color, bg: slint::Color) -> f32 {
    let (a, b) = (luminance(over(fg, bg)), luminance(bg));
    let (hi, lo) = if a > b { (a, b) } else { (b, a) };
    (hi + 0.05) / (lo + 0.05)
}

/// WCAG AA 对正文的要求。
const AA: f32 = 4.5;

/// 一对前景/背景,以及它在界面上是什么,要求多少。
struct Pair {
    what: &'static str,
    min: f32,
    fg: fn(&Theme) -> slint::Color,
    bg: fn(&Theme) -> slint::Color,
}

/// 建一个窗口。
///
/// `init_no_event_loop` 在**同一条线程里只能调一次**(第二次报
/// `platform already initialized`),所以一条测试只建一个窗口,深浅两套靠
/// 拨 `dark` 切 —— 色板那些 `out` 属性都是它的绑定,拨完当场重算。
fn window() -> MainWindow {
    testing::init_no_event_loop();
    MainWindow::new().expect("建不出主窗口")
}

/// 把一组配对在深浅两套下各量一遍,有不达标的就全部报出来。
#[track_caller]
fn assert_legible(ui: &MainWindow, pairs: &[Pair]) {
    let mut bad = Vec::new();
    for dark in [true, false] {
        ui.global::<Theme>().set_dark(dark);
        let theme = ui.global::<Theme>();
        let which = if dark { "深色" } else { "浅色" };
        for p in pairs {
            let ratio =
                contrast((p.fg)(&theme), (p.bg)(&theme));
            if ratio < p.min {
                bad.push(format!(
                    "{which}下「{}」只有 {ratio:.2}:1,要 {}:1",
                    p.what, p.min
                ));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// **常驻界面的字在两套主题下都读得出来。**
///
/// 会翻的前景压会翻的背景,两边各翻各的 —— 一边对了不代表另一边对。
/// 浅色下整排控制键消失过一次,就是这么来的:那个 token 深色下恰好同值。
#[test]
fn chrome_text_is_legible_in_both_themes() {
    let pairs = [
        Pair {
            min: AA,
            what: "主字 / 音乐页底",
            fg: |t| t.get_text(),
            bg: |t| t.get_base(),
        },
        Pair {
            min: AA,
            what: "主字 / 卡片面",
            fg: |t| t.get_text(),
            bg: |t| t.get_surface(),
        },
        Pair {
            min: AA,
            what: "弱字 / 音乐页底",
            fg: |t| t.get_text_dim(),
            bg: |t| t.get_base(),
        },
        Pair {
            min: AA,
            what: "弱字 / 卡片面",
            fg: |t| t.get_text_dim(),
            bg: |t| t.get_surface(),
        },
        Pair {
            // 绿色 accent 的明度远高于琥珀,近白字压上去只有约 1.9:1,
            // 所以 accent-text 反转成了深墨(docs/adr/0023)。这对就是那次
            // 反转的守卫:再把它改回浅字,这里当场红。
            min: AA,
            what: "强调实底上的字 / 强调底",
            fg: |t| t.get_accent_text(),
            bg: |t| t.get_accent(),
        },
        Pair {
            min: AA,
            what: "控制键图标 / 卡片面",
            fg: |t| t.get_accent_ink(),
            bg: |t| t.get_surface(),
        },
        Pair {
            min: AA,
            what: "在放那一行的歌名 / 浮起的表面",
            fg: |t| t.get_accent_ink(),
            bg: |t| t.get_raised(),
        },
    ];

    assert_legible(&window(), &pairs);
}

/// **沉浸层的字不跟主题翻,所以两套下必须是同一个(合格的)值。**
///
/// 播放页那块底永远是深的(它托着粒子与封面),压在上面的字因此也得钉死。
/// 用会翻的 token 的话,浅色主题下就是深字压深底 —— 歌名曾经是 1.23:1。
#[test]
fn immersive_text_does_not_follow_the_theme() {
    let pairs = [
        Pair {
            min: AA,
            what: "歌名 / 沉浸底",
            fg: |t| t.get_immersive_text(),
            bg: |t| t.get_immersive(),
        },
        Pair {
            min: AA,
            what: "歌手与译文 / 沉浸底",
            fg: |t| t.get_immersive_dim(),
            bg: |t| t.get_immersive(),
        },
        Pair {
            min: AA,
            what: "加载提示 / 沉浸底",
            fg: |t| t.get_immersive_accent(),
            bg: |t| t.get_immersive(),
        },
        Pair {
            min: AA,
            what: "条上的歌手 / 沉浸层的控制条",
            fg: |t| t.get_immersive_dim(),
            bg: |t| t.get_immersive_raised(),
        },
    ];

    let ui = window();
    assert_legible(&ui, &pairs);

    // 光是"两边都合格"还不够:两边取值必须**相同**。不同就说明它跟着主题
    // 翻了,而那正是要禁的事 —— 底是钉死的,字跟着翻迟早翻到底色那一侧去。
    for (what, get) in [
        (
            "immersive",
            (|t: &Theme| t.get_immersive())
                as fn(&Theme) -> slint::Color,
        ),
        ("immersive-raised", |t| t.get_immersive_raised()),
        ("immersive-text", |t| t.get_immersive_text()),
        ("immersive-dim", |t| t.get_immersive_dim()),
        ("immersive-faint", |t| t.get_immersive_faint()),
        ("immersive-accent", |t| t.get_immersive_accent()),
        ("immersive-line", |t| t.get_immersive_line()),
    ] {
        ui.global::<Theme>().set_dark(true);
        let in_dark = get(&ui.global::<Theme>());
        ui.global::<Theme>().set_dark(false);
        let in_light = get(&ui.global::<Theme>());
        assert_eq!(
            in_dark, in_light,
            "{what} 两套主题下该是同一个值 —— 沉浸层不跟主题翻"
        );
    }
}

/// **最弱那一档字只做读数,判据 3:1。**
///
/// `text-faint` 只给时长、计数、日期这类有别的路径也读得到的数字用,从不单独承载
/// 意义(docs/design.md「颜色」),所以按 WCAG 对非正文的 3:1 量,而不是 4.5:1。
#[test]
fn the_faintest_text_is_legible() {
    let pairs = [Pair {
        what: "最弱字 / 内容面板",
        min: 3.0,
        fg: |t| t.get_text_faint(),
        bg: |t| t.get_base(),
    }];

    assert_legible(&window(), &pairs);
}

/// **没有封面可取色时，兜底那套绿自己也得读得出来。**
///
/// 封面那一路的配对由 `imagery/tone.rs` 的测试量；兜底写在 theme.slint 里，
/// 那边够不着，所以在这里量。
#[test]
fn the_fallback_poster_is_legible_in_both_themes() {
    let pairs = [
        Pair {
            what: "海报标题 / 海报底",
            min: AA,
            fg: |t| t.get_page().field_text,
            bg: |t| t.get_page().field,
        },
        Pair {
            what: "海报说明字 / 海报底",
            min: AA,
            fg: |t| t.get_page().field_dim,
            bg: |t| t.get_page().field,
        },
        Pair {
            what: "海报标题 / 海报底流到亮处",
            min: AA,
            fg: |t| t.get_page().field_text,
            bg: |t| t.get_page().glow,
        },
        Pair {
            what: "海报标题 / 海报底流到暗处",
            min: AA,
            fg: |t| t.get_page().field_text,
            bg: |t| t.get_page().deep,
        },
        Pair {
            what: "海报说明字 / 海报底流到亮处",
            min: AA,
            fg: |t| t.get_page().field_dim,
            bg: |t| t.get_page().glow,
        },
        Pair {
            what: "海报说明字 / 海报底流到暗处",
            min: AA,
            fg: |t| t.get_page().field_dim,
            bg: |t| t.get_page().deep,
        },
        Pair {
            what: "次按钮的字 / 次按钮的底",
            min: AA,
            fg: |t| t.get_page().field_text,
            bg: |t| t.get_page().field_soft,
        },
        Pair {
            what: "主按钮的字 / 主按钮的底",
            min: AA,
            fg: |t| t.get_page().solid_text,
            bg: |t| t.get_page().solid,
        },
        Pair {
            what: "播放条上的强调字 / 播放条",
            min: AA,
            fg: |t| t.get_playing().accent_ink,
            bg: |t| t.get_raised(),
        },
    ];

    assert_legible(&window(), &pairs);
}

/// 切歌只换播放条与播放页的颜色，正在看的那一页不动(docs/adr/0044 规则 1)。
#[test]
fn the_playing_cover_never_recolours_the_page() {
    let ui = window();
    let theme = ui.global::<Theme>();
    let before = theme.get_page();
    let red = slint::Color::from_rgb_u8(200, 30, 30);
    let tone = ui::Tone {
        accent: red,
        accent_ink: red,
        ..ui::Tone::default()
    };
    theme.set_playing_tones(ui::ToneSet {
        tinted: true,
        light: tone.clone(),
        dark: tone,
    });

    assert_eq!(theme.get_playing().accent, red);
    assert_eq!(theme.get_immersive_accent(), red);
    assert_eq!(theme.get_page(), before);
    assert_eq!(theme.get_accent(), before.accent);
}

/// 几张封面定出来的海报底与强调色,深浅各一对。取自 `imagery/tone.rs` 的产出,
/// 色相绕一圈各挑一个,黄的两种都要:它的强调色最亮。
const COVERS: [(&str, [u32; 2], [u32; 2]); 5] = [
    ("红", [0x70170e, 0xffa191], [0x8e2318, 0xa8483b]),
    ("黄", [0x5e2f00, 0xd8bd51], [0x793e00, 0x7c6700]),
    ("绿", [0x004b1e, 0x90d281], [0x006129, 0x387729]),
    ("蓝", [0x1c377e, 0x9ebdff], [0x27489e, 0x4365b3]),
    ("紫", [0x5f1d5b, 0xed9ee5], [0x792975, 0x944c8f]),
];

/// 玻璃背后可能是什么:封面缩略图可以是任何颜色,取最极端的几种。
const BEHIND: [u32; 8] = [
    0x000000, 0xffffff, 0xff0000, 0x00ff00, 0x0000ff,
    0xffff00, 0x00ffff, 0xff00ff,
];

fn opaque(rgb: u32) -> slint::Color {
    slint::Color::from_argb_encoded(0xff00_0000 | rgb)
}

fn playing(cover: &([u32; 2], [u32; 2])) -> ui::ToneSet {
    let tone = |[field, ink]: [u32; 2]| ui::Tone {
        field: opaque(field),
        accent_ink: opaque(ink),
        ..ui::Tone::default()
    };
    ui::ToneSet {
        tinted: true,
        dark: tone(cover.0),
        light: tone(cover.1),
    }
}

/// 底下什么都可能滚过去的那几块玻璃此刻的颜色。
fn panes(
    ui: &MainWindow,
) -> [(&'static str, ui::GlassTone); 4] {
    let glass = ui.global::<ui::Glass>();
    [
        ("播放条", glass.get_bar()),
        ("抽屉", glass.get_drawer()),
        ("播放页的条", glass.get_immersive()),
        ("播放页的抽屉", glass.get_immersive_drawer()),
    ]
}

/// 一块玻璃压在 `behind` 上,把读不清的都列出来。上半截叠着一层反光,有它没它各量一遍。
fn illegible(
    tone: &ui::GlassTone,
    behind: slint::Color,
) -> Vec<String> {
    let bare = over(tone.fill, behind);
    let inks = &tone.inks;
    let mut bad = Vec::new();
    for ground in [bare, over(tone.sheen, bare)] {
        for (what, ink, min) in [
            ("主字", inks.text, AA),
            ("次要字", inks.dim, AA),
            ("亮着的图标", inks.accent_ink, 3.0),
        ] {
            let ratio = contrast(ink, ground);
            if ratio < min {
                bad.push(format!(
                    "背后 {behind:?}:{what}只有 {ratio:.2}:1"
                ));
            }
        }
    }
    bad
}

/// 每张封面、深浅两套主题各走一遍,`check` 交回读不清的那些。
#[track_caller]
fn assert_glass_legible(
    ui: &MainWindow,
    check: impl Fn() -> Vec<String>,
) {
    ui.global::<ui::Glass>().set_available(true);
    let mut bad = Vec::new();
    for (name, dark, light) in COVERS {
        ui.global::<Theme>()
            .set_playing_tones(playing(&(dark, light)));
        for theme in [true, false] {
            ui.global::<Theme>().set_dark(theme);
            bad.extend(check().into_iter().map(|line| {
                format!("{name}封面 深色={theme} {line}")
            }));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// **玻璃背后不管是什么颜色,条上的字与图标都读得出来。**
///
/// 比条高的整块颜色(歌单的方封面、二维码)糊开之后中间仍是原色,所以按原色量。
#[test]
fn glass_stays_legible_over_any_backdrop() {
    let ui = window();
    assert_glass_legible(&ui, || {
        panes(&ui)
            .iter()
            .flat_map(|(pane, tone)| {
                assert!(
                    tone.fill.alpha() < 255,
                    "{pane}不透明,就不是玻璃了"
                );
                BEHIND.iter().flat_map(move |behind| {
                    illegible(tone, opaque(*behind))
                        .into_iter()
                        .map(move |line| {
                            format!("{pane} {line}")
                        })
                })
            })
            .collect()
    });
}

/// 一条线上每 `period` 像素有 `lit` 像素是亮的,用标准差 `sigma` 的高斯糊开之后,最亮处
/// 剩原来的几分之几。逐像素加权求和,一段一段地算,不套公式。
fn brightest_after_blur(
    lit: f32,
    period: f32,
    sigma: f32,
) -> f32 {
    const STEP: f32 = 0.25;
    let reach = (sigma * 5.0 / STEP) as i32;
    let (mut hit, mut all) = (0.0, 0.0);
    // 中心放在亮的那一段正中,那里最亮
    for i in -reach..=reach {
        let x = i as f32 * STEP;
        let weight = (-x * x / (2.0 * sigma * sigma)).exp();
        all += weight;
        if (x + lit / 2.0).rem_euclid(period) < lit {
            hit += weight;
        }
    }
    hit / all
}

/// **条底下只有一行行的歌时,玻璃透得更多,字照样读得出来。**
///
/// 最坏的是一整列纯白(浅色主题下是纯黑)的缩略图。边长与行距从摆出来的列表上量:
/// 缩略图哪天放大了,这里就红。
#[test]
fn glass_over_rows_stays_legible_over_a_column_of_covers() {
    let ui = window();
    ui.global::<ui::Session>().set_logged_in(true);
    ui.global::<ui::Shell>().set_destination(3);
    crate::show_tracks(
        &ui,
        (0..4)
            .map(|i| crate::track_row(&i.to_string()))
            .collect(),
    );
    ui.global::<ui::Glass>().set_available(true);
    let sigma = ui.global::<ui::Glass>().get_blur();

    for width in [420.0, 1280.0] {
        ui.window().set_size(slint::LogicalSize::new(
            width, 900.0,
        ));
        testing::mock_elapsed_time(
            std::time::Duration::ZERO,
        );
        let covers: Vec<_> =
            testing::ElementHandle::find_by_element_id(
                &ui,
                "TrackList::cover-slot",
            )
            .collect();
        let side = covers[0].size().width;
        let pitch = covers[1].absolute_position().y
            - covers[0].absolute_position().y;
        assert!(pitch > side, "行距 {pitch} 缩略图 {side}");
        // 横着只有一列,竖着每行一张
        let share =
            brightest_after_blur(side, 10_000.0, sigma)
                * brightest_after_blur(side, pitch, sigma);

        assert_glass_legible(&ui, || {
            let tone = ui
                .global::<ui::Glass>()
                .get_bar_over_rows();
            let page = ui.global::<Theme>().get_base();
            assert!(
                tone.fill.alpha()
                    < ui.global::<ui::Glass>()
                        .get_bar()
                        .fill
                        .alpha(),
                "底下只有歌的时候该更透"
            );
            BEHIND
                .iter()
                .flat_map(|cover| {
                    let cover = slint::Color::from_argb_u8(
                        (share * 255.0).ceil() as u8,
                        opaque(*cover).red(),
                        opaque(*cover).green(),
                        opaque(*cover).blue(),
                    );
                    illegible(&tone, over(cover, page))
                })
                .collect()
        });
    }
}

/// 画不出背景模糊的端:底不透明,否则清晰的列表直接透上来,和条上的字叠在一起。
#[test]
fn glass_is_opaque_where_blur_is_unavailable() {
    let ui = window();
    ui.global::<ui::Glass>().set_available(false);
    for dark in [true, false] {
        ui.global::<Theme>().set_dark(dark);
        for (pane, tone) in panes(&ui) {
            assert_eq!(
                tone.fill.alpha(),
                255,
                "{pane} 深色={dark}"
            );
        }
    }
    assert_eq!(
        ui.global::<ui::Glass>()
            .get_bar_over_rows()
            .fill
            .alpha(),
        255
    );
    assert_eq!(ui.global::<ui::Glass>().get_blur(), 0.0);
}

/// 播放页那根条与抽屉属于沉浸层:换主题,底与上面的零件都不换颜色。
#[test]
fn the_immersive_glass_does_not_follow_the_theme() {
    let ui = window();
    ui.global::<ui::Glass>().set_available(true);
    let (_, dark, light) = COVERS[0];
    ui.global::<Theme>()
        .set_playing_tones(playing(&(dark, light)));
    ui.global::<Theme>().set_dark(true);
    let shown = || {
        let glass = ui.global::<ui::Glass>();
        (
            glass.get_immersive(),
            glass.get_immersive_drawer(),
        )
    };
    let before = shown();
    ui.global::<Theme>().set_dark(false);
    assert_eq!(shown(), before);
}

/// 出错提示那颗图标:压在它自己那一圈底上,也压在浮起的提示上,都要读得出来。
#[test]
fn the_danger_icon_is_legible_in_both_themes() {
    let pairs = [Pair {
        what: "出错图标 / 提示的底",
        min: 3.0,
        fg: |t| t.get_danger(),
        bg: |t| t.get_raised(),
    }];

    assert_legible(&window(), &pairs);
}

/// 副色板当实底用时(数字卡、分类图标),压在上面的字对每一种颜色都读得出来。
#[test]
fn ink_is_legible_on_every_hue() {
    use slint::Model as _;
    let ui = window();
    let theme = ui.global::<Theme>();
    for dark in [true, false] {
        theme.set_dark(dark);
        for (i, hue) in
            theme.get_hues_bright().iter().enumerate()
        {
            let ratio = contrast(theme.get_hues_ink(), hue);
            assert!(
                ratio >= AA,
                "第 {i} 种颜色上只有 {ratio:.2}:1"
            );
        }
    }
}

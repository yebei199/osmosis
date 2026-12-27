use similar_asserts::assert_eq;

use super::*;

const FONT: &[u8] = include_bytes!(
    "../../../../ui/fonts/desktop/osmosis-sans-700.ttf"
);
const SPEC: TypeSpec = TypeSpec {
    width_px: 1000.0,
    size_px: 80.0,
    gloss_px: 30.0,
};

/// 只有内嵌字体的一台,不看本机装了什么。
fn set(
    text: &str,
    gloss: Option<&str>,
    spec: TypeSpec,
) -> Setting {
    let mut typesetter = Typesetter::over(false);
    typesetter.embed(&[FONT]);
    typesetter.set(text, gloss, spec)
}

/// 一路墨迹的每一行字:(左, 右, 上, 下)。「国」四面有框,
/// 行内不会有空白的一排像素,空白就是行距。
fn rows(
    setting: &Setting,
    channel: usize,
) -> Vec<[usize; 4]> {
    let mut rows: Vec<[usize; 4]> = Vec::new();
    let width = setting.width as usize;
    for (y, line) in
        setting.mask.chunks_exact(width * 2).enumerate()
    {
        let inked: Vec<usize> = (0..width)
            .filter(|x| line[x * 2 + channel] > 110)
            .collect();
        let [Some(left), Some(right)] =
            [inked.first(), inked.last()]
        else {
            continue;
        };
        match rows.last_mut() {
            Some(row) if row[3] == y => {
                row[0] = row[0].min(*left);
                row[1] = row[1].max(right + 1);
                row[3] = y + 1;
            }
            _ => rows.push([*left, right + 1, y, y + 1]),
        }
    }
    rows
}

#[test]
fn the_mask_is_two_bytes_per_pixel() {
    let setting = set("国境", Some("Border"), SPEC);
    assert_eq!(
        setting.mask.len(),
        (setting.width * setting.height * 2) as usize
    );
}

/// 原文在 R、译文在 G,译文整个在原文下面。
#[test]
fn the_gloss_sits_below_the_words_in_its_own_channel() {
    let setting = set("国", Some("国"), SPEC);
    let words = rows(&setting, 0);
    let gloss = rows(&setting, 1);
    assert_eq!((words.len(), gloss.len()), (1, 1));
    assert!(gloss[0][2] > words[0][3]);
    let height = |row: [usize; 4]| row[3] - row[2];
    assert!(height(gloss[0]) < height(words[0]));

    let bare = set("国", None, SPEC);
    assert!(rows(&bare, 1).is_empty());
}

/// 原文、译文都左右居中,第一行的中线穿过第一行字的中间。
#[test]
fn lines_are_centred() {
    let setting = set("国国国", Some("国国国国国"), SPEC);
    let middle = setting.width as f32 / 2.0;
    for row in
        [rows(&setting, 0), rows(&setting, 1)].concat()
    {
        let centre = (row[0] + row[1]) as f32 / 2.0;
        assert!((centre - middle).abs() < 3.0, "{row:?}");
    }
    let first = rows(&setting, 0)[0];
    let centre = (first[2] + first[3]) as f32 / 2.0;
    let off = (centre - setting.first_line_y).abs();
    assert!(off < SPEC.size_px * 0.1, "{off}");
}

/// 一行放不下就折行,各行差不多长,不剩一个字吊在下面。
#[test]
fn a_long_verse_wraps_into_even_lines() {
    assert_eq!(
        rows(&set("国国国", None, SPEC), 0).len(),
        1
    );
    // 13 个字宽 1040,一行最多 12 个。
    let rows = rows(&set(&"国".repeat(13), None, SPEC), 0);
    assert_eq!(rows.len(), 2);
    let widths = [0, 1].map(|i| rows[i][1] - rows[i][0]);
    assert!(widths[0].abs_diff(widths[1]) < 100);
}

/// 行数封顶,再多就缩字号,左右不超出给的宽度。
#[test]
fn too_much_text_shrinks_instead_of_adding_lines() {
    let long = "国".repeat(80);
    let setting = set(&long, Some(&long), SPEC);
    let words = rows(&setting, 0);
    let gloss = rows(&setting, 1);
    assert_eq!((words.len(), gloss.len()), (2, 2));
    for row in [words, gloss].concat() {
        assert!(row[1] - row[0] <= 1000, "{row:?}");
    }
}

/// 没有地方可断的长词也不超宽。
#[test]
fn an_unbreakable_word_shrinks_to_fit() {
    let setting = set(&"m".repeat(60), None, SPEC);
    let rows = rows(&setting, 0);
    assert_eq!(rows.len(), 1);
    assert!(rows[0][1] - rows[0][0] <= 1000);
    assert!(rows[0][1] - rows[0][0] > 700);
}

/// 没有字、窗口还没量出大小:给一张建得出纹理的空图。
#[test]
fn nothing_to_set_gives_an_empty_page() {
    let flat = TypeSpec {
        width_px: 0.0,
        ..SPEC
    };
    let unknown = TypeSpec {
        width_px: f32::NAN,
        size_px: f32::NAN,
        gloss_px: f32::NAN,
    };
    for (text, spec) in
        [(" ", SPEC), ("国", flat), ("国", unknown)]
    {
        let setting = set(text, Some(""), spec);
        assert!(setting.width > 0 && setting.height > 0);
        assert!(setting.mask.iter().all(|ink| *ink == 0));
    }
}

/// 汉字取日文字形,除非文字是韩文。
#[test]
fn han_follows_japanese_unless_the_text_is_korean() {
    let first = |text, wide| {
        let own = ["Own".to_owned()];
        families(&own, Tongue::of(text), wide)[0]
            .clone()
            .into_owned()
    };
    let jp = FontFamilyName::named("Noto Sans CJK JP");
    let kr = FontFamilyName::named("Noto Sans CJK KR");
    let own = FontFamilyName::named("Own");
    assert_eq!(first("直す", true), jp);
    assert_eq!(first("爱", true), jp);
    assert_eq!(first("사랑 愛", true), kr);
    assert_eq!(first("Love", false), own);
}

#[test]
fn wide_letters_are_told_from_latin() {
    let text = "愛 is 愛、だ";
    let spans: Vec<_> = wide_spans(text)
        .into_iter()
        .map(|span| &text[span])
        .collect();
    assert_eq!(spans.as_slice(), &["愛", "愛、だ"]);
}

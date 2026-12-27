use similar_asserts::assert_eq;

use super::*;

/// 8×4 的一张:原文墨在 (2, 1) 到 (6, 3),别处全是译文。
fn setting() -> Setting {
    let mask = (0..32)
        .flat_map(|i| {
            let (x, y) = (i % 8, i / 8);
            let inside =
                (2..6).contains(&x) && (1..3).contains(&y);
            if inside { [255, 0] } else { [0, 200] }
        })
        .collect();
    Setting {
        width: 8,
        height: 4,
        mask,
        first_line_y: 2.0,
    }
}

/// 四周留了空,里面一个像素不差。
#[test]
fn padding_moves_the_page_without_changing_it() {
    let (size, mask) = padded(&setting(), 3);
    assert_eq!(size, UVec2::new(14, 10));
    assert_eq!(mask.len(), 14 * 10 * 2);
    let source = setting().mask;
    for y in 0..10_usize {
        for x in 0..14_usize {
            let at = (y * 14 + x) * 2;
            let inside =
                (3..11).contains(&x) && (3..7).contains(&y);
            let expected = if inside {
                let from = ((y - 3) * 8 + x - 3) * 2;
                [source[from], source[from + 1]]
            } else {
                [0, 0]
            };
            assert_eq!([mask[at], mask[at + 1]], expected);
        }
    }
}

/// 包围盒只认原文的墨;没有墨就是整张。
#[test]
fn only_the_words_count_as_ink() {
    assert_eq!(
        words(&setting(), 3),
        Rect::new(5.0, 4.0, 9.0, 6.0)
    );
    let bare = Setting {
        mask: vec![0; 64],
        ..setting()
    };
    assert_eq!(
        words(&bare, 0),
        Rect::new(0.0, 0.0, 8.0, 4.0)
    );
}

/// 半宽半高按半个窗高算;译文那截不把留的空算进去。
#[test]
fn a_block_is_measured_against_the_window() {
    let sheet = Sheet {
        size: Vec2::new(600.0, 300.0),
        words: Rect::new(100.0, 100.0, 500.0, 160.0),
        em: 80.0,
        margin: 80.0,
    };
    let block = sheet.block(800.0);
    assert_eq!(block.half, Vec2::new(0.5, 0.075));
    assert_eq!(block.low, 0.15);
}

/// 估的大小:字多就宽,一行放不下就两行,有译文就多一截。
#[test]
fn a_guess_grows_with_the_text() {
    let spec = TypeSpec {
        width_px: 1000.0,
        size_px: 100.0,
        gloss_px: 30.0,
    };
    let guess = |text: &str, gloss: Option<&str>| {
        let verse = Verse {
            start_ms: 0,
            end_ms: 0,
            text: text.to_owned(),
            gloss: gloss.map(str::to_owned),
        };
        super::guess(&verse, spec, 1000.0)
    };
    let short = guess("五个字的话", None);
    assert_eq!((short.half.x, short.low), (0.5, 0.0));
    assert!(guess("abcde", None).half.x < short.half.x);
    let long = guess(&"长".repeat(16), Some("gloss"));
    assert!(long.half.x <= 1.0);
    assert!(long.half.y > short.half.y * 1.5);
    assert!(long.low > 0.0);
}

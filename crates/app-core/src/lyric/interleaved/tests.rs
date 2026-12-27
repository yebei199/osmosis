//! 样本全是自己编的,只照真实歌词的排法。

use similar_asserts::assert_eq;

use crate::{LyricLineDto, shown_lyric};

/// 每行一秒,首尾相接。
fn lyric(texts: &[&str]) -> Vec<LyricLineDto> {
    texts
        .iter()
        .zip(0i64..)
        .map(|(text, at)| LyricLineDto {
            start_ms: at * 1_000,
            end_ms: (at + 1) * 1_000,
            text: (*text).to_owned(),
            translation: None,
        })
        .collect()
}

fn shown(texts: &[&str]) -> Vec<String> {
    shown_lyric(lyric(texts))
        .into_iter()
        .map(|line| line.text)
        .collect()
}

fn assert_kept(texts: &[&str]) {
    assert_eq!(shown_lyric(lyric(texts)), lyric(texts));
}

#[test]
fn chinese_lines_between_english_ones_are_dropped() {
    assert_eq!(
        shown(&[
            "The harbour lights are low",
            "港口的灯火已黯淡",
            "I count the boats again",
            "我又数了一遍船",
            "Nobody waves from shore, oh",
            "岸上无人挥手，Oh——",
        ]),
        [
            "The harbour lights are low",
            "I count the boats again",
            "Nobody waves from shore, oh",
        ],
    );
}

/// 译文占的时间归原文:不然原文只亮到译文开始,有的歌只差十毫秒。
#[test]
fn the_original_stays_until_its_gloss_would_have_ended() {
    let mut lines = lyric(&[
        "The harbour lights are low",
        "港口的灯火已黯淡",
        "I count the boats again",
        "我又数了一遍船",
        "Nobody waves from shore",
        "岸上无人挥手",
    ]);
    lines[1].start_ms = 10;
    lines[0].end_ms = 10;
    // 末行没给结束时刻
    lines[5].end_ms = lines[5].start_ms;

    let spans: Vec<(i64, i64)> = shown_lyric(lines)
        .iter()
        .map(|line| (line.start_ms, line.end_ms))
        .collect();

    assert_eq!(
        spans,
        [(0, 2_000), (2_000, 4_000), (4_000, 4_000)],
    );
}

/// 署名加译文过了半,也不是中文歌:外文原文要留下。署名不是译文,照旧。
#[test]
fn credits_do_not_turn_a_glossed_song_chinese() {
    assert_eq!(
        shown(&[
            "Harbour Lights - Nobody",
            "作词 : 林小满",
            "作曲 : 陈大河",
            "编曲 : 陈大河",
            "The harbour lights are low",
            "港口的灯火已黯淡",
            "I count the boats again",
            "我又数了一遍船",
            "Nobody waves from shore",
            "岸上无人挥手",
        ]),
        [
            "Harbour Lights - Nobody",
            "作词 : 林小满",
            "作曲 : 陈大河",
            "编曲 : 陈大河",
            "The harbour lights are low",
            "I count the boats again",
            "Nobody waves from shore",
        ],
    );
}

/// 译文里的冒号不让它变成署名。
#[test]
fn a_gloss_with_a_colon_is_still_a_gloss() {
    assert_eq!(
        shown(&[
            "She said go home",
            "她说：回家吧",
            "I count the boats again",
            "我又数了一遍船",
            "Nobody waves from shore",
            "岸上无人挥手",
        ]),
        [
            "She said go home",
            "I count the boats again",
            "Nobody waves from shore",
        ],
    );
}

/// 没配译文的外文行(帮腔、重复的副歌)不妨碍认出其余的译文。
#[test]
fn a_partly_glossed_song_loses_its_glosses() {
    assert_eq!(
        shown(&[
            "The harbour lights are low",
            "港口的灯火已黯淡",
            "oh oh oh",
            "I count the boats again",
            "我又数了一遍船",
            "Nobody waves from shore",
            "岸上无人挥手",
            "oh oh oh",
        ]),
        [
            "The harbour lights are low",
            "oh oh oh",
            "I count the boats again",
            "Nobody waves from shore",
            "oh oh oh",
        ],
    );
}

/// 日文原文里只含汉字的一行有自己的译文:删译文,不删它。
#[test]
fn a_han_only_japanese_original_outlives_its_gloss() {
    assert_eq!(
        shown(&[
            "港の灯りが消えていく",
            "港口的灯火渐渐熄灭",
            "夜明前",
            "黎明之前",
            "船をひとつ数えた",
            "我数过一条船",
            "だれも手を振らない",
            "没有人挥手",
            "星空遠景",
            "远处的星空",
            "まだここにいるよ",
            "我还在这里",
        ]),
        [
            "港の灯りが消えていく",
            "夜明前",
            "船をひとつ数えた",
            "だれも手を振らない",
            "星空遠景",
            "まだここにいるよ",
        ],
    );
}

/// 日文歌自己夹着的汉字行不是译文。
#[test]
fn a_japanese_song_keeps_its_han_only_lines() {
    assert_kept(&[
        "港の灯りが消えていく",
        "夜明前",
        "船をひとつ数えた",
        "だれも手を振らない",
        "星空遠景",
        "まだここにいるよ",
        "波の音だけ聞こえる",
        "東京湾",
        "きみの名前を呼んだ",
    ]);
}

#[test]
fn a_korean_song_loses_its_glosses() {
    assert_eq!(
        shown(&[
            "항구의 불빛이 꺼져가",
            "港口的灯火渐渐熄灭",
            "나는 배를 세고 있어",
            "我在数着船",
            "아무도 손을 흔들지 않아",
            "没有人挥手",
        ]),
        [
            "항구의 불빛이 꺼져가",
            "나는 배를 세고 있어",
            "아무도 손을 흔들지 않아",
        ],
    );
}

/// 中英混唱:中文成段,偶尔也紧跟在一句英文后面。唱词一行不少。
#[test]
fn a_song_sung_in_both_languages_keeps_its_chinese() {
    assert_kept(&[
        "The harbour lights are low",
        "I count the boats again",
        "Nobody waves from shore",
        "我又走回旧码头",
        "风把帽子吹走了",
        "没有人问我是谁",
        "Sing it with me",
        "唱给海听",
        "one more time",
        "The harbour lights are low",
        "再唱一遍吧",
        "I count the boats again",
        "Nobody waves from shore",
    ]);
}

#[test]
fn a_few_chinese_lines_in_an_english_song_are_sung() {
    assert_kept(&[
        "The harbour lights are low",
        "晚安",
        "I count the boats again",
        "Nobody waves from shore",
        "And I am still awake",
        "晚安",
        "I count the boats again",
        "Nobody waves from shore",
        "And I am still awake",
        "晚安",
    ]);
}

/// 中文歌一句隔一句地夹英文帮腔:仍是中文歌,不能只剩帮腔。
#[test]
fn a_chinese_song_with_a_hook_after_every_line_is_hidden() {
    assert_eq!(
        shown(&[
            "我又走回旧码头",
            "oh baby",
            "风把帽子吹走了",
            "oh baby",
            "没有人问我是谁",
            "oh baby",
            "船也不等我",
            "oh baby",
            "天就要亮了",
            "oh baby",
            "我还站在这里",
        ]),
        Vec::<String>::new(),
    );
}

/// 一两对相邻说明不了排法,留着。
#[test]
fn two_pairs_are_not_a_pattern() {
    assert_kept(&[
        "Sing it with me",
        "唱给海听",
        "one more time",
        "再唱一遍吧",
    ]);
}

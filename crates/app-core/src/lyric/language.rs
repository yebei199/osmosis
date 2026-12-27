//! 歌词给人看什么:中文原文整首不显示,中文译文整份去掉(ADR 0045)。

use super::interleaved::without_interleaved_glosses;
use crate::LyricLineDto;

/// 假名或谚文占到全部字数的这个百分比,就算「成规模」。
///
/// 日文、韩文歌词里它们远高于四成,夹英文副歌、汉字行再多也压不到一成;
/// 中文歌里零星的「の」在整首上百字里只有百分之几。
const SCRIPT_PERCENT: usize = 10;

/// 把收到的整首歌词变成给人看的那一份:原文是中文给空表,
/// 译文是中文则去掉全部译文,其余原样。两份各看各的全部文字。
pub fn shown_lyric(
    lines: Vec<LyricLineDto>,
) -> Vec<LyricLineDto> {
    // 先摘混在原文里的译文:译文加署名会过半,外文歌就被当成中文歌藏掉
    let mut lines = without_interleaved_glosses(lines);
    if is_chinese(
        lines.iter().map(|line| line.text.as_str()),
    ) {
        return Vec::new();
    }
    if is_chinese(
        lines
            .iter()
            .filter_map(|line| line.translation.as_deref()),
    ) {
        for line in &mut lines {
            line.translation = None;
        }
    }
    lines
}

/// 一段文字按文字种类数出来的量。汉字、假名、谚文按字数,
/// 别的字母文字按词数 —— 一个英文词与一个汉字分量相当,按字母数会压倒汉字。
#[derive(Default)]
pub(super) struct Tally {
    han: usize,
    kana: usize,
    hangul: usize,
    words: usize,
}

impl Tally {
    pub(super) fn of(text: &str) -> Self {
        let mut tally = Self::default();
        let mut in_word = false;
        for ch in text.chars() {
            // 撇号不断词:don't 是一个词
            if in_word && matches!(ch, '\'' | '’') {
                continue;
            }
            let mut word = false;
            match ch {
                // 长音符与半角浊点跟着假名走,单独出现多半是拿来当破折号
                'ー' | '\u{FF70}' | '\u{FF9E}'
                | '\u{FF9F}' => {}
                // 「々」「〇」与基本区、扩展区、兼容区汉字
                '々'
                | '〇'
                | '\u{3400}'..='\u{4DBF}'
                | '\u{4E00}'..='\u{9FFF}'
                | '\u{F900}'..='\u{FAFF}'
                | '\u{20000}'..='\u{323AF}' => {
                    tally.han += 1
                }
                // 平假名、片假名(不含中点)、半角片假名
                '\u{3041}'..='\u{3096}'
                | '\u{309D}'..='\u{309F}'
                | '\u{30A1}'..='\u{30FA}'
                | '\u{30FD}'..='\u{30FF}'
                | '\u{31F0}'..='\u{31FF}'
                | '\u{FF66}'..='\u{FF9D}'
                | '\u{1B000}'..='\u{1B16F}' => {
                    tally.kana += 1
                }
                '\u{1100}'..='\u{11FF}'
                | '\u{3130}'..='\u{318F}'
                | '\u{A960}'..='\u{A97F}'
                | '\u{AC00}'..='\u{D7FF}'
                | '\u{FFA0}'..='\u{FFDC}' => {
                    tally.hangul += 1
                }
                _ => word = ch.is_alphabetic(),
            }
            if word && !in_word {
                tally.words += 1;
            }
            in_word = word;
        }
        tally
    }

    pub(super) fn total(&self) -> usize {
        self.han + self.kana + self.hangul + self.words
    }

    /// 以汉字为主。
    pub(super) fn is_han(&self) -> bool {
        self.han > self.kana + self.hangul + self.words
    }

    /// 假名成规模。整首合起来问才准。
    pub(super) fn is_japanese(&self) -> bool {
        self.sizable(self.kana)
    }

    /// 谚文成规模。整首合起来问才准。
    fn is_korean(&self) -> bool {
        self.sizable(self.hangul)
    }

    fn sizable(&self, count: usize) -> bool {
        count > 0
            && count * 100 >= self.total() * SCRIPT_PERCENT
    }
}

impl<'a> std::iter::Sum<&'a Tally> for Tally {
    fn sum<I: Iterator<Item = &'a Tally>>(
        tallies: I,
    ) -> Self {
        tallies.fold(Self::default(), |mut all, tally| {
            all.han += tally.han;
            all.kana += tally.kana;
            all.hangul += tally.hangul;
            all.words += tally.words;
            all
        })
    }
}

/// 这一份歌词是不是中文:假名、谚文都不成规模,且过半的有字行以汉字为主。
///
/// 按行投票而不是按字数:英文歌开头几行汉字署名只是少数行。
/// 标点、数字、空行不参与,一行有字的都没有就不算中文。
fn is_chinese<'a>(
    texts: impl Iterator<Item = &'a str>,
) -> bool {
    let sung: Vec<Tally> = texts
        .map(Tally::of)
        .filter(|line| line.total() > 0)
        .collect();
    let han_lines =
        sung.iter().filter(|line| line.is_han()).count();
    let all: Tally = sung.iter().sum();

    han_lines * 2 > sung.len()
        && !all.is_japanese()
        && !all.is_korean()
}

#[cfg(test)]
mod tests {
    use similar_asserts::assert_eq;

    use super::*;

    fn lyric(texts: &[&str]) -> Vec<LyricLineDto> {
        texts
            .iter()
            .map(|text| LyricLineDto {
                start_ms: 0,
                end_ms: 0,
                text: (*text).to_owned(),
                translation: None,
            })
            .collect()
    }

    fn translated(
        pairs: &[(&str, &str)],
    ) -> Vec<LyricLineDto> {
        pairs
            .iter()
            .map(|(text, translation)| LyricLineDto {
                start_ms: 0,
                end_ms: 0,
                text: (*text).to_owned(),
                translation: Some(
                    (*translation).to_owned(),
                ),
            })
            .collect()
    }

    fn assert_hidden(texts: &[&str]) {
        assert_eq!(shown_lyric(lyric(texts)), Vec::new());
    }

    fn assert_kept(texts: &[&str]) {
        assert_eq!(shown_lyric(lyric(texts)), lyric(texts));
    }

    #[test]
    fn a_chinese_lyric_is_hidden() {
        assert_hidden(&["窗外下起小雨", "我还在等你回来"]);
    }

    /// 只含汉字的行过半,假名仍让整首是日文,一行不删。
    #[test]
    fn japanese_with_han_only_lines_keeps_every_line() {
        assert_kept(&[
            "夜明前",
            "星空遠景",
            "君のことを待っている",
        ]);
    }

    #[test]
    fn korean_with_han_only_lines_is_kept() {
        assert_kept(&["山川", "風月", "너를 기다려"]);
    }

    #[test]
    fn english_with_chinese_credits_is_kept() {
        assert_kept(&[
            "作词 : 林小满",
            "作曲 : 陈大河",
            "the morning light is on the road",
            "I keep walking home",
            "don't let it fade",
        ]);
    }

    #[test]
    fn chinese_with_english_hooks_is_hidden() {
        assert_hidden(&[
            "街灯一盏一盏亮起来",
            "oh baby come on",
            "我想牵着你的手",
            "yeah yeah",
            "走到天亮也不放开 my love",
        ]);
    }

    #[test]
    fn stray_kana_does_not_make_chinese_japanese() {
        assert_hidden(&[
            "我の梦里有一片海",
            "晚风吹过旧城墙和小桥",
            "你の笑像灯火一样温暖",
        ]);
    }

    #[test]
    fn the_instrumental_placeholder_is_hidden() {
        assert_hidden(&["纯音乐，请欣赏"]);
    }

    #[test]
    fn a_lyric_without_letters_is_not_chinese() {
        assert_kept(&["……", "123", "", "♪ ～ ♪", "ーー・"]);
        assert_kept(&[]);
    }

    #[test]
    fn traditional_cantonese_and_extension_han_count() {
        assert_hidden(&["聽風說舊夢", "佢哋喺嗰度等緊"]);
        assert_hidden(&["𠮩𠱁𡃁", "𨋢𠝹𢯎"]);
    }

    #[test]
    fn the_iteration_mark_counts_as_han() {
        assert_hidden(&["々々々 la", "々々々 la"]);
    }

    /// 拿「ー」拖长音的中文行,不因此变成日文。
    #[test]
    fn a_long_vowel_mark_is_not_kana() {
        assert_hidden(&["啊ーーーー", "风ーーー起"]);
    }

    #[test]
    fn halfwidth_kana_counts_as_kana() {
        assert_kept(&["ｱｲｼﾃﾙ", "夜空", "星海"]);
    }

    #[test]
    fn fullwidth_latin_counts_as_latin() {
        assert_kept(&[
            "作曲 : 王五",
            "Ｉ　ｌｏｖｅ　ｙｏｕ",
            "ｓｔａｙ　ｗｉｔｈ　ｍｅ",
        ]);
    }

    #[test]
    fn a_chinese_translation_is_dropped_whole() {
        let lines = translated(&[
            ("君のことを待っている", "我一直在等你"),
            ("夜明けの空", "黎明的天空"),
        ]);

        assert_eq!(
            shown_lyric(lines),
            lyric(&["君のことを待っている", "夜明けの空"]),
        );
    }

    #[test]
    fn an_english_translation_is_kept() {
        let lines = translated(&[
            (
                "君のことを待っている",
                "I am waiting for you",
            ),
            ("夜明けの空", "the sky at dawn"),
        ]);

        assert_eq!(shown_lyric(lines.clone()), lines);
    }

    #[test]
    fn a_chinese_original_hides_its_translation_too() {
        let lines = translated(&[(
            "我还在等你回来",
            "I am still waiting",
        )]);

        assert_eq!(shown_lyric(lines), Vec::new());
    }
}

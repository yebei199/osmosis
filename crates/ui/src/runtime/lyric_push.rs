//! 歌词推给界面:换了一份才推整首,换句只推行号。
//!
//! 每帧无脑 `set` 会把属性标脏,暂停定格与失焦零重绘就都白设了;整首歌词更是个
//! model,重建一次整栏的行都要重造。所以这里记住上一次推的是哪一份、第几行。

use slint::ComponentHandle;

use crate::music::LyricFeed;
use crate::{LyricRow, MainWindow, Shell, Viz};

/// 还没有哪一行在唱(前奏,或没有歌词)时推给界面的行号。
const PRELUDE: i32 = -1;

/// 界面上摆着的是哪一份(代际)、亮着第几行。
#[derive(Default)]
pub(crate) struct LyricPush {
    generation: Option<u64>,
    line: Option<usize>,
}

impl LyricPush {
    /// 收起时歌词不可见,读位置纯属白耗;展开那一帧补上。
    /// 暂停时位置不前进,行自然定格,与省电门天然一致。
    pub(crate) fn tick(
        &mut self,
        ui: &MainWindow,
        lyrics: &LyricFeed,
    ) {
        if !ui.global::<Shell>().get_play_page_open() {
            return;
        }
        let viz = ui.global::<Viz>();
        if let Some(sheet) = lyrics.sheet(self.generation) {
            self.generation = Some(sheet.generation);
            put_rows(&viz, sheet.rows);
            viz.set_lyric_has_translation(sheet.translated);
            viz.set_lyric_pending(sheet.pending);
            // 行号是上一份里的,重推一次才对得上新的行。
            self.line = lyrics.current();
            viz.set_lyric_current(number(self.line));
            return;
        }
        let line = lyrics.current();
        if line != self.line {
            self.line = line;
            viz.set_lyric_current(number(line));
        }
    }
}

/// 当场撤下界面上的歌词,不等下一帧。`pending`:新的还在路上。
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn blank(ui: &MainWindow, pending: bool) {
    let viz = ui.global::<Viz>();
    put_rows(&viz, Vec::new());
    viz.set_lyric_has_translation(false);
    viz.set_lyric_current(PRELUDE);
    viz.set_lyric_pending(pending);
}

fn put_rows(viz: &Viz<'_>, rows: Vec<LyricRow>) {
    viz.set_lyric_rows(slint::ModelRc::new(
        slint::VecModel::from(rows),
    ));
}

fn number(line: Option<usize>) -> i32 {
    line.and_then(|index| i32::try_from(index).ok())
        .unwrap_or(PRELUDE)
}

#[cfg(test)]
mod tests {
    use similar_asserts::assert_eq;
    use slint::Model;

    use super::*;

    fn line(
        text: &str,
        translation: Option<&str>,
    ) -> app_core::LyricLineDto {
        app_core::LyricLineDto {
            start_ms: 0,
            end_ms: 1_000,
            text: text.to_owned(),
            translation: translation.map(str::to_owned),
        }
    }

    fn window() -> (MainWindow, LyricPush, LyricFeed) {
        i_slint_backend_testing::init_no_event_loop();
        let ui = MainWindow::new().expect("建不出主窗口");
        ui.global::<Shell>().set_play_page_open(true);
        (ui, LyricPush::default(), LyricFeed::silent())
    }

    fn texts(ui: &MainWindow) -> Vec<String> {
        ui.global::<Viz>()
            .get_lyric_rows()
            .iter()
            .map(|row| row.text.to_string())
            .collect()
    }

    /// 整首一次交过去;没换歌词时行表不重建,每一行的动画才接得上。
    #[test]
    fn a_sheet_is_pushed_whole_and_only_once() {
        let (ui, mut push, feed) = window();
        feed.settle(vec![
            line("one", None),
            line("two", Some("deux")),
        ]);

        push.tick(&ui, &feed);
        assert_eq!(texts(&ui), ["one", "two"]);
        assert!(
            ui.global::<Viz>().get_lyric_has_translation()
        );
        let pushed = ui.global::<Viz>().get_lyric_rows();

        push.tick(&ui, &feed);
        assert!(
            pushed == ui.global::<Viz>().get_lyric_rows(),
            "没换歌词却重建了行表"
        );
    }

    /// 没有哪一行在唱时报 -1,不报第 0 行 —— 第一句停在那里但不点亮,靠的就是它。
    #[test]
    fn nothing_sung_yet_is_not_the_first_line() {
        let (ui, mut push, feed) = window();
        feed.settle(vec![line("one", None)]);
        ui.global::<Viz>().set_lyric_current(3);

        push.tick(&ui, &feed);

        assert_eq!(
            ui.global::<Viz>().get_lyric_current(),
            -1
        );
    }

    /// 播放页收着就不推,展开那一下补上。
    #[test]
    fn a_closed_play_page_gets_its_lyrics_on_opening() {
        let (ui, mut push, feed) = window();
        ui.global::<Shell>().set_play_page_open(false);
        feed.settle(vec![line("one", None)]);
        push.tick(&ui, &feed);
        assert!(texts(&ui).is_empty());

        ui.global::<Shell>().set_play_page_open(true);
        push.tick(&ui, &feed);
        assert_eq!(texts(&ui), ["one"]);
    }
}

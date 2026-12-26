//! 当前页的海报:展示谁的封面、由它定的颜色,以及算得出来的几个数(docs/adr/0044)。
//!
//! 颜色跟着**这一页展示的内容**走,与正在放什么无关;筛选、分组也不改它 ——
//! 看的永远是筛选之前的整批。

use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::rc::Rc;

use super::*;
use crate::imagery::artwork::Artwork;
use crate::imagery::cover::{
    PosterCover, decode_poster_off_thread,
};
use crate::imagery::halftone::Halftone;
use crate::library::playlist::Source;
use crate::{
    Library, Poster, PosterFavourite, PosterStat, Shell,
    Theme, ToneSet,
};

/// 记住最近几张。512 见方的一张约 1MB,一页叠三张,十二张够在几个歌单之间来回翻。
const REMEMBERED: usize = 12;
/// 海报上叠几张封面。
const STACKED: usize = 3;

/// 一张取好的海报封面。灰封面有图、没有颜色。
#[derive(Clone)]
struct Print {
    cover: slint::Image,
    tones: Option<ToneSet>,
    halftone: Option<Halftone>,
}

#[derive(Default)]
struct DeskState {
    /// 当前页要的那几张,第一张定颜色、印网点。取回来的不在里面,就只进缓存、不上屏。
    wanted: Vec<String>,
    inflight: HashSet<String>,
    /// 最近用过的在后。
    prints: VecDeque<(String, Print)>,
    /// 最前面那张封面的浓度从这里交给渲染循环。
    ink: InkFeed,
}

impl DeskState {
    fn recall(&mut self, url: &str) -> Option<Print> {
        let index = self
            .prints
            .iter()
            .position(|(known, _)| known == url)?;
        let entry = self.prints.remove(index)?;
        let print = entry.1.clone();
        self.prints.push_back(entry);
        Some(print)
    }

    fn remember(&mut self, url: String, print: Print) {
        self.prints.retain(|(known, _)| *known != url);
        self.prints.push_back((url, print));
        while self.prints.len() > REMEMBERED {
            self.prints.pop_front();
        }
    }
}

/// 海报封面的取用与缓存。克隆出来的是同一份。
#[derive(Clone, Default)]
pub(super) struct PosterDesk(Rc<RefCell<DeskState>>);

impl PosterDesk {
    /// 网点浓度的取用口,渲染循环拿着它。
    pub(super) fn ink(&self) -> InkFeed {
        self.0.borrow().ink.clone()
    }

    /// 当前页要这几张。手上有的当场摆上,没有的先空着(界面退回兜底色),后台去取。
    fn want(&self, ui: &MainWindow, urls: Vec<String>) {
        let same = self.0.borrow().wanted == urls;
        self.0.borrow_mut().wanted.clone_from(&urls);
        let ink = self.ink();
        let mut missing = Vec::new();
        for slot in 0..STACKED {
            let url = urls.get(slot);
            let print = url.and_then(|url| {
                self.0.borrow_mut().recall(url)
            });
            // 还是这几张就不重摆:网点重印一遍要几毫秒,而列表每动一下都会来这里
            if !same {
                lay(ui, &ink, slot, print.as_ref());
            }
            if let (Some(url), None) = (url, print) {
                missing.push(url.clone());
            }
        }
        for url in missing {
            if self
                .0
                .borrow_mut()
                .inflight
                .insert(url.clone())
            {
                self.fetch(ui, url);
            }
        }
    }

    fn fetch(&self, ui: &MainWindow, url: String) {
        let desk = self.clone();
        let weak = ui.as_weak();
        let _ = slint::spawn_local(async move {
            // 取不到、解不出是常态:CDN 会过期(见 `imagery::cover`)
            let cover = match api::fetch_bytes(&url).await {
                Ok(bytes) => {
                    decode_poster_off_thread(bytes).await
                }
                Err(_) => None,
            };
            if let Some(ui) = weak.upgrade() {
                desk.arrive(&ui, url, cover);
            }
        });
    }

    /// 一张取回来了。用户已经翻到别的页时只记住它,不上屏。
    fn arrive(
        &self,
        ui: &MainWindow,
        url: String,
        cover: Option<PosterCover>,
    ) {
        let slot = {
            let mut state = self.0.borrow_mut();
            state.inflight.remove(&url);
            state.wanted.iter().position(|w| *w == url)
        };
        let Some(cover) = cover else { return };
        let print = Print {
            cover: slint::Image::from_rgba8(cover.pixels),
            tones: cover.tones,
            halftone: cover.halftone,
        };
        if let Some(slot) = slot {
            lay(ui, &self.ink(), slot, Some(&print));
        }
        self.0.borrow_mut().remember(url, print);
    }
}

/// 摆上第几张。第一张连同页面色与网点一起换:属性那几样 Slint 自己会重绘,
/// 浓度不经属性,由 [`InkFeed`] 叫醒渲染循环。
fn lay(
    ui: &MainWindow,
    ink: &InkFeed,
    slot: usize,
    print: Option<&Print>,
) {
    let poster = ui.global::<Poster>();
    let cover = print
        .map(|print| print.cover.clone())
        .unwrap_or_default();
    match slot {
        0 => {
            let halftone = print
                .and_then(|print| print.halftone.as_ref());
            poster.set_cover(cover);
            poster.set_halftone(
                halftone
                    .map(|halftone| {
                        slint::Image::from_rgba8(
                            halftone.print(),
                        )
                    })
                    .unwrap_or_default(),
            );
            ink.replace(
                ui,
                halftone
                    .map(Halftone::ink)
                    .unwrap_or_default(),
            );
            ui.global::<Theme>().set_page_tones(
                print
                    .and_then(|print| print.tones.clone())
                    .unwrap_or_default(),
            );
        }
        1 => poster.set_second(cover),
        _ => poster.set_third(cover),
    }
}

/// 把当前页的海报推到界面上。换了一批歌、换了目的地之后都来这里,重复调用无妨。
pub(super) fn publish(ui: &MainWindow, deck: &Deck) {
    let source = deck
        .views
        .current_source()
        .filter(|source| on_screen(ui, source));
    let (urls, facts) = {
        let facets = deck.facets.borrow();
        let tracks = facets.whole();
        match &source {
            Some(source) => (
                cover_urls(source, tracks, &deck.artwork),
                Facts::of(source, tracks),
            ),
            None => (Vec::new(), Facts::default()),
        }
    };
    facts.push(ui);
    deck.poster.want(ui, urls);
}

/// 屏幕上这一页摆的是不是这个视图。设置、下载这类页不摆曲目,而「当前视图」
/// 还停在离开的那一个上。
fn on_screen(ui: &MainWindow, source: &ViewSource) -> bool {
    let detail = !ui
        .global::<Library>()
        .get_open_playlist_name()
        .is_empty();
    if detail {
        return matches!(
            source,
            ViewSource::Playlist(..)
                | ViewSource::Artist(_)
        );
    }
    let section = Section::from_index(
        ui.global::<Shell>().get_destination(),
    );
    match source {
        ViewSource::Daily | ViewSource::DailyHeard => {
            section == Section::Daily
        }
        ViewSource::Recent => section == Section::Recent,
        ViewSource::Radio => section == Section::Radio,
        ViewSource::Search(_) => section == Section::Search,
        ViewSource::Playlist(Source::Liked, _) => {
            section == Section::Liked
        }
        ViewSource::Playlist(..)
        | ViewSource::Artist(_) => false,
    }
}

/// 海报上叠哪几张封面:平台歌单自己的那张在最前,接着是这一批里依次出现的、
/// 互不相同的歌曲封面。
fn cover_urls(
    source: &ViewSource,
    tracks: &[TrackDto],
    artwork: &Artwork,
) -> Vec<String> {
    let own = match source {
        // 本地歌单与平台歌单的 id 会撞,而只有平台歌单有自己的封面
        ViewSource::Playlist(Source::Platform, id) => {
            artwork.url(id)
        }
        _ => None,
    };
    let mut urls: Vec<String> = Vec::new();
    for url in own.into_iter().chain(
        tracks
            .iter()
            .filter_map(|track| track.cover.clone()),
    ) {
        if urls.len() == STACKED {
            break;
        }
        if !url.is_empty() && !urls.contains(&url) {
            urls.push(url);
        }
    }
    urls
}

/// 海报上写的数。只有整批都在手上的页才有:最近播放、搜索只取回一段,
/// 不冒充总数。
#[derive(Default)]
struct Facts {
    stats: Vec<PosterStat>,
    favourite: PosterFavourite,
}

impl Facts {
    fn of(
        source: &ViewSource,
        tracks: &[TrackDto],
    ) -> Self {
        if !matches!(source, ViewSource::Playlist(..))
            || tracks.is_empty()
        {
            return Self::default();
        }
        Self {
            stats: stats_of(tracks),
            favourite: favourite_of(tracks),
        }
    }

    fn push(self, ui: &MainWindow) {
        let poster = ui.global::<Poster>();
        poster.set_stats(ModelRc::new(VecModel::from(
            self.stats,
        )));
        poster.set_favourite(self.favourite);
    }
}

/// 听得最多的那首,并列取靠前的。一首都没听过就是空的。
fn favourite_of(tracks: &[TrackDto]) -> PosterFavourite {
    let most = tracks
        .iter()
        .filter(|track| track.facets.play_count > 0)
        .reduce(|best, next| {
            if next.facets.play_count
                > best.facets.play_count
            {
                next
            } else {
                best
            }
        });
    most.map_or_else(PosterFavourite::default, |track| {
        PosterFavourite {
            title: track.title.clone().into(),
            artists: rules::join_artists(&track.artists)
                .into(),
            plays: format!(
                "{} 次",
                grouped(track.facets.play_count.into())
            )
            .into(),
        }
    })
}

fn stats_of(tracks: &[TrackDto]) -> Vec<PosterStat> {
    let total_ms: u64 = tracks
        .iter()
        .filter_map(|track| {
            u64::try_from(track.duration_ms).ok()
        })
        .sum();
    let count = PosterStat {
        value: grouped(tracks.len() as u64).into(),
        unit: "首".into(),
    };
    std::iter::once(count)
        .chain(duration_stat(total_ms))
        .collect()
}

/// 总时长。一首的时长都不知道就没有这一项。
fn duration_stat(total_ms: u64) -> Option<PosterStat> {
    const MINUTE: u64 = 60_000;
    const HOUR: u64 = 60 * MINUTE;

    if total_ms == 0 {
        return None;
    }
    let (value, unit) = if total_ms < HOUR {
        // 向下取整:差几秒满一小时的不写成「60 分钟」
        ((total_ms / MINUTE).max(1).to_string(), "分钟")
    } else {
        let tenths = (total_ms * 10 + HOUR / 2) / HOUR;
        let hours = if tenths < 1000 {
            format!("{}.{}", tenths / 10, tenths % 10)
        } else {
            grouped((total_ms + HOUR / 2) / HOUR)
        };
        (hours, "小时")
    };
    Some(PosterStat {
        value: value.into(),
        unit: unit.into(),
    })
}

/// 千分位:`1019` → `1,019`。
fn grouped(number: u64) -> String {
    if number < 1000 {
        return number.to_string();
    }
    format!(
        "{},{:03}",
        grouped(number / 1000),
        number % 1000
    )
}

#[cfg(test)]
mod tests {
    use similar_asserts::assert_eq;

    use super::super::fixtures::*;
    use super::*;

    // ── 时长与总数的文案 ──

    fn duration(ms: u64) -> Option<(String, String)> {
        duration_stat(ms).map(|stat| {
            (stat.value.to_string(), stat.unit.to_string())
        })
    }

    #[test]
    fn durations_read_as_minutes_then_hours() {
        const MINUTE: u64 = 60_000;
        const HOUR: u64 = 3_600_000;
        let said = |value: &str, unit: &str| {
            Some((value.to_owned(), unit.to_owned()))
        };

        assert_eq!(duration(0), None);
        assert_eq!(duration(5_000), said("1", "分钟"));
        assert_eq!(
            duration(42 * MINUTE),
            said("42", "分钟")
        );
        assert_eq!(duration(HOUR - 1), said("59", "分钟"));
        assert_eq!(duration(HOUR), said("1.0", "小时"));
        assert_eq!(
            duration(14 * HOUR + 36 * MINUTE),
            said("14.6", "小时")
        );
        assert_eq!(
            duration(99 * HOUR + 54 * MINUTE),
            said("99.9", "小时")
        );
        assert_eq!(
            duration(100 * HOUR - 1),
            said("100", "小时")
        );
        assert_eq!(
            duration(1234 * HOUR + 29 * MINUTE),
            said("1,234", "小时")
        );
    }

    #[test]
    fn counts_are_grouped_by_thousands() {
        for (number, text) in [
            (0, "0"),
            (999, "999"),
            (1_000, "1,000"),
            (1_019, "1,019"),
            (1_234_567, "1,234,567"),
        ] {
            assert_eq!(grouped(number), text);
        }
    }

    /// 平台一首的时长都没给:只写总数,不写「0 分钟」。
    #[test]
    fn unknown_durations_leave_only_the_count() {
        let unknown = TrackDto {
            duration_ms: 0,
            ..track()
        };
        let stats = stats_of(&[unknown.clone(), unknown]);
        assert_eq!(stats.len(), 1);
        assert_eq!(stats[0].value, "2");
        assert_eq!(stats[0].unit, "首");
    }

    // ── 听得最多的那首 ──

    fn heard(id: &str, plays: u32) -> TrackDto {
        let mut track = track_with_id(id);
        track.title = format!("歌{id}");
        track.artists = vec!["甲".into(), "乙".into()];
        track.facets.play_count = plays;
        track
    }

    #[test]
    fn a_never_played_list_has_no_favourite() {
        assert_eq!(
            favourite_of(&[heard("a", 0)]),
            PosterFavourite::default()
        );
    }

    #[test]
    fn a_tie_goes_to_the_earlier_track() {
        let tracks = [
            heard("a", 2),
            heard("b", 1234),
            heard("c", 1234),
        ];
        assert_eq!(
            favourite_of(&tracks),
            PosterFavourite {
                title: "歌b".into(),
                artists: "甲 / 乙".into(),
                plays: "1,234 次".into(),
            }
        );
    }

    // ── 封面取谁、什么时候换 ──

    fn covered(id: &str, url: &str) -> TrackDto {
        TrackDto {
            cover: Some(url.to_owned()),
            ..track_with_id(id)
        }
    }

    /// 一张取好的封面,`width` 用来认出摆上的是哪一张。
    fn arrived(width: u32) -> Option<PosterCover> {
        Some(PosterCover {
            pixels: slint::SharedPixelBuffer::new(width, 2),
            tones: Some(ToneSet {
                tinted: true,
                ..Default::default()
            }),
            halftone: None,
        })
    }

    fn shown_width(ui: &MainWindow) -> u32 {
        ui.global::<Poster>().get_cover().size().width
    }

    fn tinted(ui: &MainWindow) -> bool {
        ui.global::<Theme>().get_page_tones().tinted
    }

    /// 切到某个目的地的视图,摆上这批歌。
    fn lay_out(
        ui: &MainWindow,
        deck: &Deck,
        destination: i32,
        source: ViewSource,
        tracks: Vec<TrackDto>,
    ) {
        ui.global::<Shell>().set_destination(destination);
        deck.views.show(source);
        show(
            ui,
            deck,
            TracksDto {
                tracks,
                unavailable: 0,
                hidden: 0,
            },
        );
    }

    fn liked() -> ViewSource {
        ViewSource::Playlist(
            Source::Liked,
            "liked".to_owned(),
        )
    }

    /// 平台歌单自己的封面在最前;本地歌单撞了同一个 id 也不许拿来用。
    #[test]
    fn a_playlist_shows_its_own_cover_first() {
        let (ui, _deck) = deck_window();
        let artwork = Artwork::default();
        crate::imagery::artwork::ensure(
            &ui, &artwork, "3", "own",
        );
        let tracks =
            [track_with_id("a"), covered("b", "first")];
        let of = |source: Source, id: &str| {
            cover_urls(
                &ViewSource::Playlist(
                    source,
                    id.to_owned(),
                ),
                &tracks,
                &artwork,
            )
        };

        assert_eq!(
            of(Source::Platform, "3"),
            ["own", "first"]
        );
        assert_eq!(of(Source::Platform, "4"), ["first"]);
        assert_eq!(of(Source::Local, "3"), ["first"]);
        assert!(
            cover_urls(
                &liked(),
                &[track_with_id("a")],
                &artwork
            )
            .is_empty()
        );
    }

    /// 同一张专辑连着好几首:叠出来的三张仍然互不相同。
    #[test]
    fn the_stack_never_repeats_a_cover() {
        let tracks = ["x", "x", "y", "", "x", "z", "w"]
            .map(|url| covered("a", url));
        assert_eq!(
            cover_urls(
                &liked(),
                &tracks,
                &Artwork::default()
            ),
            ["x", "y", "z"]
        );
    }

    /// 叠在后面的那几张只换自己那张图,不动页面色。
    #[test]
    fn only_the_front_cover_sets_the_colour() {
        let (ui, deck) = deck_window();
        lay_out(
            &ui,
            &deck,
            6,
            liked(),
            vec![
                covered("a", "front"),
                covered("b", "back"),
            ],
        );

        deck.poster.arrive(
            &ui,
            "back".to_owned(),
            arrived(5),
        );
        let poster = ui.global::<Poster>();
        assert_eq!(poster.get_second().size().width, 5);
        assert_eq!(shown_width(&ui), 0);
        assert!(!tinted(&ui));

        deck.poster.arrive(
            &ui,
            "front".to_owned(),
            arrived(7),
        );
        assert_eq!(shown_width(&ui), 7);
        assert!(tinted(&ui));
    }

    /// 网点的浓度只跟最前面那张走;离开这一页就交一份空的,旧点不留在新页上。
    #[test]
    fn the_front_cover_hands_over_its_ink() {
        let (ui, deck) = deck_window();
        let ink = deck.poster.ink();
        let printed = |shade: u8| {
            let rgba = [shade; 16 * 16 * 4];
            arrived(7).map(|cover| PosterCover {
                halftone: Halftone::of(&rgba, 16, 16),
                ..cover
            })
        };
        deck.poster.want(
            &ui,
            vec!["front".to_owned(), "back".to_owned()],
        );
        assert_eq!(ink.take(), Some(Vec::new()));

        deck.poster.arrive(
            &ui,
            "back".to_owned(),
            printed(255),
        );
        assert!(!ink.pending(), "后面那张不印");

        deck.poster.arrive(
            &ui,
            "front".to_owned(),
            printed(255),
        );
        let handed = ink.take().expect("该交出浓度");
        assert_eq!(handed.len(), 64 * 64);
        assert!(!ink.pending(), "同一份交出了两次");

        deck.poster.want(&ui, Vec::new());
        assert_eq!(ink.take(), Some(Vec::new()));
    }

    /// 上一页的封面晚到:不上屏,但记住了,翻回去当场就有。
    #[test]
    fn a_late_cover_does_not_paint_the_new_page() {
        let (ui, deck) = deck_window();
        lay_out(
            &ui,
            &deck,
            6,
            liked(),
            vec![covered("a", "liked-cover")],
        );
        lay_out(
            &ui,
            &deck,
            3,
            ViewSource::Recent,
            vec![covered("b", "recent-cover")],
        );

        deck.poster.arrive(
            &ui,
            "liked-cover".to_owned(),
            arrived(7),
        );
        assert_eq!(shown_width(&ui), 0);
        assert!(!tinted(&ui));

        deck.poster.arrive(
            &ui,
            "recent-cover".to_owned(),
            arrived(9),
        );
        assert_eq!(shown_width(&ui), 9);
        assert!(tinted(&ui));

        lay_out(
            &ui,
            &deck,
            6,
            liked(),
            vec![covered("a", "liked-cover")],
        );
        assert_eq!(shown_width(&ui), 7);
        assert!(tinted(&ui));
    }

    /// 取不到的封面不留「在取」的名额,下次进来还会再试。
    #[test]
    fn a_failed_cover_can_be_asked_for_again() {
        let (ui, deck) = deck_window();
        deck.poster.want(&ui, vec!["gone".to_owned()]);
        assert!(
            deck.poster
                .0
                .borrow()
                .inflight
                .contains("gone")
        );

        deck.poster.arrive(&ui, "gone".to_owned(), None);
        assert!(deck.poster.0.borrow().inflight.is_empty());
        assert!(!tinted(&ui));
    }

    #[test]
    fn only_the_recent_covers_are_remembered() {
        let (ui, deck) = deck_window();
        for index in 0..=REMEMBERED {
            deck.poster.arrive(
                &ui,
                index.to_string(),
                arrived(1),
            );
        }
        let mut state = deck.poster.0.borrow_mut();
        assert_eq!(state.prints.len(), REMEMBERED);
        assert!(state.recall("0").is_none());
        assert!(state.recall("1").is_some());
    }

    /// 去了不摆曲目的页,颜色与统计都收走;回来当场还在。
    #[test]
    fn a_page_without_tracks_has_no_poster() {
        let (ui, deck) = deck_window();
        lay_out(
            &ui,
            &deck,
            6,
            liked(),
            vec![covered("a", "cover")],
        );
        deck.poster.arrive(
            &ui,
            "cover".to_owned(),
            arrived(7),
        );

        ui.global::<Shell>().set_destination(8);
        load_section(&ui.as_weak(), &deck, 8);
        assert!(!tinted(&ui));
        assert_eq!(shown_width(&ui), 0);
        assert_eq!(
            ui.global::<Poster>().get_stats().row_count(),
            0
        );

        ui.global::<Shell>().set_destination(6);
        publish(&ui, &deck);
        assert!(tinted(&ui));
    }

    /// 总数与最爱只给整批都在手上的页。
    #[test]
    fn only_whole_lists_carry_numbers() {
        let (ui, deck) = deck_window();
        let poster = ui.global::<Poster>();
        lay_out(
            &ui,
            &deck,
            6,
            liked(),
            vec![heard("a", 3), heard("b", 1)],
        );
        let stats: Vec<String> = poster
            .get_stats()
            .iter()
            .map(|stat| {
                format!("{} {}", stat.value, stat.unit)
            })
            .collect();
        // 夹具里一首 3 分 54 秒
        assert_eq!(stats, ["2 首", "7 分钟"]);
        assert_eq!(poster.get_favourite().title, "歌a");

        lay_out(
            &ui,
            &deck,
            3,
            ViewSource::Recent,
            vec![heard("a", 3)],
        );
        assert_eq!(poster.get_stats().row_count(), 0);
        assert_eq!(poster.get_favourite().plays, "");
    }
}

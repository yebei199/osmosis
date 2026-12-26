//! 当前页的海报:网点印什么、叠谁的封面、由此定的颜色,以及算得出来的几个数(docs/adr/0044)。
//!
//! 颜色跟着**这一页展示的内容**走,与正在放什么无关;筛选、分组也不改它 ——
//! 看的永远是筛选之前的整批。不讲某张封面的页印标志,颜色也由标志定;
//! 该叠封面、这一批里却一张都没有的,也印那一页的标志。

mod facts;

use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::rc::Rc;

use super::*;
use crate::imagery::artwork::{Artwork, Owner};
use crate::imagery::cover::{
    PosterCover, decode_poster_off_thread,
};
use crate::imagery::figure::{Figure, Mark};
use crate::imagery::halftone::Halftone;
use crate::library::playlist::Source;
use crate::{Library, Poster, Shell, Theme, ToneSet};
use facts::Facts;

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

/// 网点印的是什么。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Imprint {
    /// 叠在最前面的那张封面。它还没到时,先用这一页标志的颜色。
    Cover(Option<Mark>),
    /// 画出来的图形。那时右边不叠封面。
    Drawn(Figure),
}

impl Default for Imprint {
    fn default() -> Self {
        Self::Cover(None)
    }
}

#[derive(Default)]
struct DeskState {
    imprint: Imprint,
    /// 当前页要的那几张,第一张定颜色。取回来的不在里面,就只进缓存、不上屏。
    wanted: Vec<String>,
    inflight: HashSet<String>,
    /// 最近用过的在后。
    prints: VecDeque<(String, Print)>,
    /// 网点的浓度从这里交给渲染循环。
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

    /// 当前页印这个、要这几张封面。手上有的当场摆上,没有的先空着(界面退回兜底色),后台去取。
    fn hang(
        &self,
        ui: &MainWindow,
        imprint: Imprint,
        urls: Vec<String>,
    ) {
        let (reprint, same) = {
            let mut state = self.0.borrow_mut();
            let reprint = state.imprint != imprint;
            let same = !reprint && state.wanted == urls;
            state.imprint = imprint;
            state.wanted.clone_from(&urls);
            (reprint, same)
        };
        ui.global::<Poster>().set_sleeved(matches!(
            imprint,
            Imprint::Cover(_)
        ));
        let ink = self.ink();
        // 图形不随封面变:换了一批歌只换颜色,不重印
        if reprint && let Imprint::Drawn(figure) = imprint {
            print(ui, &ink, Some(&figure.halftone()));
        }
        let mut missing = Vec::new();
        for slot in 0..STACKED {
            let url = urls.get(slot);
            let print = url.and_then(|url| {
                self.0.borrow_mut().recall(url)
            });
            // 还是这几张就不重摆:网点重印一遍要几毫秒,而列表每动一下都会来这里
            if !same {
                lay(
                    ui,
                    &ink,
                    imprint,
                    slot,
                    print.as_ref(),
                );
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
        let (imprint, slot) = {
            let mut state = self.0.borrow_mut();
            state.inflight.remove(&url);
            let slot =
                state.wanted.iter().position(|w| *w == url);
            (state.imprint, slot)
        };
        let Some(cover) = cover else { return };
        let print = Print {
            cover: slint::Image::from_rgba8(cover.pixels),
            tones: cover.tones,
            halftone: cover.halftone,
        };
        if let Some(slot) = slot {
            lay(
                ui,
                &self.ink(),
                imprint,
                slot,
                Some(&print),
            );
        }
        self.0.borrow_mut().remember(url, print);
    }
}

/// 摆上第几张。第一张连同页面色一起换;印的就是它的话,网点也跟着换。
fn lay(
    ui: &MainWindow,
    ink: &InkFeed,
    imprint: Imprint,
    slot: usize,
    picture: Option<&Print>,
) {
    let poster = ui.global::<Poster>();
    let cover = picture
        .map(|picture| picture.cover.clone())
        .unwrap_or_default();
    match slot {
        0 => {
            let of_cover =
                |picture: &Print| picture.tones.clone();
            let tones = match imprint {
                Imprint::Cover(mark) => {
                    poster.set_cover(cover);
                    print(
                        ui,
                        ink,
                        picture.and_then(|picture| {
                            picture.halftone.as_ref()
                        }),
                    );
                    // 灰封面到了也没有颜色,那是它自己的样子,不拿标志的顶替
                    picture.map_or_else(
                        || mark.map(Mark::tones),
                        of_cover,
                    )
                }
                Imprint::Drawn(figure) => {
                    poster
                        .set_cover(slint::Image::default());
                    figure.tones().or_else(|| {
                        picture.and_then(of_cover)
                    })
                }
            };
            ui.global::<Theme>()
                .set_page_tones(tones.unwrap_or_default());
        }
        1 => poster.set_second(cover),
        _ => poster.set_third(cover),
    }
}

/// 换一版网点:静止的蒙版经属性,Slint 自己会重绘;浓度不经属性,由 [`InkFeed`]
/// 叫醒渲染循环。
fn print(
    ui: &MainWindow,
    ink: &InkFeed,
    halftone: Option<&Halftone>,
) {
    ui.global::<Poster>().set_halftone(
        halftone
            .map(|halftone| {
                slint::Image::from_rgba8(halftone.print())
            })
            .unwrap_or_default(),
    );
    ink.replace(
        ui,
        halftone.map(Halftone::ink).unwrap_or_default(),
    );
}

/// 一页的海报由什么组成。
#[derive(Default)]
struct Bill {
    imprint: Imprint,
    covers: Vec<String>,
    facts: Facts,
}

impl Bill {
    fn of(
        ui: &MainWindow,
        deck: &Deck,
        today: chrono::NaiveDate,
    ) -> Self {
        if detail_open(ui) {
            return Self::of_tracks(
                ui,
                deck,
                Mark::Playlists,
            );
        }
        let section = Section::from_index(
            ui.global::<Shell>().get_destination(),
        );
        match section {
            Section::Playlists => Self::sleeved(
                Mark::Playlists,
                deck.shelf.front_covers(STACKED),
                Facts::of_shelf(deck.shelf.count()),
            ),
            Section::Liked => {
                Self::of_tracks(ui, deck, Mark::Liked)
            }
            Section::Recent => {
                Self::of_tracks(ui, deck, Mark::Recent)
            }
            Section::Radio => {
                Self::of_tracks(ui, deck, Mark::Radio)
            }
            Section::Downloads => Self {
                facts: Facts::of_stats(
                    ui.global::<crate::Downloads>()
                        .get_totals()
                        .iter()
                        .collect(),
                ),
                ..Self::marked(Mark::Downloads)
            },
            Section::Profile => Self::marked(Mark::Profile),
            Section::Settings => {
                Self::marked(Mark::Settings)
            }
            Section::Blocked => Self::marked(Mark::Blocked),
            // 日期是主角,不叠封面:只要今天第一首有封面的歌来定颜色
            Section::Daily => {
                use chrono::Datelike as _;
                let (mut covers, facts) =
                    batch(ui, deck).unwrap_or_default();
                covers.truncate(1);
                Self {
                    imprint: Imprint::Drawn(Figure::Date {
                        month: today.month(),
                        day: today.day(),
                    }),
                    covers,
                    facts,
                }
            }
            // 页头是搜索框,没有海报
            Section::Search => Self::default(),
        }
    }

    /// 叠封面的页。一张封面都没有就不摆空方块,印这一页的标志。
    fn sleeved(
        mark: Mark,
        covers: Vec<String>,
        facts: Facts,
    ) -> Self {
        let imprint = if covers.is_empty() {
            Imprint::Drawn(Figure::Mark(mark))
        } else {
            Imprint::Cover(Some(mark))
        };
        Self {
            imprint,
            covers,
            facts,
        }
    }

    fn marked(mark: Mark) -> Self {
        Self {
            imprint: Imprint::Drawn(Figure::Mark(mark)),
            ..Self::default()
        }
    }

    /// 屏幕上这一批歌。
    fn of_tracks(
        ui: &MainWindow,
        deck: &Deck,
        mark: Mark,
    ) -> Self {
        let (covers, facts) =
            batch(ui, deck).unwrap_or_default();
        Self::sleeved(mark, covers, facts)
    }
}

/// 屏幕上这一批歌的封面与数。这一页还没摆上自己那一批就没有。
fn batch(
    ui: &MainWindow,
    deck: &Deck,
) -> Option<(Vec<String>, Facts)> {
    let source = deck
        .views
        .current_source()
        .filter(|source| on_screen(ui, source))?;
    let facets = deck.facets.borrow();
    let tracks = facets.whole();
    let covers =
        cover_urls(&source, tracks, deck.shelf.artwork());
    Some((covers, Facts::of_tracks(&source, tracks)))
}

/// 把当前页的海报推到界面上。换了一批歌、换了目的地之后都来这里,重复调用无妨。
pub(super) fn publish(ui: &MainWindow, deck: &Deck) {
    let today = daily_day(chrono::Utc::now());
    ui.global::<Poster>().set_day(day_text(today).into());
    let bill = Bill::of(ui, deck, today);
    bill.facts.push(ui);
    deck.poster.hang(ui, bill.imprint, bill.covers);
}

/// 每日推荐的标题:「12 月 26 日 星期六」。与印在旁边的日期是同一个推荐日。
fn day_text(day: chrono::NaiveDate) -> String {
    use chrono::Datelike as _;
    const WEEK: [&str; 7] =
        ["一", "二", "三", "四", "五", "六", "日"];
    format!(
        "{} 月 {} 日 星期{}",
        day.month(),
        day.day(),
        WEEK[day.weekday().num_days_from_monday() as usize]
    )
}

/// 歌单架、已下载目录变了,海报跟着变;每日推荐页上那张电台入口卡不变,这里印好一次。
pub(super) fn bind(ui: &MainWindow, deck: &Deck) {
    let radio = Figure::Mark(Mark::Radio);
    let poster = ui.global::<Poster>();
    poster.set_radio_tones(Mark::Radio.tones());
    poster.set_radio_print(slint::Image::from_rgba8(
        radio.halftone().print(),
    ));

    let republish = || {
        let deck = deck.clone();
        let weak = ui.as_weak();
        move || {
            if let Some(ui) = weak.upgrade() {
                publish(&ui, &deck);
            }
        }
    };
    ui.global::<Library>()
        .on_playlists_changed(republish());
    ui.global::<crate::Downloads>()
        .on_totals_changed(republish());
}

fn detail_open(ui: &MainWindow) -> bool {
    !ui.global::<Library>()
        .get_open_playlist_name()
        .is_empty()
}

/// 屏幕上这一页摆的是不是这个视图。设置、下载这类页不摆曲目,而「当前视图」
/// 还停在离开的那一个上。
fn on_screen(ui: &MainWindow, source: &ViewSource) -> bool {
    if detail_open(ui) {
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
            artwork.url(&Owner {
                source: Source::Platform.to_index(),
                id: id.clone(),
            })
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

#[cfg(test)]
mod tests {
    use similar_asserts::assert_eq;

    use app_core::PlaylistDto;

    use super::super::fixtures::*;
    use super::*;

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

    /// 页面的颜色是不是这个标志的那套。
    fn wears(ui: &MainWindow, mark: Mark) -> bool {
        field(ui) == mark.tones().dark.field
    }

    /// 深色主题下海报底的颜色。
    fn field(ui: &MainWindow) -> slint::Color {
        ui.global::<Theme>().get_page_tones().dark.field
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
            &ui,
            &artwork,
            &Owner {
                source: Source::Platform.to_index(),
                id: "3".to_owned(),
            },
            crate::imagery::artwork::Cover::Own(
                "own".to_owned(),
            ),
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
        assert!(wears(&ui, Mark::Liked));

        deck.poster.arrive(
            &ui,
            "front".to_owned(),
            arrived(7),
        );
        assert_eq!(shown_width(&ui), 7);
        assert!(tinted(&ui));
        assert!(!wears(&ui, Mark::Liked));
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
        deck.poster.hang(
            &ui,
            Imprint::Cover(None),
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

        deck.poster.hang(
            &ui,
            Imprint::Cover(None),
            Vec::new(),
        );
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
        assert!(wears(&ui, Mark::Recent));

        deck.poster.arrive(
            &ui,
            "recent-cover".to_owned(),
            arrived(9),
        );
        assert_eq!(shown_width(&ui), 9);
        assert!(!wears(&ui, Mark::Recent));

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
        deck.poster.hang(
            &ui,
            Imprint::Cover(None),
            vec!["gone".to_owned()],
        );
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

    /// 该叠封面的页一张封面都没有:不摆空方块,印这一页的标志、用标志的颜色;
    /// 有了封面就换回去。
    #[test]
    fn a_page_without_covers_prints_its_own_mark() {
        let (ui, deck) = deck_window();
        let ink = deck.poster.ink();
        let poster = ui.global::<Poster>();
        for (destination, source, mark) in [
            (4, ViewSource::Radio, Mark::Radio),
            (3, ViewSource::Recent, Mark::Recent),
            (6, liked(), Mark::Liked),
        ] {
            for bare in
                [Vec::new(), vec![track_with_id("a")]]
            {
                lay_out(
                    &ui,
                    &deck,
                    destination,
                    source.clone(),
                    bare,
                );
                assert!(!poster.get_sleeved(), "{mark:?}");
                assert!(wears(&ui, mark), "{mark:?}");
            }
            assert_eq!(
                ink.take(),
                Some(Figure::Mark(mark).halftone().ink()),
                "{mark:?}"
            );

            lay_out(
                &ui,
                &deck,
                destination,
                source,
                vec![covered("b", "cover")],
            );
            assert!(poster.get_sleeved(), "{mark:?}");
            assert_eq!(
                ink.take(),
                Some(Vec::new()),
                "{mark:?} 的标志留在了封面底下"
            );
        }
    }

    /// 电台没有封面时与通向它的那张卡同一套颜色。
    #[test]
    fn a_bare_radio_matches_its_entry_card() {
        let (ui, deck) = deck_window();
        bind(&ui, &deck);
        lay_out(
            &ui,
            &deck,
            4,
            ViewSource::Radio,
            Vec::new(),
        );
        assert_eq!(
            ui.global::<Theme>().get_page_tones(),
            ui.global::<Poster>().get_radio_tones()
        );
    }

    /// 灰封面到了还是灰的:退回兜底色,不拿标志的颜色顶替。
    #[test]
    fn a_grey_cover_does_not_borrow_the_marks_colour() {
        let (ui, deck) = deck_window();
        lay_out(
            &ui,
            &deck,
            6,
            liked(),
            vec![covered("a", "grey")],
        );
        deck.poster.arrive(
            &ui,
            "grey".to_owned(),
            arrived(7).map(|cover| PosterCover {
                tones: None,
                ..cover
            }),
        );
        assert_eq!(shown_width(&ui), 7);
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

    /// 去了印标志的页:颜色换成那一页的,封面与数都收走;回来当场还在。
    #[test]
    fn a_marked_page_brings_its_own_ink_and_colour() {
        let (ui, deck) = deck_window();
        let ink = deck.poster.ink();
        let poster = ui.global::<Poster>();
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
        let liked_field = field(&ui);
        let _ = ink.take();

        let mut seen = vec![liked_field];
        for destination in [5, 7, 8, 9] {
            ui.global::<Shell>()
                .set_destination(destination);
            load_section(&ui.as_weak(), &deck, destination);
            assert!(tinted(&ui));
            assert_eq!(shown_width(&ui), 0);
            assert!(!poster.get_sleeved());
            assert_eq!(poster.get_stats().row_count(), 0);
            let printed = ink.take().expect("该换一版网点");
            assert!(printed.contains(&255));
            assert!(
                poster.get_halftone().size().width > 0,
                "没有显卡的端也要有一版"
            );
            assert!(
                !seen.contains(&field(&ui)),
                "{destination} 与别的页撞了颜色"
            );
            seen.push(field(&ui));
        }

        ui.global::<Shell>().set_destination(6);
        publish(&ui, &deck);
        assert_eq!(shown_width(&ui), 7);
        assert_eq!(field(&ui), liked_field);
        assert_eq!(
            ink.take(),
            Some(Vec::new()),
            "标志不留在有封面的页上"
        );
    }

    /// 每日推荐印日期:颜色取第一首有封面的歌,封面本身不摆;换了一批歌不重印日期。
    #[test]
    fn daily_prints_the_date_in_the_colour_of_its_first_cover()
     {
        let (ui, deck) = deck_window();
        let ink = deck.poster.ink();
        lay_out(
            &ui,
            &deck,
            0,
            ViewSource::Daily,
            vec![
                track_with_id("a"),
                covered("b", "first"),
                covered("c", "second"),
            ],
        );
        let date = ink.take().expect("日期不等封面");
        assert!(date.contains(&255));
        assert!(!tinted(&ui));
        assert_eq!(
            deck.poster.0.borrow().wanted,
            ["first"],
            "别的封面不必取"
        );

        deck.poster.arrive(
            &ui,
            "first".to_owned(),
            arrived(7),
        );
        assert!(tinted(&ui));
        assert_eq!(shown_width(&ui), 0);

        lay_out(
            &ui,
            &deck,
            0,
            ViewSource::Daily,
            vec![covered("d", "other")],
        );
        assert!(!tinted(&ui), "旧颜色不留给新的一批");
        assert!(!ink.pending(), "日期没变,不重印");
    }

    #[test]
    fn the_daily_title_reads_as_a_date() {
        let on = |year, month, day| {
            day_text(
                chrono::NaiveDate::from_ymd_opt(
                    year, month, day,
                )
                .expect("日历上有这一天"),
            )
        };
        assert_eq!(on(2026, 12, 26), "12 月 26 日 星期六");
        assert_eq!(on(2027, 1, 3), "1 月 3 日 星期日");
        assert_eq!(on(2027, 1, 4), "1 月 4 日 星期一");
    }

    /// 我的歌单叠架上最前面几张;歌单架变了,海报跟着变。
    #[test]
    fn the_shelf_poster_follows_the_shelf() {
        let (ui, deck) = deck_window();
        bind(&ui, &deck);
        ui.global::<Shell>().set_destination(1);
        publish(&ui, &deck);
        assert!(deck.poster.0.borrow().wanted.is_empty());
        assert!(!ui.global::<Poster>().get_sleeved());
        assert!(wears(&ui, Mark::Playlists));

        let list = |id: &str, cover: &str| PlaylistDto {
            source: app_core::PlaylistSource::Platform,
            id: id.to_owned(),
            name: "歌单".to_owned(),
            cover: Some(cover.to_owned()),
            track_count: 600,
        };
        deck.shelf.stock(
            &ui,
            vec![list("1", "x"), list("2", "y")],
        );
        assert!(ui.global::<Poster>().get_sleeved());

        assert_eq!(
            deck.poster.0.borrow().wanted,
            ["x", "y"]
        );
        let stats: Vec<String> = ui
            .global::<Poster>()
            .get_stats()
            .iter()
            .map(|stat| {
                format!("{} {}", stat.value, stat.unit)
            })
            .collect();
        // 每个都写着 600 首,也不加成一个总数:同一首歌会算两遍
        assert_eq!(stats, ["2 个歌单"]);
    }

    /// 离开有数的页,数、最爱与那句说明都收走。
    #[test]
    fn numbers_do_not_follow_to_the_next_page() {
        let (ui, deck) = deck_window();
        let poster = ui.global::<Poster>();
        let mut favourite = track_with_id("a");
        favourite.facets.play_count = 3;
        lay_out(&ui, &deck, 6, liked(), vec![favourite]);
        assert_eq!(poster.get_stats().row_count(), 2);
        assert_eq!(poster.get_favourite().plays, "3 次");

        lay_out(
            &ui,
            &deck,
            3,
            ViewSource::Recent,
            vec![track_with_id("a")],
        );
        assert_eq!(poster.get_stats().row_count(), 0);
        assert_eq!(poster.get_favourite().plays, "");
        assert_eq!(poster.get_note(), "最近放过的 1 首");

        ui.global::<Shell>().set_destination(8);
        load_section(&ui.as_weak(), &deck, 8);
        assert_eq!(poster.get_note(), "");
    }
}

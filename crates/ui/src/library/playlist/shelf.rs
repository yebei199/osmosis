//! 「我的歌单」那一页手上的东西:列表本身,与每个歌单的封面取谁的。
//!
//! 我们自己的歌单没有封面(契约里是 `None`),借它第一首有封面的歌的。那要有这个歌单的
//! 曲目才知道,所以只看本机缓存里上次打开时存的那份:没打开过的就没有,不为一张图去取
//! 整份歌单。平台歌单(搜到的)自己带着地址。

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use app_core::{PlaylistDto, TrackDto};
use slint::ComponentHandle;

use super::rules::{SORTS, Source, cached_tracks_of};
use crate::imagery::artwork::{
    self, Artwork, Cover, Owner,
};
use crate::{Library, MainWindow};

/// 歌单架。克隆出来的是同一份。
#[derive(Clone, Default)]
pub struct Shelf {
    lists: Rc<RefCell<Vec<PlaylistDto>>>,
    /// 借来的封面地址。`None` 是查过了、手上没有;不在表里是还没查。
    borrowed: Rc<RefCell<HashMap<Owner, Option<String>>>>,
    artwork: Artwork,
}

impl Shelf {
    pub fn artwork(&self) -> &Artwork {
        &self.artwork
    }

    /// 换上一份新列表:手上有的封面当场摆进行里,再说一声列表变了。
    pub fn stock(
        &self,
        ui: &MainWindow,
        lists: Vec<PlaylistDto>,
    ) {
        *self.lists.borrow_mut() = lists;
        artwork::apply(ui, &self.artwork);
        ui.global::<Library>().invoke_playlists_changed();
    }

    /// 架上最前面 `most` 张互不相同的封面地址。
    ///
    /// 碰到还没查过的就停:跳过它的话,它的封面一到,海报的颜色又要换一次。
    pub fn front_covers(&self, most: usize) -> Vec<String> {
        let borrowed = self.borrowed.borrow();
        let mut covers = Vec::new();
        for list in self.lists.borrow().iter() {
            if covers.len() == most {
                break;
            }
            let cover = match given(list) {
                Some(url) => Some(url.to_owned()),
                None => match borrowed.get(&owner_of(list))
                {
                    Some(found) => found.clone(),
                    None => break,
                },
            };
            if let Some(url) = cover
                && !covers.contains(&url)
            {
                covers.push(url);
            }
        }
        covers
    }

    /// 架上有几个歌单。
    pub fn count(&self) -> usize {
        self.lists.borrow().len()
    }

    /// 一张歌单卡滑进了可见区,它要封面。`url` 是平台给它的地址,没有就是空串。
    fn want_cover(
        &self,
        ui: &MainWindow,
        owner: Owner,
        url: &str,
    ) {
        if !url.is_empty() {
            artwork::ensure(
                ui,
                &self.artwork,
                &owner,
                Cover::Own(url.to_owned()),
            );
        } else if Source::from_index(owner.source)
            != Source::Platform
        {
            let _ = slint::spawn_local(borrow(
                ui.as_weak(),
                self.clone(),
                owner,
            ));
        }
    }

    /// 记下借来的地址(或者「没有」)。和上次不一样就说一声:海报叠的正是最前面这几张。
    fn lend(
        &self,
        ui: &MainWindow,
        owner: Owner,
        found: Option<String>,
    ) {
        if let Some(url) = &found {
            artwork::ensure(
                ui,
                &self.artwork,
                &owner,
                Cover::Borrowed(url.clone()),
            );
        }
        let was = self
            .borrowed
            .borrow_mut()
            .insert(owner, found.clone());
        if was != Some(found) {
            ui.global::<Library>()
                .invoke_playlists_changed();
        }
    }
}

/// 从本机缓存里找一张借给它。每种排序各存各的,先看默认那份。
async fn borrow(
    weak: slint::Weak<MainWindow>,
    shelf: Shelf,
    owner: Owner,
) {
    let source = Source::from_index(owner.source);
    let mut found = None;
    for (sort, _) in SORTS {
        let stored =
            cached_tracks_of(source, &owner.id, sort).await;
        found = stored
            .as_ref()
            .and_then(|stored| first_cover(&stored.tracks));
        if found.is_some() {
            break;
        }
    }
    if let Some(ui) = weak.upgrade() {
        shelf.lend(&ui, owner, found);
    }
}

fn first_cover(tracks: &[TrackDto]) -> Option<String> {
    tracks
        .iter()
        .filter_map(|track| track.cover.as_ref())
        .find(|url| !url.is_empty())
        .cloned()
}

/// 平台给这个歌单的封面。
fn given(list: &PlaylistDto) -> Option<&str> {
    list.cover.as_deref().filter(|url| !url.is_empty())
}

fn owner_of(list: &PlaylistDto) -> Owner {
    Owner {
        source: Source::from_dto(list.source).to_index(),
        id: list.id.clone(),
    }
}

/// 接上歌单卡要封面的那一声。「我的歌单」与搜到的歌单是同一种卡,共用这一处。
pub fn bind_shelf(ui: &MainWindow, shelf: &Shelf) {
    let shelf = shelf.clone();
    let weak = ui.as_weak();
    ui.global::<Library>().on_needs_cover(
        move |id, source, url| {
            let Some(ui) = weak.upgrade() else { return };
            let owner = Owner {
                source,
                id: id.to_string(),
            };
            shelf.want_cover(&ui, owner, &url);
        },
    );
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use app_core::PlaylistSource;
    use similar_asserts::assert_eq;

    use super::*;

    fn list(
        source: PlaylistSource,
        id: &str,
        cover: Option<&str>,
        track_count: i32,
    ) -> PlaylistDto {
        PlaylistDto {
            source,
            id: id.to_owned(),
            name: "歌单".to_owned(),
            cover: cover.map(str::to_owned),
            track_count,
        }
    }

    fn local(id: &str) -> PlaylistDto {
        list(PlaylistSource::Local, id, None, 3)
    }

    /// 摆着这几个歌单的架子,与「列表变了」喊过几声。
    fn stocked(
        lists: Vec<PlaylistDto>,
    ) -> (MainWindow, Shelf, Rc<Cell<i32>>) {
        let ui = MainWindow::new().expect("建不出主窗口");
        let said = Rc::new(Cell::new(0));
        let count = said.clone();
        ui.global::<Library>().on_playlists_changed(
            move || count.set(count.get() + 1),
        );
        let shelf = Shelf::default();
        shelf.stock(&ui, lists);
        (ui, shelf, said)
    }

    /// 还没查过的歌单挡住后面的;查过没有的跳过;重复的只算一张。
    #[test]
    fn front_covers_come_in_shelf_order() {
        i_slint_backend_testing::init_no_event_loop();
        let (ui, shelf, _) = stocked(vec![
            local("1"),
            local("2"),
            list(
                PlaylistSource::Platform,
                "3",
                Some("three"),
                1,
            ),
            local("4"),
            local("5"),
        ]);
        let lend = |id: &str, url: Option<&str>| {
            shelf.lend(
                &ui,
                owner_of(&local(id)),
                url.map(str::to_owned),
            );
        };
        assert!(shelf.front_covers(3).is_empty());

        lend("1", None);
        assert!(shelf.front_covers(3).is_empty());

        lend("2", Some("two"));
        assert_eq!(shelf.front_covers(3), ["two", "three"]);

        lend("4", Some("two"));
        lend("5", Some("five"));
        assert_eq!(
            shelf.front_covers(3),
            ["two", "three", "five"]
        );
        assert_eq!(shelf.front_covers(1), ["two"]);
    }

    /// 借到的封面和上次一样就不再喊:卡片每次滑进来都会查一遍。
    #[test]
    fn only_a_different_cover_is_news() {
        i_slint_backend_testing::init_no_event_loop();
        let (ui, shelf, said) = stocked(vec![local("1")]);
        assert_eq!(said.get(), 1, "列表换了要说一声");
        let owner = owner_of(&local("1"));

        shelf.lend(&ui, owner.clone(), None);
        assert_eq!(said.get(), 2, "查过没有也是消息");
        shelf.lend(&ui, owner.clone(), None);
        assert_eq!(said.get(), 2);
        shelf.lend(
            &ui,
            owner.clone(),
            Some("a".to_owned()),
        );
        assert_eq!(said.get(), 3);
        shelf.lend(
            &ui,
            owner.clone(),
            Some("a".to_owned()),
        );
        assert_eq!(said.get(), 3);
        assert_eq!(
            shelf.artwork().url(&owner).as_deref(),
            Some("a")
        );
    }

    #[test]
    fn the_first_track_with_a_cover_lends_it() {
        let track = |cover: Option<&str>| TrackDto {
            artist_identities: Vec::new(),
            platform: "netease".to_owned(),
            id: "1".to_owned(),
            title: "歌".to_owned(),
            alias: None,
            artists: Vec::new(),
            cover: cover.map(str::to_owned),
            duration_ms: 0,
            album: None,
            facets: Default::default(),
        };
        assert_eq!(
            first_cover(&[
                track(None),
                track(Some("")),
                track(Some("a")),
                track(Some("b")),
            ])
            .as_deref(),
            Some("a")
        );
        assert_eq!(first_cover(&[track(None)]), None);
    }
}

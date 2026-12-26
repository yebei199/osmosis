//! 歌单封面:取一次、记住、下次直接给。
//!
//! 两级:进程内一张表,以及磁盘上一个目录(见 `docs/adr/0015` —— 客户端不建库,
//! 封面落磁盘)。表按歌单记;磁盘上按什么记,要看这张封面是谁的(见 [`Cover`])。
//!
//! 取不到就没有图 —— 封面是装饰,拿不到它不该挡住任何事(与 `crate::imagery::cover`
//! 同一条规矩:CDN 过期后回的是 HTML 错误页,不是图)。

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

use slint::ComponentHandle;

use super::cover::{
    ThumbnailPixels, from_disk, from_network,
};
use super::thumbnail;
use crate::Library;
use crate::{MainWindow, PlaylistRow};

/// 歌单卡上那张方封面的边长上限。宽屏一格约 185px,手机两格各约 190px、三倍屏,
/// 取中间:桌面上够清楚,手机上略软,一张 400KB。
const CARD_SIZE: u32 = 320;

/// 内存里最多留几张,满了丢最早取的。约 25MB;已经摆在行里的不受影响。
const CAPACITY: usize = 64;

/// 哪个歌单:来源(`PlaylistRow.source`)与标识。标识只在同一个来源里唯一,
/// 单拿它当键,本地的 3 会顶着平台的 3 的封面。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Owner {
    pub source: i32,
    pub id: String,
}

impl Owner {
    fn of(row: &PlaylistRow) -> Self {
        Self {
            source: row.source,
            id: row.id.to_string(),
        }
    }
}

/// 一张歌单封面的地址,以及它是谁的 —— 后者决定磁盘上按什么记。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cover {
    /// 平台给这个歌单的。CDN 会换地址,所以按歌单标识存。
    Own(String),
    /// 借它第一首歌的。歌会换,所以按地址存,和曲目缩略图放在一起:那里启动时会削。
    Borrowed(String),
}

impl Cover {
    fn url(&self) -> &str {
        match self {
            Self::Own(url) | Self::Borrowed(url) => url,
        }
    }

    fn file(&self, owner: &Owner) -> Option<File> {
        match self {
            Self::Own(_) => {
                cache_name(&owner.id).map(|name| {
                    File::Playlist(format!("{name}-card"))
                })
            }
            Self::Borrowed(url) => {
                thumbnail::cache_name(url).map(|name| {
                    File::Track(format!("{name}-card"))
                })
            }
        }
    }
}

/// 磁盘上的一份。名字带着「-card」:同一个目录里还有 96px 的缩略图。
#[derive(Clone, Debug, PartialEq, Eq)]
enum File {
    Playlist(String),
    Track(String),
}

impl File {
    fn load(&self) -> Option<Vec<u8>> {
        match self {
            Self::Playlist(name) => api::load_artwork(name),
            Self::Track(name) => {
                api::load_track_artwork(name)
            }
        }
    }

    fn save(&self, bytes: &[u8]) {
        match self {
            Self::Playlist(name) => {
                api::save_artwork(name, bytes);
            }
            Self::Track(name) => {
                api::save_track_artwork(name, bytes);
            }
        }
    }
}

/// 进程内的封面表。克隆出来的是同一份。
#[derive(Clone, Default)]
pub struct Artwork {
    pictures: Rc<RefCell<VecDeque<(Owner, slint::Image)>>>,
    /// 已经在取的那些,免得同一个歌单被连点几次就发几次请求。
    inflight: Rc<RefCell<HashSet<Owner>>>,
    /// 每个歌单此刻该用哪张。海报要照它取一张大的(见 `music::poster`)。
    covers: Rc<RefCell<HashMap<Owner, Cover>>>,
}

/// 歌单标识变成一个安全的文件名。
///
/// 这个标识来自平台,而它会成为路径的一段 —— 不过滤的话,一个
/// `../../` 就能让缓存写到目录外面去。只留 ASCII 字母数字与 `-_`,
/// 别的一律换成 `_`;空标识返回 `None`,那种东西不该有缓存文件。
pub fn cache_name(playlist_id: &str) -> Option<String> {
    if playlist_id.is_empty() {
        return None;
    }

    Some(
        playlist_id
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric()
                    || c == '-'
                    || c == '_'
                {
                    c
                } else {
                    '_'
                }
            })
            .collect(),
    )
}

impl Artwork {
    /// 已经有的那一张。
    fn get(&self, owner: &Owner) -> Option<slint::Image> {
        self.pictures
            .borrow()
            .iter()
            .find(|(known, _)| known == owner)
            .map(|(_, picture)| picture.clone())
    }

    /// 这个歌单的封面地址;没有封面、或者还没人要过就是 `None`。
    pub fn url(&self, owner: &Owner) -> Option<String> {
        self.covers
            .borrow()
            .get(owner)
            .map(|cover| cover.url().to_owned())
    }

    /// 记住一张。
    fn put(&self, owner: Owner, picture: slint::Image) {
        self.drop_picture(&owner);
        let mut pictures = self.pictures.borrow_mut();
        pictures.push_back((owner, picture));
        while pictures.len() > CAPACITY {
            pictures.pop_front();
        }
    }

    fn drop_picture(&self, owner: &Owner) {
        self.pictures
            .borrow_mut()
            .retain(|(known, _)| known != owner);
    }

    /// 占住「在取」的名额;已经在路上了就是 `false`。
    fn claim(&self, owner: &Owner) -> bool {
        self.inflight.borrow_mut().insert(owner.clone())
    }

    fn release(&self, owner: &Owner) {
        self.inflight.borrow_mut().remove(owner);
    }

    /// 这张图还是不是这个歌单此刻该用的。取图的路上封面可能已经换了。
    fn still_wants(
        &self,
        owner: &Owner,
        cover: &Cover,
    ) -> bool {
        self.covers.borrow().get(owner) == Some(cover)
    }
}

/// 确保某个歌单的封面在手上,拿到之后把列表里对应那一行填上。
///
/// 三步依次问:内存里有吗 → 磁盘上有吗 → 向 CDN 要。只有第一步在 UI 线程上
/// 答;后两步的读盘与解码都在后台(#117)。
pub fn ensure(
    ui: &MainWindow,
    art: &Artwork,
    owner: &Owner,
    cover: Cover,
) {
    if cover.url().is_empty() {
        return;
    }
    let was = art
        .covers
        .borrow_mut()
        .insert(owner.clone(), cover.clone());
    // 借来的那张换了一首歌:手上的是上一首的
    if let (
        Some(Cover::Borrowed(old)),
        Cover::Borrowed(new),
    ) = (&was, &cover)
        && old != new
    {
        art.drop_picture(owner);
    }
    if art.get(owner).is_some() {
        // 行可能是刚建的(又搜了一次),图却早就在手上
        apply(ui, art);
        return;
    }
    if art.claim(owner) {
        let _ = slint::spawn_local(load(
            ui.as_weak(),
            art.clone(),
            owner.clone(),
            cover,
        ));
    }
}

/// 先问磁盘,没有再上网;拿到了摆上。
async fn load(
    weak: slint::Weak<MainWindow>,
    art: Artwork,
    owner: Owner,
    cover: Cover,
) {
    let file = cover.file(&owner);
    let on_disk = file.clone();
    let cached = api::off_thread(move || {
        let file = on_disk?;
        let (pixels, rewrite) =
            from_disk(&file.load()?, CARD_SIZE)?;
        if let Some(png) = rewrite {
            file.save(&png);
        }
        Some(pixels)
    })
    .await
    .flatten();

    let pixels = match cached {
        Some(pixels) => Some(pixels),
        None => download(cover.url(), file).await,
    };
    art.release(&owner);

    let Some(ui) = weak.upgrade() else { return };
    if !art.still_wants(&owner, &cover) {
        // 取图的路上封面换了,而名额一直占着:现在替它去取新的那张
        let now = art.covers.borrow().get(&owner).cloned();
        if let Some(now) = now {
            ensure(&ui, &art, &owner, now);
        }
        return;
    }
    let Some(pixels) = pixels else {
        return;
    };
    art.put(owner, slint::Image::from_rgba8(pixels));
    apply(&ui, &art);
}

/// 向 CDN 要一张,后台解码并落盘。
async fn download(
    url: &str,
    file: Option<File>,
) -> Option<ThumbnailPixels> {
    let Ok(bytes) = api::fetch_bytes(url).await else {
        // 封面取不到是常态,不是故障:CDN 会过期,也会挡住不常见的 UA
        log::debug!("取封面失败: {url}");
        return None;
    };

    api::off_thread(move || {
        let (pixels, store) =
            from_network(&bytes, CARD_SIZE)?;
        if let Some(file) = file
            && let Some(png) = store
        {
            file.save(&png);
        }
        Some(pixels)
    })
    .await
    .flatten()
}

/// 把手上有的封面填进列表里对应的行。
///
/// 每次有新图就整表扫一遍,而不是记住"这张图是第几行"—— 行会因为刷新、
/// 搜索、改名而换位置,记下的下标随时会指向另一个歌单。
pub fn apply(ui: &MainWindow, art: &Artwork) {
    use slint::Model as _;

    for rows in [
        ui.global::<Library>().get_playlists(),
        ui.global::<Library>().get_found_playlists(),
    ] {
        for i in 0..rows.row_count() {
            let Some(mut row) = rows.row_data(i) else {
                continue;
            };
            let Some(picture) = art.get(&Owner::of(&row))
            else {
                continue;
            };
            if row.cover != picture {
                row.cover = picture;
                rows.set_row_data(i, row);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use similar_asserts::assert_eq;

    use super::*;

    /// 歌单标识变成文件名时,路径分隔符与相对路径一律被吃掉。
    ///
    /// 这个标识来自平台,而它会成为路径的一段 —— 不过滤的话,一个 `../../`
    /// 就能让缓存写到目录外面去。与 bang-dream 的凭据分片同一个理由。
    #[test]
    fn a_cache_name_cannot_escape_its_directory() {
        assert_eq!(
            cache_name("../../etc/passwd").as_deref(),
            Some("______etc_passwd")
        );
        assert_eq!(
            cache_name("a/b").as_deref(),
            Some("a_b")
        );
        assert!(
            !cache_name("../x").unwrap().contains('/'),
            "结果里不该还剩路径分隔符"
        );
    }

    /// 正常的标识原样通过 —— 平台歌单是数字,本地歌单是整数主键。
    #[test]
    fn an_ordinary_id_is_left_alone() {
        assert_eq!(
            cache_name("24381616").as_deref(),
            Some("24381616")
        );
        assert_eq!(
            cache_name("163").as_deref(),
            Some("163")
        );
    }

    /// 空标识没有缓存文件,不特判的话它会和别的空串挤在同一个文件上。
    #[test]
    fn an_empty_id_has_no_cache_file() {
        assert_eq!(cache_name(""), None);
    }

    /// 平台歌单换了 CDN 地址还是那一份;借来的封面换了一首歌就是另一份。
    #[test]
    fn a_borrowed_cover_is_filed_by_its_address() {
        let owner = platform("163");
        let own = |url: &str| {
            Cover::Own(url.to_owned()).file(&owner)
        };
        let borrowed = |url: &str| {
            Cover::Borrowed(url.to_owned()).file(&owner)
        };

        assert!(own("a").is_some());
        assert_eq!(own("a"), own("b"));
        assert!(borrowed("a").is_some());
        assert_ne!(borrowed("a"), borrowed("b"));
        assert_ne!(own("a"), borrowed("a"));
    }

    // ── 取一次的那道闸([`ensure`] 与 [`apply`])──
    //
    // 三步依次问:内存 → 磁盘 → CDN。前两步答得上就不该有第三步,而多发的
    // 那几次请求在界面上一点痕迹都没有 —— 只有那张表说得出到底问到了哪一步。

    use slint::{Model as _, ModelRc, VecModel};

    use crate::{Session, Shell};

    const LOCAL: i32 = 2;

    fn platform(id: &str) -> Owner {
        Owner {
            source: 1,
            id: id.to_owned(),
        }
    }

    fn own(url: &str) -> Cover {
        Cover::Own(url.to_owned())
    }

    fn borrowed(url: &str) -> Cover {
        Cover::Borrowed(url.to_owned())
    }

    /// 一张 1×1 的图。有没有图才是被测的东西,画的什么无关紧要。
    fn image() -> slint::Image {
        slint::Image::from_rgba8(
            slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(
                1, 1,
            ),
        )
    }

    /// 一行平台歌单,封面槽空着。
    fn row(id: &str) -> PlaylistRow {
        PlaylistRow {
            id: id.into(),
            name: "歌单".into(),
            source: 1,
            ..Default::default()
        }
    }

    /// 无头音乐页,「我的歌单」里摆着这几行。
    fn window_with(rows: Vec<PlaylistRow>) -> MainWindow {
        i_slint_backend_testing::init_no_event_loop();
        let ui = MainWindow::new().expect("建不出主窗口");
        ui.global::<Session>().set_logged_in(true);
        ui.global::<Shell>().set_destination(0);
        ui.global::<Library>().set_playlists(ModelRc::new(
            VecModel::from(rows),
        ));
        ui
    }

    /// 第几行的封面有多宽,没有就是 0。
    fn cover_width(ui: &MainWindow, index: usize) -> u32 {
        ui.global::<Library>()
            .get_playlists()
            .row_data(index)
            .expect("这一行该在")
            .cover
            .size()
            .width
    }

    /// 平台没给封面时不占「正在取」的名额。
    ///
    /// 占了的话,以后这个歌单**真的**有封面了也再取不到 —— 那张表只增不减,
    /// 而空 URL 根本没有请求会回来把它释放掉。
    #[test]
    fn a_playlist_without_a_cover_is_never_claimed() {
        let ui = window_with(vec![row("163")]);
        let art = Artwork::default();

        ensure(&ui, &art, &platform("163"), own(""));

        assert!(
            art.claim(&platform("163")),
            "空 URL 什么都没发出去,不该把这个歌单占住"
        );
        assert_eq!(art.url(&platform("163")), None);
    }

    /// 内存里已经有的那张不再取一遍,而且当场摆进行里。
    ///
    /// 卡片每次滑进来都会问一遍;又搜一次时行是新建的,图却早就在手上。
    #[test]
    fn a_cover_already_in_memory_is_not_fetched_again() {
        let ui = window_with(vec![row("163")]);
        let art = Artwork::default();
        let owner = platform("163");
        art.put(owner.clone(), image());

        ensure(&ui, &art, &owner, own("https://cdn/1.jpg"));

        assert!(
            art.claim(&owner),
            "手上已经有图了,不该再发一次请求"
        );
        assert_eq!(cover_width(&ui, 0), 1);
    }

    /// 同一个歌单连着问几次只发一次请求。
    ///
    /// 卡片滑出去又滑回来,每一下都会走到这里 —— 没有这道闸就是几条
    /// 并发的下载抢同一张图,而它们最后写进的是同一格。
    #[test]
    fn a_cover_already_on_its_way_is_not_asked_for_twice() {
        let ui = window_with(vec![row("163")]);
        let art = Artwork::default();
        let owner = platform("163");

        ensure(&ui, &art, &owner, own("https://cdn/1.jpg"));
        ensure(&ui, &art, &owner, own("https://cdn/1.jpg"));

        assert!(
            !art.claim(&owner),
            "第一次就该把这个歌单占住,后面几次才有东西可挡"
        );
        assert!(
            art.get(&owner).is_none(),
            "图还在路上,这时不该有任何东西被摆进内存表"
        );
    }

    /// 本地歌单的第一首换了:借来的旧封面作废,路上那张旧的回来也不要。
    #[test]
    fn a_new_first_track_replaces_the_borrowed_cover() {
        let ui = window_with(Vec::new());
        let art = Artwork::default();
        let owner = Owner {
            source: LOCAL,
            id: "3".to_owned(),
        };
        ensure(&ui, &art, &owner, borrowed("old"));
        art.put(owner.clone(), image());

        ensure(&ui, &art, &owner, borrowed("new"));

        assert!(art.get(&owner).is_none());
        assert_eq!(art.url(&owner).as_deref(), Some("new"));
        assert!(!art.still_wants(&owner, &borrowed("old")));
        assert!(art.still_wants(&owner, &borrowed("new")));
    }

    /// 手上的封面按来源与标识回填到行里,而不是按下标。
    ///
    /// 行会因为刷新、搜索、改名而换位置;本地歌单又会撞上平台歌单的标识 ——
    /// 认错了,列表里显示的就是别人的封面,两边都不报错。
    #[test]
    fn covers_are_filled_in_by_owner_not_by_position() {
        let ui = window_with(vec![
            row("163"),
            PlaylistRow {
                source: LOCAL,
                ..row("24381616")
            },
            row("24381616"),
        ]);
        let art = Artwork::default();
        art.put(platform("24381616"), image());

        apply(&ui, &art);

        assert_eq!(
            cover_width(&ui, 0),
            0,
            "手上没有这个歌单的图,第一行不该被填上别人的"
        );
        assert_eq!(
            cover_width(&ui, 1),
            0,
            "同一个标识的本地歌单是另一个歌单"
        );
        assert_eq!(cover_width(&ui, 2), 1);
    }

    /// 表有上限:搜了很多次歌单,最早那几张先走。
    #[test]
    fn the_oldest_pictures_are_dropped_past_the_capacity() {
        let art = Artwork::default();
        for index in 0..=CAPACITY {
            art.put(platform(&index.to_string()), image());
        }
        assert_eq!(art.pictures.borrow().len(), CAPACITY);
        assert!(art.get(&platform("0")).is_none());
        assert!(art.get(&platform("1")).is_some());
    }
}

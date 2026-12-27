//! 屏蔽规则的客户端侧(#161):手上一份规则,队列前进时拿它跳过命中的歌;
//! 歌曲菜单、歌手页的「屏蔽」与「已屏蔽」页的「恢复」也在这里接。
//!
//! 服务端过滤未来响应；本地规则同时供已有队列和电台批次过滤。
//! 保存成功才通知 music 切歌、移除条目并刷新，失败保持播放。

use std::cell::RefCell;
use std::rc::Rc;

use app_core::{BlockKind, BlockRuleDto, TrackDto};
use slint::{ComponentHandle, VecModel};

use crate::BlockGroup;
use crate::BlockRow;
use crate::Library;
use crate::MainWindow;
use crate::library::liked::{LikedSet, is_liked};

/// 这个账号的屏蔽规则。启动时、进设置页时拉一次,本机建、删之后就地改。
pub type BlockSet = Rc<RefCell<Vec<BlockRuleDto>>>;

/// 这首歌命不命中手上的规则。歌手规则不管手上那份红心里的歌。
pub fn hits(
    set: &BlockSet,
    liked: &LikedSet,
    track: &TrackDto,
) -> bool {
    app_core::blocks::hits(
        &set.borrow(),
        track,
        is_liked(liked, &track.id),
    )
}

/// 接上建、删、重拉,并先拉一次。`reload` 把当前视图重取一遍 —— 视图归
/// `crate::music`,这边只喊它。
pub fn bind(
    ui: &MainWindow,
    set: &BlockSet,
    reload: impl Fn(&MainWindow) + Clone + 'static,
) {
    refresh(set, ui);

    let (weak, held) = (ui.as_weak(), set.clone());
    ui.global::<Library>().on_refresh_blocks(move || {
        if let Some(ui) = weak.upgrade() {
            refresh(&held, &ui);
        }
    });

    let (weak, held, again) =
        (ui.as_weak(), set.clone(), reload.clone());
    ui.global::<Library>().on_block_track(
        move |id, title| {
            create(
                &weak,
                &held,
                again.clone(),
                BlockKind::Track,
                id.to_string(),
                title.to_string(),
            );
        },
    );

    let (weak, held, again) =
        (ui.as_weak(), set.clone(), reload.clone());
    ui.global::<Library>().on_block_artist(move |name| {
        create(
            &weak,
            &held,
            again.clone(),
            BlockKind::Artist,
            name.to_string(),
            name.to_string(),
        );
    });

    let (weak, held, again) =
        (ui.as_weak(), set.clone(), reload.clone());
    ui.global::<Library>().on_block_tag(move |name| {
        create(
            &weak,
            &held,
            again.clone(),
            BlockKind::Tag,
            name.to_string(),
            name.to_string(),
        );
    });

    let (weak, held) = (ui.as_weak(), set.clone());
    ui.global::<Library>().on_unblock(move |id| {
        let (weak, held, again) =
            (weak.clone(), held.clone(), reload.clone());
        let id = id.to_string();
        let _ = slint::spawn_local(async move {
            let done = api::delete_block(&id).await;
            let Some(ui) = weak.upgrade() else { return };
            match done {
                Ok(()) => {
                    held.borrow_mut()
                        .retain(|rule| rule.id != id);
                    project(&held, &ui);
                    again(&ui);
                }
                Err(err) => report(&ui, &err, "恢复失败"),
            }
        });
    });
}

/// 「已屏蔽」页按屏蔽原因分的组,次序见 [`REASONS`]。没有规则的原因不出现;
/// 组里先建的在前。
pub fn to_groups(
    rules: &[BlockRuleDto],
) -> Vec<BlockGroup> {
    REASONS
        .iter()
        .filter_map(|(kind, subject, reason)| {
            let rows: Vec<BlockRow> = rules
                .iter()
                .filter(|rule| rule.kind == *kind)
                .map(|rule| BlockRow {
                    id: rule.id.as_str().into(),
                    label: rule.label.as_str().into(),
                })
                .collect();
            (!rows.is_empty()).then(|| BlockGroup {
                reason: format!(
                    "{reason} · {}",
                    rows.len()
                )
                .into(),
                subject: *subject,
                rows: slint::ModelRc::new(VecModel::from(
                    rows,
                )),
            })
        })
        .collect()
}

// `BlockGroup.subject` 的取值,编号见 types.slint。
const ARTIST: i32 = 0;
const SONG: i32 = 1;
const TAG: i32 = 2;

/// 每种规则屏蔽的是什么,以及对应的屏蔽原因。前三条是「不想听」对话框里选的那句话,
/// 原样摆回来;规则的种类就记着当初选的是哪句,不用另存一列。
const REASONS: [(BlockKind, i32, &str); 5] = [
    (BlockKind::Artist, ARTIST, "不想再听这个歌手"),
    (
        BlockKind::SongVersions,
        SONG,
        "不想再听这首歌（含其他版本）",
    ),
    (BlockKind::Song, SONG, "太难听了"),
    (BlockKind::Track, SONG, "屏蔽这一首"),
    (BlockKind::Tag, TAG, "屏蔽这个标签"),
];

fn kind_text(kind: BlockKind) -> &'static str {
    match kind {
        BlockKind::Artist => "歌手",
        BlockKind::Tag => "标签",
        BlockKind::Track => "单曲",
        BlockKind::Song => "歌曲",
        BlockKind::SongVersions => "歌曲（含其他版本）",
    }
}

/// 拉一次全部规则。失败只写日志:拿不到规则只是队列不跳过,不该挡住听歌。
fn refresh(set: &BlockSet, ui: &MainWindow) {
    let (set, weak) = (set.clone(), ui.as_weak());
    let _ = slint::spawn_local(async move {
        match api::blocks().await {
            Ok(dto) => {
                // 同一份规则不换 model，保住正在读取或点击的设置行。
                if *set.borrow() == dto.rules {
                    return;
                }
                *set.borrow_mut() = dto.rules;
                if let Some(ui) = weak.upgrade() {
                    project(&set, &ui);
                }
            }
            Err(err) => log::warn!("取屏蔽规则失败: {err}"),
        }
    });
}

/// 建一条规则:成了就记进手上那份、提示一声、重取当前视图。
fn create(
    weak: &slint::Weak<MainWindow>,
    set: &BlockSet,
    reload: impl Fn(&MainWindow) + 'static,
    kind: BlockKind,
    value: String,
    label: String,
) {
    create_rule(
        weak,
        set,
        reload,
        app_core::NewBlockRuleDto {
            kind,
            value,
            label: Some(label),
            disliked_track: None,
        },
    );
}

fn create_rule(
    weak: &slint::Weak<MainWindow>,
    set: &BlockSet,
    reload: impl Fn(&MainWindow) + 'static,
    body: app_core::NewBlockRuleDto,
) {
    let (weak, set) = (weak.clone(), set.clone());
    let _ = slint::spawn_local(async move {
        let created = api::create_dislike(body).await;
        let Some(ui) = weak.upgrade() else { return };
        match created {
            Ok(created) => {
                let text = blocked_text(&created);
                let rule = created.rule;
                let mut held = set.borrow_mut();
                if !held
                    .iter()
                    .any(|known| known.id == rule.id)
                {
                    held.push(rule);
                }
                drop(held);
                project(&set, &ui);
                crate::notice::show(&ui, text);
                reload(&ui);
            }
            Err(err) => report(&ui, &err, "屏蔽失败"),
        }
    });
}

/// 屏蔽成功后说的那句。有红心因此留下的,说清它们不会跟着消失。
fn blocked_text(
    created: &app_core::CreatedBlockDto,
) -> String {
    let rule = &created.rule;
    let after = match created.kept_liked {
        0 => "可在「已屏蔽」页恢复".to_owned(),
        kept => format!("你的 {kept} 首红心会保留"),
    };
    format!(
        "已屏蔽{}「{}」,{after}",
        kind_text(rule.kind),
        rule.label
    )
}

fn project(set: &BlockSet, ui: &MainWindow) {
    ui.global::<Library>().set_block_groups(
        slint::ModelRc::new(VecModel::from(to_groups(
            &set.borrow(),
        ))),
    );
}

/// 报一次失败。走横幅,不走播放状态行(见 `crate::notice`)。
fn report(
    ui: &MainWindow,
    err: &api::ApiError,
    what: &str,
) {
    if crate::pages::account::handle_session_expiry(ui, err)
    {
        return;
    }
    crate::notice::show(ui, format!("{what}: {err}"));
}

/// 抽屉与列表菜单共用理由和多歌手选择，保存成功才通知音乐层。
pub fn bind_dislike(
    ui: &MainWindow,
    set: &BlockSet,
    lookup: impl Fn(&str) -> Option<TrackDto> + 'static,
    saved: impl Fn(&MainWindow) + Clone + 'static,
) {
    let selected = Rc::new(RefCell::new(None::<TrackDto>));
    let (weak, held) = (ui.as_weak(), selected.clone());
    ui.global::<Library>().on_open_dislike(move |id| {
        let Some(ui) = weak.upgrade() else { return };
        let Some(track) = lookup(id.as_str()) else {
            return;
        };
        let names = app_core::track_artists(&track)
            .into_iter()
            .map(|artist| artist.name.into())
            .collect::<Vec<slint::SharedString>>();
        *held.borrow_mut() = Some(track);
        ui.global::<Library>().set_dislike_artists(
            slint::ModelRc::new(VecModel::from(names)),
        );
        ui.global::<Library>()
            .set_dislike_pick_artist(false);
        ui.global::<Library>().set_dislike_open(true);
    });
    let (weak, held, rules, again) = (
        ui.as_weak(),
        selected.clone(),
        set.clone(),
        saved.clone(),
    );
    ui.global::<Library>().on_choose_dislike(
        move |reason| {
            let Some(ui) = weak.upgrade() else { return };
            let Some(track) = held.borrow().clone() else {
                return;
            };
            let artists = app_core::track_artists(&track);
            let body = match reason {
                0 if artists.len() > 1 => {
                    ui.global::<Library>()
                        .set_dislike_pick_artist(true);
                    return;
                }
                0 => {
                    let Some(artist) =
                        artists.into_iter().next()
                    else {
                        return;
                    };
                    app_core::artist_dislike(artist)
                }
                1 => app_core::song_dislike(&track, true),
                2 => app_core::song_dislike(&track, false),
                _ => return,
            };
            ui.global::<Library>().set_dislike_open(false);
            create_rule(&weak, &rules, again.clone(), body);
        },
    );
    let (weak, held, set) =
        (ui.as_weak(), selected, set.clone());
    ui.global::<Library>().on_choose_dislike_artist(
        move |index| {
            let Some(ui) = weak.upgrade() else { return };
            let Some(track) = held.borrow().clone() else {
                return;
            };
            let Ok(index) = usize::try_from(index) else {
                return;
            };
            let Some(artist) =
                app_core::track_artists(&track)
                    .get(index)
                    .cloned()
            else {
                return;
            };
            ui.global::<Library>().set_dislike_open(false);
            create_rule(
                &weak,
                &set,
                saved.clone(),
                app_core::artist_dislike(artist),
            );
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(
        id: &str,
        kind: BlockKind,
        label: &str,
    ) -> BlockRuleDto {
        BlockRuleDto {
            id: id.to_owned(),
            kind,
            value: "123456".to_owned(),
            label: label.to_owned(),
        }
    }

    fn labels(group: &BlockGroup) -> Vec<String> {
        use slint::Model as _;
        group
            .rows
            .iter()
            .map(|row| row.label.to_string())
            .collect()
    }

    /// 留下了红心就说几首,没有就照旧指去恢复的地方。
    #[test]
    fn the_notice_counts_the_likes_that_stay() {
        let said = |kept_liked| {
            blocked_text(&app_core::CreatedBlockDto {
                rule: rule("1", BlockKind::Artist, "某人"),
                kept_liked,
            })
        };

        assert_eq!(
            said(3),
            "已屏蔽歌手「某人」,你的 3 首红心会保留"
        );
        assert_eq!(
            said(0),
            "已屏蔽歌手「某人」,可在「已屏蔽」页恢复"
        );
    }

    /// 同一原因的规则进同一组,组带条数,单曲显示标题而不是那串 id。
    #[test]
    fn rules_are_grouped_by_the_reason_they_were_blocked_for()
     {
        let groups = to_groups(&[
            rule("1", BlockKind::Song, "晴天"),
            rule("2", BlockKind::Artist, "某人"),
            rule("3", BlockKind::Song, "七里香"),
        ]);

        assert_eq!(groups.len(), 2, "没有规则的原因不出现");
        assert_eq!(
            groups[0].reason,
            "不想再听这个歌手 · 1"
        );
        assert_eq!(labels(&groups[0]), ["某人"]);
        assert_eq!(groups[1].reason, "太难听了 · 2");
        assert_eq!(labels(&groups[1]), ["晴天", "七里香"]);
    }

    /// 五种规则都有原因:漏一种,那种规则就在页面上消失、再也恢复不了。
    #[test]
    fn every_kind_of_rule_has_a_reason() {
        let groups = to_groups(&[
            rule("1", BlockKind::Artist, "a"),
            rule("2", BlockKind::Tag, "b"),
            rule("3", BlockKind::Track, "c"),
            rule("4", BlockKind::Song, "d"),
            rule("5", BlockKind::SongVersions, "e"),
        ]);

        assert_eq!(groups.len(), 5);
        // 歌手在前,歌的三种挨着,标签在最后。
        let subjects: Vec<i32> = groups
            .iter()
            .map(|group| group.subject)
            .collect();
        assert_eq!(subjects, [0, 1, 1, 1, 2]);
    }
}

//! 歌单视图的分组条与筛选 chips(#160)。
//!
//! 分堆、筛选、chip 怎么数是 [`app_core::facets`] 的规则;这里只管状态放在哪、
//! 怎么投影成行、按下去做什么。
//!
//! 状态跟着**列表**走,不跟着视图走:分组方式换视图时留着(按歌手翻几个歌单是
//! 常见用法),选中的 chip 与折起来的堆换视图就清 —— 那是上一批歌的取值,
//! 带到这一批里要么筛空、要么对不上。

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

use app_core::TrackFacetsDto;
use app_core::facets::{self, Chip, Chosen, Facet, Line};

use super::*;
use crate::FacetChip;

/// 分组条此刻的状态。
#[derive(Default)]
pub(super) struct FacetState {
    /// 当前视图的整批,没筛过。`Deck::tracks` 是它筛过、排过之后的那一批。
    all: Vec<TrackDto>,
    /// 当前视图是歌单类(见 [`supports`])。不是的话照原样摆,忽略下面三样。
    enabled: bool,
    grouping: Option<Facet>,
    chosen: Chosen,
    /// 按摆出来的次序;`toggle-chip` 的下标指它。
    chips: Vec<Chip>,
    collapsed: HashSet<String>,
    /// 日推按推荐日分段摆;「已听过」按时间排时不分。
    days: bool,
    /// 上一次推上去几行(堆头也算)。只改加载态时拿它判断模型还是不是这一份。
    rows: Cell<usize>,
}

pub(super) type Facets = Rc<RefCell<FacetState>>;

/// 哪些视图算歌单:日推、最近、电台、歌单、歌手。搜索结果不是(#160,主路由确认)。
pub(super) fn supports(source: &ViewSource) -> bool {
    !matches!(source, ViewSource::Search(_))
}

impl FacetState {
    /// 换了视图:选中的 chip 与折叠是上一批歌的,一并清掉。分组方式留着。
    pub(super) fn leave_view(&mut self) {
        self.chosen.clear();
        self.collapsed.clear();
    }

    /// 换了一批歌(同一视图刷新,或刚切过来)。
    pub(super) fn load(
        &mut self,
        tracks: Vec<TrackDto>,
        enabled: bool,
    ) {
        self.all = tracks;
        self.enabled = enabled;
        self.chips = facets::chips(&self.all);
        // 同一视图刷新后某个取值没了(比如刚取消了最后一个赞),它的 chip
        // 不在了,选中它只会筛空
        let offered: HashSet<(Facet, &str)> = self
            .chips
            .iter()
            .map(|chip| (chip.facet, chip.label.as_str()))
            .collect();
        self.chosen.retain(|(facet, label)| {
            offered.contains(&(*facet, label.as_str()))
        });
    }

    fn arranged(&self) -> Vec<Line> {
        // 日推不分组时按推荐日分段:今天、昨天……(堆头的说法见 `day_label`)
        if self.enabled
            && self.days
            && self.grouping.is_none()
            && let Some(lines) = facets::by_day(
                &self.all,
                &self.chosen,
                &self.collapsed,
                |day| {
                    day_label(
                        day,
                        daily_day(chrono::Utc::now()),
                    )
                },
            )
        {
            return lines;
        }
        if self.enabled {
            facets::arrange(
                &self.all,
                &self.chosen,
                self.grouping,
                &self.collapsed,
            )
        } else {
            (0..self.all.len()).map(Line::Track).collect()
        }
    }

    /// 当前视图的整批:没筛过、没分组,次序就是服务端给的。
    pub(super) fn whole(&self) -> &[TrackDto] {
        &self.all
    }

    /// 选着的筛选。
    pub(super) fn chosen(&self) -> &Chosen {
        &self.chosen
    }

    /// 点一首歌时排进队列的那一批。
    pub(super) fn batch(&self) -> Vec<TrackDto> {
        let order = if self.enabled {
            facets::batch(
                &self.all,
                &self.chosen,
                self.grouping,
            )
        } else {
            (0..self.all.len()).collect()
        };
        order
            .into_iter()
            .map(|index| self.all[index].clone())
            .collect()
    }

    /// 分出了几堆;不分组是 0。
    fn pile_count(&self) -> usize {
        self.arranged()
            .iter()
            .filter(|line| {
                matches!(line, Line::Header { .. })
            })
            .count()
    }

    /// 列表的行:堆头与歌。
    pub(super) fn rows(
        &self,
        loading: Option<&str>,
    ) -> Vec<TrackRow> {
        let mut number = 0;
        let most = self
            .all
            .iter()
            .map(|track| track.facets.play_count)
            .max()
            .unwrap_or_default();
        let rows: Vec<TrackRow> = self
            .arranged()
            .into_iter()
            .map(|line| match line {
                Line::Track(index) => {
                    number += 1;
                    let facets = &self.all[index].facets;
                    let plays = facets.play_count;
                    let (affinity, affinity_text) =
                        affinity_cell(facets);
                    TrackRow {
                        number,
                        plays: i32::try_from(plays)
                            .unwrap_or(i32::MAX),
                        heat: heat(plays, most),
                        affinity,
                        affinity_text: affinity_text.into(),
                        ..to_rows(
                            std::slice::from_ref(
                                &self.all[index],
                            ),
                            loading,
                        )
                        .remove(0)
                    }
                }
                Line::Header {
                    label,
                    count,
                    collapsed,
                } => header_row(label, count, collapsed),
            })
            .collect();
        self.rows.set(rows.len());
        rows
    }

    /// 上一次推上去几行。
    pub(super) fn row_count(&self) -> usize {
        self.rows.get()
    }

    /// 投影分组条:哪一项选中、有哪些 chip、选了几个、这个视图挂不挂条。
    fn project(&self, ui: &MainWindow) {
        let player = ui.global::<Player>();
        player.set_facets_enabled(
            self.enabled && !self.all.is_empty(),
        );
        player.set_grouping(
            self.grouping.map_or(0, Facet::index),
        );
        let chips: Vec<FacetChip> = self
            .chips
            .iter()
            .map(|chip| FacetChip {
                text: chip.label.clone().into(),
                count: chip.count.to_string().into(),
                chosen: self.chosen.contains(&(
                    chip.facet,
                    chip.label.clone(),
                )),
            })
            .collect();
        player
            .set_chips(ModelRc::new(VecModel::from(chips)));
        player.set_pile_count(
            i32::try_from(self.pile_count())
                .unwrap_or(i32::MAX),
        );
        player.set_chosen_count(
            i32::try_from(self.chosen.len())
                .unwrap_or(i32::MAX),
        );
    }
}

/// 日推的推荐日怎么说:今天、昨天,再早写几月几号,跨年带上年份。认不出的照原样。
pub(super) fn day_label(
    day: &str,
    today: chrono::NaiveDate,
) -> String {
    use chrono::Datelike;

    let Ok(date) =
        chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d")
    else {
        return day.to_owned();
    };
    match (today - date).num_days() {
        0 => "今天".to_owned(),
        1 => "昨天".to_owned(),
        _ if date.year() == today.year() => {
            format!("{}月{}日", date.month(), date.day())
        }
        _ => format!(
            "{}年{}月{}日",
            date.year(),
            date.month(),
            date.day()
        ),
    }
}

/// 堆头那一行:没有 id(点播认不出它),时长那一格写这一堆几首。
fn header_row(
    label: String,
    count: usize,
    collapsed: bool,
) -> TrackRow {
    TrackRow {
        title: label.into(),
        duration: format!("{count} 首").into(),
        header: true,
        collapsed,
        ..Default::default()
    }
}

/// 小横条的长短,`0..=1`。开方:一首单曲循环过几百遍的歌不该把别的都压成零。
fn heat(plays: u32, most: u32) -> f32 {
    if most == 0 {
        return 0.0;
    }
    (plays as f32 / most as f32).sqrt()
}

/// 有没有喜爱度可说:表过态,或者至少有一次记下了听多久的播放。
/// 都没有时分数也是 0,但那不是「不好不坏」,是还没听过。
fn has_affinity(facets: &TrackFacetsDto) -> bool {
    facets.verdict.is_some() || facets.skip_rate.is_some()
}

/// 喜爱度那一格:横条填半条的多少(`-1..=1`,负的往左)与带正负号的数。
///
/// 开方:没表过态的歌都在 ±199 以内,照比例画只剩几个像素。
pub(super) fn affinity_cell(
    facets: &TrackFacetsDto,
) -> (f32, String) {
    if !has_affinity(facets) {
        return (0.0, String::new());
    }
    let score = facets.score;
    let reach =
        (f32::from(score.unsigned_abs()) / 1000.0).sqrt();
    let size = score.unsigned_abs();
    match score.cmp(&0) {
        std::cmp::Ordering::Greater => {
            (reach, format!("+{size}"))
        }
        std::cmp::Ordering::Equal => (0.0, "0".to_owned()),
        // U+2212,与加号等宽
        std::cmp::Ordering::Less => {
            (-reach, format!("\u{2212}{size}"))
        }
    }
}

/// 表态之后服务端给回了新的喜爱度:只改这首的那几行,各视图手上那份也跟着改 ——
/// 不然切走再回来又是旧的。
fn rescore(
    ui: &MainWindow,
    deck: &Deck,
    id: &str,
    verdict: Option<i16>,
    score: i16,
) {
    let amend = |track: &mut TrackDto| {
        track.facets.verdict = verdict;
        track.facets.score = score;
    };
    deck.views.amend(id, amend);
    let cell = {
        let mut state = deck.facets.borrow_mut();
        let Some(track) = state
            .all
            .iter_mut()
            .find(|track| track.id == id)
        else {
            return;
        };
        amend(track);
        affinity_cell(&track.facets)
    };
    let rows = ui.global::<Player>().get_tracks();
    for index in 0..rows.row_count() {
        let Some(mut row) = rows.row_data(index) else {
            continue;
        };
        if row.id.as_str() == id {
            row.affinity = cell.0;
            row.affinity_text = cell.1.as_str().into();
            rows.set_row_data(index, row);
        }
    }
    project_columns(ui, deck.facets.borrow().whole());
}

/// 按当前状态重排一遍:队列那一批、列表的行、分组条。
pub(super) fn relayout(ui: &MainWindow, deck: &Deck) {
    deck.facets.borrow_mut().days =
        !ui.global::<Player>().get_heard_sort_visible();
    let batch = deck.facets.borrow().batch();
    // 页头那句「N 首」:筛过之后、折起的堆也算(与点播排进队列的是同一批)。
    ui.global::<Player>().set_track_count(
        i32::try_from(batch.len()).unwrap_or(i32::MAX),
    );
    project_columns(ui, deck.facets.borrow().whole());
    *deck.tracks.borrow_mut() = batch;
    let loading =
        loading_id(deck.playback.borrow().state())
            .map(str::to_owned);
    push_rows(ui, deck, loading.as_deref());
    deck.facets.borrow().project(ui);
}

/// 专辑、听过几次、喜爱度这三列摆不摆:整批都没有这个数,那一列就不摆。
///
/// 看筛选之前的整批:筛一下就多出、少掉一列的话,整张表会跳。
fn project_columns(ui: &MainWindow, whole: &[TrackDto]) {
    let player = ui.global::<Player>();
    player.set_albums_known(whole.iter().any(|track| {
        track
            .album
            .as_ref()
            .is_some_and(|album| !album.name.is_empty())
    }));
    player.set_plays_known(
        whole
            .iter()
            .any(|track| track.facets.play_count > 0),
    );
    player.set_affinity_known(
        whole
            .iter()
            .any(|track| has_affinity(&track.facets)),
    );
}

/// 接上分组条的几个回调,与表态之后改喜爱度那一格。
pub(super) fn bind(ui: &MainWindow, deck: &Deck) {
    let labels: Vec<slint::SharedString> =
        std::iter::once("不分组")
            .chain(
                Facet::ALL
                    .iter()
                    .map(|facet| facet.label()),
            )
            .map(Into::into)
            .collect();
    ui.global::<Player>().set_grouping_labels(
        ModelRc::new(VecModel::from(labels)),
    );

    let scored = deck.clone();
    let weak = ui.as_weak();
    ui.global::<Player>().on_affinity_changed(
        move |id, verdict, score| {
            let Some(ui) = weak.upgrade() else { return };
            let verdict = i16::try_from(verdict)
                .ok()
                .filter(|verdict| *verdict != 0);
            let Ok(score) = i16::try_from(score) else {
                return;
            };
            rescore(&ui, &scored, &id, verdict, score);
        },
    );

    let sorted = deck.clone();
    let weak = ui.as_weak();
    ui.global::<Player>().on_reverse_heard_order(
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let player = ui.global::<Player>();
            if player.get_heard_sort_visible() {
                player.set_heard_oldest_first(
                    !player.get_heard_oldest_first(),
                );
                sorted.facets.borrow_mut().all.reverse();
                relayout(&ui, &sorted);
                scroll::scroll_to(&ui, 0.0);
            }
        },
    );
    let grouped = deck.clone();
    let weak = ui.as_weak();
    ui.global::<Player>().on_set_grouping(move |index| {
        let Some(ui) = weak.upgrade() else { return };
        let grouping = Facet::from_index(index);
        {
            let mut state = grouped.facets.borrow_mut();
            state.grouping = grouping;
            state.collapsed.clear();
        }
        relayout(&ui, &grouped);
    });

    let chipped = deck.clone();
    let weak = ui.as_weak();
    ui.global::<Player>().on_toggle_chip(move |index| {
        let Some(ui) = weak.upgrade() else { return };
        {
            let mut state = chipped.facets.borrow_mut();
            let Some(chip) = usize::try_from(index)
                .ok()
                .and_then(|index| state.chips.get(index))
            else {
                return;
            };
            let key = (chip.facet, chip.label.clone());
            if !state.chosen.remove(&key) {
                state.chosen.insert(key);
            }
        }
        relayout(&ui, &chipped);
    });

    let folded = deck.clone();
    let weak = ui.as_weak();
    ui.global::<Player>().on_toggle_pile(move |label| {
        let Some(ui) = weak.upgrade() else { return };
        {
            let mut state = folded.facets.borrow_mut();
            let label = label.to_string();
            if !state.collapsed.remove(&label) {
                state.collapsed.insert(label);
            }
        }
        relayout(&ui, &folded);
    });
}

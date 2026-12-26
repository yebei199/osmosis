//! 海报上那几行字:几个数、听得最多的那首、一句说明。只写算得出来的(docs/adr/0044 规则 6)。

use slint::{
    ComponentHandle, Model as _, ModelRc, VecModel,
};

use super::super::{TrackDto, ViewSource, rules};
use crate::numerals::grouped;
use crate::{
    MainWindow, Poster, PosterFavourite, PosterStat,
};

/// 空的那几样界面上就不摆。
#[derive(Default)]
pub(super) struct Facts {
    pub(super) stats: Vec<PosterStat>,
    favourite: PosterFavourite,
    note: String,
}

impl Facts {
    /// 一批歌。总数与总时长只给整批都在手上的页:最近播放只取回一段,说清是哪一段;
    /// 歌手的热门曲目、搜索结果都是平台截的,什么也不说。
    pub(super) fn of_tracks(
        source: &ViewSource,
        tracks: &[TrackDto],
    ) -> Self {
        match source {
            ViewSource::Playlist(..) => Self {
                stats: stats_of(tracks),
                favourite: favourite_of(tracks),
                note: String::new(),
            },
            ViewSource::Daily | ViewSource::DailyHeard => {
                Self {
                    stats: stats_of(tracks),
                    note: "早上 6 点换一批".to_owned(),
                    ..Self::default()
                }
            }
            ViewSource::Radio => {
                Self::of_stats(stats_of(tracks))
            }
            ViewSource::Recent if !tracks.is_empty() => {
                Self {
                    note: format!(
                        "最近放过的 {} 首",
                        grouped(tracks.len() as u64)
                    ),
                    ..Self::default()
                }
            }
            ViewSource::Recent
            | ViewSource::Artist(_)
            | ViewSource::Search(_) => Self::default(),
        }
    }

    /// 歌单架上有几个歌单。不写一共多少首:各歌单的首数加起来,
    /// 同一首歌会算好几遍。
    pub(super) fn of_shelf(playlists: usize) -> Self {
        let count = (playlists > 0)
            .then(|| stat(playlists as u64, "个歌单"));
        Self::of_stats(count.into_iter().collect())
    }

    /// 只有几个数。
    pub(super) fn of_stats(stats: Vec<PosterStat>) -> Self {
        Self {
            stats,
            ..Self::default()
        }
    }

    pub(super) fn push(self, ui: &MainWindow) {
        let poster = ui.global::<Poster>();
        // 内容没变就不换模型:换了,那一排数会整个重建
        if !poster
            .get_stats()
            .iter()
            .eq(self.stats.iter().cloned())
        {
            poster.set_stats(ModelRc::new(VecModel::from(
                self.stats,
            )));
        }
        poster.set_favourite(self.favourite);
        poster.set_note(self.note.into());
    }
}

fn stat(number: u64, unit: &str) -> PosterStat {
    PosterStat {
        value: grouped(number).into(),
        unit: unit.into(),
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

/// 几首、多长。一首都没有时一个数都不写。
fn stats_of(tracks: &[TrackDto]) -> Vec<PosterStat> {
    if tracks.is_empty() {
        return Vec::new();
    }
    let total_ms: u64 = tracks
        .iter()
        .filter_map(|track| {
            u64::try_from(track.duration_ms).ok()
        })
        .sum();
    std::iter::once(stat(tracks.len() as u64, "首"))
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

#[cfg(test)]
mod tests {
    use similar_asserts::assert_eq;

    use super::super::super::fixtures::*;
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

    // ── 哪一页写什么 ──

    /// 写出来的数连成一行,好和界面上看到的对。
    fn said(facts: &Facts) -> String {
        facts
            .stats
            .iter()
            .map(|stat| {
                format!("{} {}", stat.value, stat.unit)
            })
            .collect::<Vec<_>>()
            .join(" · ")
    }

    /// 整批都在手上的页写总数与总时长;只取回一段的写清是哪一段,不冒充总数。
    #[test]
    fn only_whole_lists_carry_totals() {
        // 夹具里一首 3 分 54 秒
        let tracks = [heard("a", 3), heard("b", 1)];
        let of =
            |source| Facts::of_tracks(&source, &tracks);

        for source in [
            ViewSource::Daily,
            ViewSource::DailyHeard,
            ViewSource::Radio,
        ] {
            assert_eq!(said(&of(source)), "2 首 · 7 分钟");
        }
        let recent = of(ViewSource::Recent);
        assert_eq!(said(&recent), "");
        assert_eq!(recent.note, "最近放过的 2 首");
        for source in [
            ViewSource::Artist("1".to_owned()),
            ViewSource::Search("歌".to_owned()),
        ] {
            let facts = of(source);
            assert_eq!(said(&facts), "");
            assert_eq!(facts.note, "");
        }
    }

    /// 歌单架只数得清有几个歌单;一个都没有就不写。
    #[test]
    fn the_shelf_only_counts_its_playlists() {
        assert_eq!(said(&Facts::of_shelf(6)), "6 个歌单");
        assert_eq!(said(&Facts::of_shelf(0)), "");
    }

    /// 一首都没有时不写「0 首」;几点换批照说。
    #[test]
    fn an_empty_list_has_no_numbers() {
        let daily =
            Facts::of_tracks(&ViewSource::Daily, &[]);
        assert_eq!(said(&daily), "");
        assert_eq!(daily.note, "早上 6 点换一批");
        let recent =
            Facts::of_tracks(&ViewSource::Recent, &[]);
        assert_eq!(recent.note, "");
    }
}

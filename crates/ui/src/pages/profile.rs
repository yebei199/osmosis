//! 个人主页:收听统计的取与摆。
//!
//! 数据来自 `api::stats()`(服务端从播放事件流查询时聚合)。每次进页都重取:
//! 统计本来就该反映"到现在为止",缓存一份旧的还要管失效,不值。
//! 取不回来只在页面上留一句话,不拦别的功能。

use slint::{ComponentHandle, ModelRc, VecModel};

mod netease;

use crate::Profile;
use crate::numerals::grouped;
use crate::{ArtistRankRow, MainWindow};

pub(crate) fn bind(ui: &MainWindow) {
    // 网易云那一节自己管自己的轮询与解绑,只把「进页了」这件事交回来 ——
    // `shown` 只有一个回调,两边各挂一次的话后挂的会顶掉先挂的。
    let netease_shown = netease::bind(ui);

    let weak = ui.as_weak();
    ui.global::<Profile>().on_shown(move || {
        let Some(ui) = weak.upgrade() else { return };
        netease_shown(&ui);
        fetch_stats(&ui);
    });
}

/// 取一次收听统计,摆上页面。
fn fetch_stats(ui: &MainWindow) {
    // 上次没取到的那句话先收走:页面回到「正在取」,重试才看得出反应。
    ui.global::<Profile>()
        .set_error(slint::SharedString::new());
    let weak = ui.as_weak();
    let _ = slint::spawn_local(async move {
        let result = api::stats().await;
        let Some(ui) = weak.upgrade() else { return };
        match result {
            Ok(stats) => show(&ui, &stats),
            Err(_) => {
                // 细节进不了一行字,横幅归断流那类大事;这里只说结果。
                ui.global::<Profile>()
                    .set_error("查询失败".into());
            }
        }
    });
}

/// 把一份统计摆上页面。数字在这里格式化,`.slint` 不做计算。
fn show(ui: &MainWindow, stats: &api::StatsDto) {
    ui.global::<Profile>()
        .set_username(stats.username.as_str().into());
    ui.global::<Profile>().set_month_plays(
        grouped(stats.month_plays.into()).into(),
    );
    ui.global::<Profile>().set_distinct_tracks(
        grouped(stats.distinct_tracks.into()).into(),
    );
    ui.global::<Profile>().set_streak_days(
        grouped(stats.streak_days.into()).into(),
    );

    // 条长按榜首归一:榜单要读的是相对多少,不是绝对次数(那个在右侧数字上)。
    let most = stats
        .top_artists
        .first()
        .map_or(1, |artist| artist.plays.max(1));
    let rows: Vec<ArtistRankRow> = stats
        .top_artists
        .iter()
        .map(|artist| ArtistRankRow {
            name: artist.name.as_str().into(),
            plays_text: format!(
                "{} 次",
                grouped(artist.plays.into())
            )
            .into(),
            ratio: artist.plays as f32 / most as f32,
        })
        .collect();
    ui.global::<Profile>()
        .set_artists(ModelRc::new(VecModel::from(rows)));

    ui.global::<Profile>()
        .set_error(slint::SharedString::new());
    ui.global::<Profile>().set_loaded(true);
}

#[cfg(test)]
mod tests {
    use similar_asserts::assert_eq;
    use slint::Model as _;

    use super::*;

    /// 三个大数与榜上的次数都带千分位,和海报上的数一个写法。
    #[test]
    fn big_numbers_are_grouped_by_thousands() {
        i_slint_backend_testing::init_no_event_loop();
        let ui = MainWindow::new().expect("建不出主窗口");
        show(
            &ui,
            &api::StatsDto {
                username: "yb".to_owned(),
                month_plays: 2139,
                distinct_tracks: 1_234_567,
                streak_days: 23,
                top_artists: vec![api::TopArtistDto {
                    name: "甲".to_owned(),
                    plays: 1080,
                }],
            },
        );
        let profile = ui.global::<Profile>();
        assert_eq!(profile.get_month_plays(), "2,139");
        assert_eq!(
            profile.get_distinct_tracks(),
            "1,234,567"
        );
        assert_eq!(profile.get_streak_days(), "23");
        assert_eq!(
            profile
                .get_artists()
                .row_data(0)
                .expect("榜上有一位")
                .plays_text,
            "1,080 次"
        );
    }
}

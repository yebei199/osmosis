//! 播放组那几句文案与判断(#142)。拿出来是为了不起窗口就能测,也让字体守卫盖得到。

use app_core::{DeviceReportDto, OutputRouteDto, Standing};

use crate::SoundPlace;

/// 没做过声学校准的路由(蓝牙、有线/USB)上的出声设备,它那一行这样标(#137 ⑤ 冻结的合同)。
pub const UNCALIBRATED: &str = "未校准，不保证同步";

/// 界面上写死在 `.slint` 里的组相关文案,在这里各留一份,让字体守卫盖得到。
///
/// 出处:`slint/devices.slint`,`slint/app.slint` 的组横幅。
#[cfg(test)]
pub const SLINT_COPY: &[&str] = &[
    "在哪放",
    "本机（）",
    "正在出声",
    "在这里放",
    "在线",
    "没有其他设备在线",
    "点名字换过去，点右边一起放",
    "一起放",
    "退出，各放各的",
    "退出",
    "加入",
];

/// 组横幅那一句。不在组里是空串 —— 空串就是不显示。
///
/// `fellows` 是组里别的出声设备的名字。
pub fn describe_banner(
    standing: Standing,
    fellows: &[String],
) -> String {
    match standing {
        Standing::Solo => String::new(),
        Standing::Output if fellows.is_empty() => {
            "在组里播放".to_owned()
        }
        Standing::Output => {
            format!("与 {} 一起播放", fellows.join("、"))
        }
        Standing::Remote if fellows.is_empty() => {
            "组里暂时没有设备出声".to_owned()
        }
        Standing::Remote => {
            format!("正在遥控 {}", fellows.join("、"))
        }
    }
}

/// 独奏时组在播,横幅上那一句(#149):组在放什么,旁边那颗键是「加入」。
///
/// 组暂停着不邀请:出声设备都关了时组只是停着,不该在每台独奏设备上一直挂着。
pub fn describe_invite(title: &str) -> String {
    format!("组里正在播放: {title}")
}

/// 一台此刻在线、该出声的设备。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sounding {
    /// 给人看的名字,本机是「本机」。
    pub name: String,
    /// 是不是本机。
    pub here: bool,
    /// 它报了故障,出不了声。
    pub faulty: bool,
}

/// 音箱键画成哪一种、写哪几个字。
///
/// `reachable`:信令连着。`live`:在线的出声设备,独奏时就是本机自己。`invited`:独奏,而组在播。
pub fn describe_place(
    standing: Standing,
    reachable: bool,
    invited: bool,
    live: &[Sounding],
) -> (SoundPlace, String) {
    if standing != Standing::Solo && !reachable {
        return (SoundPlace::Silent, "连不上".to_owned());
    }
    if let Some(broken) =
        live.iter().find(|device| device.faulty)
    {
        return (
            SoundPlace::Silent,
            format!("{}没声音", broken.name),
        );
    }
    match live {
        _ if invited => {
            (SoundPlace::Invited, String::new())
        }
        [] => (SoundPlace::Silent, "没有设备".to_owned()),
        [only] if only.here => {
            (SoundPlace::Here, String::new())
        }
        [only] => {
            (SoundPlace::Elsewhere, only.name.clone())
        }
        several => (
            SoundPlace::Elsewhere,
            format!("{} 台", several.len()),
        ),
    }
}

/// 一台出声设备那一行要说的:故障原因(第二项为真),或者同步不作准。没有要说的是 `None`。
///
/// `together`:还有别的设备在一起出声。一台独自出声时没有同步可言。
pub fn describe_note(
    report: &DeviceReportDto,
    together: bool,
) -> Option<(String, bool)> {
    if let Some(why) = &report.fault {
        return Some((why.clone(), true));
    }
    let uncalibrated = matches!(
        report.route,
        Some(
            OutputRouteDto::Bluetooth
                | OutputRouteDto::Wired
        )
    );
    (together && uncalibrated)
        .then(|| (UNCALIBRATED.to_owned(), false))
}

/// 一条意图没成时那句话:做的是什么、为什么。
pub fn describe_intent_failure(
    what: &str,
    why: &str,
) -> String {
    format!("没能{what}: {why}")
}

/// 出声设备取不到全局状态要的那一首时报的故障。它不自己从头放、不换下一首。
pub fn describe_media_fault(why: &str) -> String {
    format!("取不到媒体: {why}")
}

/// 出声设备手上那一版队列里没有状态要的那一条。
pub fn describe_missing_entry(
    revision: i64,
    entry_id: i64,
) -> String {
    format!("第 {revision} 版里没有条目 {entry_id}")
}

/// 出声设备取不下状态那一版的队列。
pub fn describe_copy_fault(why: &str) -> String {
    format!("队列没取下来: {why}")
}

/// 音频层查到的输出路由换成线上格式。
pub(crate) fn route_dto(
    route: audio::Route,
) -> OutputRouteDto {
    match route {
        audio::Route::Speaker => OutputRouteDto::Speaker,
        audio::Route::Bluetooth => {
            OutputRouteDto::Bluetooth
        }
        audio::Route::Wired => OutputRouteDto::Wired,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    /// 出声的说「与谁一起」,只当遥控器的说「在遥控谁」,组外不显示。
    #[test]
    fn the_banner_says_who_plays_along() {
        assert_eq!(
            describe_banner(
                Standing::Output,
                &names(&["pc1"])
            ),
            "与 pc1 一起播放"
        );
        assert_eq!(
            describe_banner(
                Standing::Remote,
                &names(&["pc1", "小米"])
            ),
            "正在遥控 pc1、小米"
        );
        assert_eq!(
            describe_banner(Standing::Output, &[]),
            "在组里播放"
        );
        assert_eq!(
            describe_banner(Standing::Solo, &[]),
            ""
        );
    }

    /// 独奏时组在播:横幅说组在放哪一首(#149)。
    #[test]
    fn the_invite_says_what_the_group_plays() {
        assert_eq!(
            describe_invite("晴天"),
            "组里正在播放: 晴天"
        );
    }

    fn sounding(name: &str, faulty: bool) -> Sounding {
        Sounding {
            name: name.to_owned(),
            here: name == "本机",
            faulty,
        }
    }

    /// 音箱键:只在本机时不写字,在别处写名字,几台写台数,别人在放时只亮一颗点。
    #[test]
    fn the_key_says_where_the_sound_is() {
        let here = [sounding("本机", false)];
        let phone = [sounding("小米13", false)];
        let both = [here[0].clone(), phone[0].clone()];
        let place =
            |standing, invited, live: &[Sounding]| {
                describe_place(
                    standing, true, invited, live,
                )
            };

        assert_eq!(
            place(Standing::Solo, false, &here),
            (SoundPlace::Here, String::new())
        );
        assert_eq!(
            place(Standing::Solo, true, &here),
            (SoundPlace::Invited, String::new())
        );
        assert_eq!(
            place(Standing::Remote, false, &phone),
            (SoundPlace::Elsewhere, "小米13".to_owned())
        );
        assert_eq!(
            place(Standing::Output, false, &both),
            (SoundPlace::Elsewhere, "2 台".to_owned())
        );
    }

    /// 该响的没响时键上说的是这件事,不管声音本来该在哪。
    #[test]
    fn the_key_turns_to_the_fault_when_something_is_silent()
    {
        let broken = [
            sounding("小米13", false),
            sounding("本机", true),
        ];
        assert_eq!(
            describe_place(
                Standing::Output,
                true,
                false,
                &broken
            ),
            (SoundPlace::Silent, "本机没声音".to_owned())
        );
        assert_eq!(
            describe_place(
                Standing::Solo,
                true,
                true,
                &broken[1..]
            )
            .1,
            "本机没声音"
        );
        assert_eq!(
            describe_place(
                Standing::Remote,
                true,
                false,
                &[]
            ),
            (SoundPlace::Silent, "没有设备".to_owned())
        );
        // 独奏不靠服务端,断着也照放
        assert_eq!(
            describe_place(
                Standing::Solo,
                false,
                false,
                &[sounding("本机", false)]
            )
            .0,
            SoundPlace::Here
        );
        assert_eq!(
            describe_place(
                Standing::Output,
                false,
                false,
                &[]
            ),
            (SoundPlace::Silent, "连不上".to_owned())
        );
    }

    /// 设备那一行先说故障;路由没校准只在一起出声时才值得说。
    #[test]
    fn a_device_row_reports_faults_before_routes() {
        let report =
            |fault: Option<&str>, route| DeviceReportDto {
                entry_id: Some(1),
                fault: fault.map(str::to_owned),
                route: Some(route),
                volume: None,
            };
        let broken = report(
            Some("取不到媒体: 403"),
            OutputRouteDto::Bluetooth,
        );
        let wireless =
            report(None, OutputRouteDto::Bluetooth);
        let speaker = report(None, OutputRouteDto::Speaker);

        assert_eq!(
            describe_note(&broken, true),
            Some(("取不到媒体: 403".to_owned(), true))
        );
        assert_eq!(
            describe_note(&wireless, true),
            Some((UNCALIBRATED.to_owned(), false))
        );
        assert_eq!(describe_note(&wireless, false), None);
        assert_eq!(describe_note(&speaker, true), None);
    }

    /// 本模块吐出的中文必须在子集字体里。新增文案忘了重跑 `just font-subset` 就红。
    #[test]
    fn group_copy_only_uses_subset_glyphs() {
        const CJK_SUBSET: &[u8] = include_bytes!(
            "../../../fonts/desktop/osmosis-sans-400.ttf"
        );
        let face = ttf_parser::Face::parse(CJK_SUBSET, 0)
            .expect("子集字体应能被解析");

        let mut copy: Vec<String> = SLINT_COPY
            .iter()
            .map(|line| (*line).to_owned())
            .collect();
        for standing in [
            Standing::Output,
            Standing::Remote,
            Standing::Solo,
        ] {
            copy.push(describe_banner(standing, &[]));
            copy.push(describe_banner(
                standing,
                &names(&["a", "b"]),
            ));
        }
        copy.push(describe_invite(""));
        copy.push("没有设备连不上没声音 2 台".to_owned());
        copy.push(UNCALIBRATED.to_owned());
        copy.push(describe_intent_failure("点歌", "x"));
        for what in [
            "点歌",
            "切换",
            "改输出设备",
            "退出组",
            "这首已经在放或正在切过去",
            "连不上服务端,本机已暂停",
            "本机",
        ] {
            copy.push(what.to_owned());
        }
        copy.push(describe_media_fault("x"));
        copy.push(describe_missing_entry(1, 2));
        copy.push(describe_copy_fault("x"));

        let missing: Vec<char> = copy
            .iter()
            .flat_map(|line| line.chars())
            .filter(|c| {
                !c.is_ascii()
                    && face.glyph_index(*c).is_none()
            })
            .collect();
        assert!(
            missing.is_empty(),
            "子集字体缺字形:{missing:?} —— 重跑 just font-subset"
        );
    }
}

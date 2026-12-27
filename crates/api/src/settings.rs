//! 本地设置:这台设备上的偏好,与账号无关。
//!
//! 音量是第一个 —— 笔记本外放与一副耳机不该共用一个数值,所以它跟着设备走,
//! 不跟着账号同步。
//!
//! 与会话文件同一个目录、同一条规矩:**存不下不能拖垮启动**。设置读不出来
//! 只是回到默认值,那是可用的;为此把应用拦在门外不是。
//!
//! 住在 `api` 里而不是 `app-core`,是因为「文件放哪、wasm 上换成什么」这套
//! 分叉只在这个 crate 里有一份(见 `platform` 模块)。再造一份的代价比
//! 归属稍微不正更大。

use core::num::NonZeroU16;
use core::time::Duration;

use serde::{Deserialize, Serialize};

/// 音量的默认值:满。
///
/// 不取一个"温和"的中间值:第一次打开就比系统里别的应用小声,读起来像坏了。
const DEFAULT_VOLUME: f32 = 1.0;

/// 界面明暗的三档选择。
///
/// 「跟随系统」的检测当前只有桌面端接线(docs/design.md「主题与色板」),
/// 拿不到系统偏好的端按深色处理 —— 深色是这个 app 一直以来的样子。
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Default,
    Serialize,
    Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
    System,
}

/// 播放页的效果。
///
/// 落盘写名字不写编号:编号是界面那一侧的排列顺序,改了顺序不该把老用户的选择换成别的。
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Default,
    Serialize,
    Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum PlayEffect {
    /// 化字:封面由粒子铺成,唱到一句就拼成那一句。默认。
    #[default]
    Words,
    /// 封面实物:一块印着封面的薄封套。
    Object,
    /// 声音地形:频谱铺成的山脉,封面是地平线上的太阳。
    Terrain,
    /// 走进封面:封面按远近做成布景,镜头往里走,字站在前景后面。
    Diorama,
}

/// 动效停止时间的默认值,单位分钟(用户 2026-12-26 定)。
pub const AMBIENT_STOP_DEFAULT_MINUTES: u16 = 60;

/// 动效停止时间的上限:一天。
pub const AMBIENT_STOP_MAX_MINUTES: u16 = 1440;

/// 多久没有操作,播放页的环境动效就停下。
///
/// 落盘是分钟数,0 表示 [`AmbientStop::Never`]。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(into = "u16")]
pub enum AmbientStop {
    /// 这么多分钟没有操作就停。
    After(NonZeroU16),
    /// 不按无操作时间停;暂停等别的门控照旧。
    Never,
}

impl AmbientStop {
    /// 分钟数 → 值:0 是一直动,超过上限夹到上限。
    pub fn from_minutes(minutes: u64) -> Self {
        let capped = u16::try_from(minutes)
            .unwrap_or(AMBIENT_STOP_MAX_MINUTES)
            .min(AMBIENT_STOP_MAX_MINUTES);

        NonZeroU16::new(capped)
            .map_or(Self::Never, Self::After)
    }

    /// 无操作多久之后停;一直动时没有这个时长。
    pub fn idle(self) -> Option<Duration> {
        match self {
            Self::After(minutes) => {
                Some(Duration::from_secs(
                    u64::from(minutes.get()) * 60,
                ))
            }
            Self::Never => None,
        }
    }
}

impl Default for AmbientStop {
    fn default() -> Self {
        Self::from_minutes(u64::from(
            AMBIENT_STOP_DEFAULT_MINUTES,
        ))
    }
}

impl From<AmbientStop> for u16 {
    fn from(stop: AmbientStop) -> Self {
        match stop {
            AmbientStop::After(minutes) => minutes.get(),
            AmbientStop::Never => 0,
        }
    }
}

/// 这台设备上的设置。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Settings {
    /// 播放音量,0.0 到 1.0。
    pub volume: f32,
    /// 界面明暗的三档选择。
    ///
    /// 与音量同一条理由跟着设备走:同一个账号在办公室的亮屏和床上的暗屏,
    /// 想要的不是同一套。
    pub theme: ThemeMode,
    /// 动态效果。关掉就是减弱动效:弹簧临界阻尼不回弹;
    /// 跟着设备走 —— 这是台性能与口味偏好,不是账号偏好。
    pub motion: bool,
    /// 随机播放开不开。拨一次记一次,没拨过是 [`contract::SHUFFLE_BY_DEFAULT`]。
    pub shuffle: bool,
    /// 播放页的效果。跟着设备走:手机上可能想要轻一点的那个,桌面上未必。
    // 换过键名,理由同 `ambient_stop_minutes`:旧键 `viz_effect` 里多半存着旧默认值。
    pub play_effect: PlayEffect,
    /// 环境动效多久不碰就停。跟着设备走:手机上省电,桌面上可以一直动。
    // 换过键名:旧键 `ambient_idle` 里多半存着旧默认值,沿用会让新默认不生效。
    #[serde(rename = "ambient_stop_minutes")]
    pub ambient_stop: AmbientStop,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            volume: DEFAULT_VOLUME,
            theme: ThemeMode::Dark,
            motion: true,
            shuffle: contract::SHUFFLE_BY_DEFAULT,
            play_effect: PlayEffect::Words,
            ambient_stop: AmbientStop::default(),
        }
    }
}

/// 落盘格式的原样镜像,只在解析时用。
///
/// 与 `Settings` 分开是为了迁移:琥珀年代存的是 `dark` 布尔,三值枚举
/// 落地后是 `theme` 字符串。两个字段都认,`theme` 优先。「动态效果」接替了
/// 「动态极光按钮」的 `aurora_buttons`:关过极光的人多半也不要回弹,照搬它的值。
#[derive(Deserialize, Default)]
#[serde(default)]
struct RawSettings {
    volume: Option<f32>,
    dark: Option<bool>,
    theme: Option<ThemeMode>,
    motion: Option<bool>,
    aurora_buttons: Option<bool>,
    shuffle: Option<bool>,
    /// 这两项收任意 JSON 值,不直接收目标类型:认不得的(删掉的效果、手改坏的数)
    /// 只让那一项落默认,不让整份设置解析失败、把音量一起冲掉。
    play_effect: Option<serde_json::Value>,
    ambient_stop_minutes: Option<serde_json::Value>,
}

/// 把文本解析成设置。**任何解析不了的东西都退回默认值**。
///
/// 文件是手可以改的,也可能写到一半断电。这里返回 `Result` 的话,
/// 每个调用点都要再决定一次"坏了怎么办",而答案永远是同一个。
pub fn parse(raw: &str) -> Settings {
    let raw: RawSettings =
        serde_json::from_str(raw).unwrap_or_default();

    Settings {
        // 文件里的数也要夹:手改成 5 存进去,rodio 照单全收(见 audio::clamped_volume)
        volume: audio_clamp(
            raw.volume.unwrap_or(DEFAULT_VOLUME),
        ),
        // 新字段优先;没有就翻译琥珀年代的 dark 布尔;都没有落默认(深色)。
        theme: raw.theme.unwrap_or(match raw.dark {
            Some(false) => ThemeMode::Light,
            _ => ThemeMode::Dark,
        }),
        // 新字段优先;没有就沿用极光开关;都没有默认开,与 Settings::default 一致。
        motion: raw
            .motion
            .or(raw.aurora_buttons)
            .unwrap_or(true),
        shuffle: raw
            .shuffle
            .unwrap_or(contract::SHUFFLE_BY_DEFAULT),
        play_effect: raw
            .play_effect
            .and_then(|name| {
                serde_json::from_value(name).ok()
            })
            .unwrap_or_default(),
        ambient_stop: raw
            .ambient_stop_minutes
            .and_then(|value| value.as_u64())
            .map_or_else(
                AmbientStop::default,
                AmbientStop::from_minutes,
            ),
    }
}

/// 渲染成要落盘的文本。
pub fn render(settings: &Settings) -> String {
    serde_json::to_string(settings)
        .unwrap_or_else(|_| String::new())
}

/// 夹音量。
///
/// 与 `audio::clamped_volume` 同一条规矩,但这个 crate 不依赖 `audio`
/// (客户端的网络层不该为了一个 clamp 拖进音频栈),故各写一份;
/// 两处都有测试钉着同样的边界。
fn audio_clamp(volume: f32) -> f32 {
    if volume.is_nan() {
        return DEFAULT_VOLUME;
    }

    volume.clamp(0.0, 1.0)
}

/// 读这台设备的设置。读不到、读坏了都给默认值。
pub fn load() -> Settings {
    crate::platform::load_settings()
        .as_deref()
        .map_or_else(Settings::default, parse)
}

/// 存这台设备的设置。失败只记一笔日志。
pub fn save(settings: &Settings) {
    crate::platform::save_settings(&render(settings));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 存进去再读出来是同一份设置。
    #[test]
    fn volume_survives_a_round_trip() {
        let settings = Settings {
            volume: 0.42,
            ..Settings::default()
        };

        assert_eq!(parse(&render(&settings)), settings);
    }

    /// 明暗的选择也跟着设备走,与音量同一条路。三档都存得住。
    #[test]
    fn the_theme_choice_survives_a_round_trip() {
        for theme in [
            ThemeMode::Dark,
            ThemeMode::Light,
            ThemeMode::System,
        ] {
            let settings = Settings {
                volume: 0.42,
                theme,
                ..Settings::default()
            };

            assert_eq!(parse(&render(&settings)), settings);
        }
    }

    /// **边界:琥珀年代的设置文件存的是 `dark` 布尔。**
    ///
    /// 三值枚举落地前,明暗是一位 bool。老文件不该退回默认
    /// (那会冲掉音量),bool 要翻译成对应的那一档。
    #[test]
    fn an_amber_era_dark_bool_becomes_the_matching_mode() {
        assert_eq!(
            parse(r#"{"volume":0.3,"dark":false}"#).theme,
            ThemeMode::Light,
            "存过浅色的该落到浅色档"
        );
        assert_eq!(
            parse(r#"{"volume":0.3,"dark":true}"#).theme,
            ThemeMode::Dark,
            "存过深色的该落到深色档"
        );
    }

    /// **边界:老的设置文件里没有这个字段。**
    ///
    /// 升级上来的用户手里那份 json 只有 volume。少一个字段不该让整份设置退回
    /// 默认(那会把他调好的音量一起冲掉),也不该把界面变成浅色 —— 深色是它
    /// 一直以来的样子。
    #[test]
    fn an_old_settings_file_without_a_theme_stays_dark() {
        // 升级前存下来的那份长这样:只有音量
        let parsed = parse(r#"{"volume":0.3}"#);

        assert_eq!(
            parsed.theme,
            ThemeMode::Dark,
            "没写过明暗就该是深色 —— 那是它一直以来的样子"
        );
        assert!(
            (parsed.volume - 0.3).abs() < f32::EPSILON,
            "少一个字段不该把已经存好的音量一起冲掉"
        );
    }

    /// 随机拨过就记住,没拨过默认开(用户 2026-12-26 定)。
    #[test]
    fn shuffle_survives_and_defaults_on() {
        let settings = Settings {
            shuffle: false,
            ..Settings::default()
        };
        assert!(!parse(&render(&settings)).shuffle);
        assert!(parse(r#"{"volume":0.3}"#).shuffle);
    }

    /// 动态效果的开关存得住,老文件没有这个字段时默认开。
    #[test]
    fn the_motion_toggle_survives_and_defaults_on() {
        let settings = Settings {
            motion: false,
            ..Settings::default()
        };
        assert_eq!(parse(&render(&settings)), settings);

        assert!(
            parse(r#"{"volume":0.3}"#).motion,
            "老文件该默认开"
        );
    }

    /// 关过「动态极光按钮」的老文件,动态效果也是关的;新字段在时以新字段为准。
    #[test]
    fn the_old_aurora_switch_carries_over() {
        assert!(
            !parse(r#"{"aurora_buttons":false}"#).motion,
            "关过极光的人不该被重新打开回弹"
        );
        assert!(
            parse(
                r#"{"aurora_buttons":false,"motion":true}"#
            )
            .motion,
            "新字段优先"
        );
    }

    /// 播放页效果的选择存得住,落盘的是名字;老文件没有这个字段时是默认的化字。
    #[test]
    fn the_play_effect_survives_and_defaults_to_words() {
        for (effect, name) in [
            (PlayEffect::Words, "words"),
            (PlayEffect::Object, "object"),
            (PlayEffect::Terrain, "terrain"),
            (PlayEffect::Diorama, "diorama"),
        ] {
            let settings = Settings {
                play_effect: effect,
                ..Settings::default()
            };
            let raw = render(&settings);
            assert!(raw.contains(&format!(
                r#""play_effect":"{name}""#
            )));
            assert_eq!(parse(&raw), settings);
        }
        assert_eq!(
            parse(r#"{"volume":0.3}"#).play_effect,
            PlayEffect::Words
        );
    }

    /// 旧键里存着的旧默认值不算数:升级上来的人也看得到新默认。
    #[test]
    fn the_old_viz_effect_key_is_ignored() {
        let parsed = parse(
            r#"{"volume":0.3,"viz_effect":"object"}"#,
        );
        assert_eq!(parsed.play_effect, PlayEffect::Words);
        assert!((parsed.volume - 0.3).abs() < f32::EPSILON);
    }

    /// 默认一小时。
    #[test]
    fn the_ambient_stop_defaults_to_an_hour() {
        let hour = AmbientStop::After(
            NonZeroU16::new(60).expect("非零"),
        );
        assert_eq!(Settings::default().ambient_stop, hour);
        assert_eq!(
            parse(r#"{"volume":0.3}"#).ambient_stop,
            hour
        );
    }

    /// 旧键里存着的旧默认值不算数,别的设置照读。
    #[test]
    fn the_old_ambient_idle_key_is_ignored() {
        let parsed = parse(
            r#"{"volume":0.3,"ambient_idle":"seconds30"}"#,
        );
        assert_eq!(
            u16::from(parsed.ambient_stop),
            60,
            "旧键不该盖过新默认"
        );
        assert!((parsed.volume - 0.3).abs() < f32::EPSILON);
    }

    /// 任意分钟数与「一直动」都存得住。
    #[test]
    fn the_ambient_stop_survives_a_round_trip() {
        for minutes in [1, 45, 1440, 0] {
            let settings = Settings {
                ambient_stop: AmbientStop::from_minutes(
                    minutes,
                ),
                ..Settings::default()
            };
            assert_eq!(parse(&render(&settings)), settings);
        }
        assert!(
            render(&Settings::default())
                .contains(r#""ambient_stop_minutes":60"#)
        );
    }

    /// 0 是一直动,超上限夹到一天。
    #[test]
    fn zero_means_never_and_large_values_are_capped() {
        let read = |raw: &str| parse(raw).ambient_stop;
        assert_eq!(
            read(r#"{"ambient_stop_minutes":0}"#),
            AmbientStop::Never
        );
        for raw in [
            r#"{"ambient_stop_minutes":1441}"#,
            r#"{"ambient_stop_minutes":70000}"#,
        ] {
            assert_eq!(u16::from(read(raw)), 1440, "{raw}");
        }
    }

    /// 认不得的值只让这一项落默认。
    #[test]
    fn an_invalid_ambient_stop_falls_back_alone() {
        for value in ["-5", "1.5", "\"forever\"", "null"] {
            let parsed = parse(&format!(
                r#"{{"volume":0.3,"ambient_stop_minutes":{value}}}"#
            ));
            assert_eq!(
                u16::from(parsed.ambient_stop),
                60,
                "{value}"
            );
            assert!(
                (parsed.volume - 0.3).abs() < f32::EPSILON
            );
        }
    }

    /// **边界:认不得的效果名。** 只落回默认效果,别的设置原样保住 ——
    /// 删掉一个效果不该把用户调好的音量一起冲掉。
    #[test]
    fn an_unknown_play_effect_falls_back_alone() {
        for value in ["\"hologram\"", "7", "null"] {
            let parsed = parse(&format!(
                r#"{{"volume":0.3,"play_effect":{value}}}"#
            ));
            assert_eq!(
                parsed.play_effect,
                PlayEffect::Words,
                "{value}"
            );
            assert!(
                (parsed.volume - 0.3).abs() < f32::EPSILON
            );
        }
    }

    /// 没有设置文件时给默认值,不是错误 —— 第一次启动走的就是这条路。
    #[test]
    fn a_missing_settings_file_reads_the_default() {
        assert_eq!(parse(""), Settings::default());
    }

    /// 文件坏了(手改花了、写一半断电)也给默认值。
    ///
    /// 设置存不下不该拖垮启动 —— 与会话文件同一条规矩。
    #[test]
    fn a_corrupt_settings_file_falls_back_to_the_default() {
        for broken in [
            "{not json",
            "null",
            "[]",
            "{\"volume\": \"大声点\"}",
        ] {
            assert_eq!(
                parse(broken),
                Settings::default(),
                "{broken:?} 该退回默认值"
            );
        }
    }

    /// 文件里的音量也要夹:手改成 5 存进去,rodio 照单全收。
    #[test]
    fn a_hand_edited_volume_is_clamped() {
        assert!(
            (parse("{\"volume\": 5}").volume - 1.0).abs()
                < f32::EPSILON
        );
        assert!(
            (parse("{\"volume\": -2}").volume).abs()
                < f32::EPSILON
        );
    }
}

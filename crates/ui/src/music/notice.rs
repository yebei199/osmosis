//! 要说给用户听的几句话:断流的横幅、启动时连不上服务端、点了暂无音源的歌。

use super::*;
use crate::Player;
use crate::Shell;

/// 声音放到一半没了:停下,弹横幅,再去问清是哪一种没了。
///
/// 先弹粗文案,不等探测 —— 等的话最坏要让用户对着没声音的界面干等二十多秒,
/// 那个区间里他已经在想"是不是卡死了"(见 `docs/adr/0013`)。
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn report_stream_loss(
    ui: &MainWindow,
    deck: &Deck,
) {
    // 证据取走即清空。这个条件会一直成立到下次换歌,不清的话横幅每秒重弹一次。
    deck.stream.borrow_mut().take();

    let opening = describe_stream_loss(None);
    deck.playback.borrow_mut().fail(opening.to_owned());
    ui.global::<Player>().set_is_playing(false);
    ui.global::<Player>().set_playback_text(
        describe_playback(deck.playback.borrow().state())
            .into(),
    );
    // 经过 notice 而不是直接写:`banner-tab` 归那个模块管,绕过去的话
    // 上一条提示留下的去处会挂到这句断流上。
    crate::notice::banner_without_link(
        ui,
        opening.to_owned(),
    );

    // 探测结果回来了再把话说准。探不通=本机没网,探得通=这条播放地址不行了。
    let weak = ui.as_weak();
    slint::spawn_local(async move {
        let reachable = api::health().await.is_ok();
        if let Some(ui) = weak.upgrade() {
            // 期间用户可能已经把横幅关了,或者又放起了别的歌 —— 那就不打扰他。
            if !ui
                .global::<Shell>()
                .get_banner_text()
                .is_empty()
            {
                crate::notice::banner_without_link(
                    &ui,
                    describe_stream_loss(Some(reachable))
                        .to_owned(),
                );
            }
        }
    })
    .expect("event loop must be running");
}

/// 声卡打不开的那条横幅:要出声而打不开时挂上,打开了自己收。
///
/// 一次故障只弹一回:用户手动关掉之后,到声卡好了再坏才会再弹。
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
pub(super) struct OutputFaultBanner {
    /// 这次故障弹出去的那一句。
    told: RefCell<Option<String>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl OutputFaultBanner {
    /// 照此刻的故障(见 `audio::Player::output_fault`)更新横幅。
    pub(super) fn update(
        &self,
        ui: &MainWindow,
        fault: Option<String>,
    ) {
        let mut told = self.told.borrow_mut();
        match (fault, told.as_ref()) {
            (Some(why), None) => {
                let text = describe_output_fault(&why);
                crate::notice::banner_without_link(
                    ui,
                    text.clone(),
                );
                *told = Some(text);
            }
            (None, Some(text)) => {
                // 只收自己那句:这期间横幅可能换成了别的
                let shell = ui.global::<Shell>();
                if shell.get_banner_text() == text.as_str()
                {
                    shell.set_banner_text(
                        Default::default(),
                    );
                }
                *told = None;
            }
            _ => {}
        }
    }
}

/// 点了暂无音源的歌说的那句。
#[cfg(not(target_arch = "wasm32"))]
const NO_SOURCE: &str = "暂无音源,服务器会接着找";

/// 点中的这首暂无音源:说一句,交回 `true`,调用方就此打住 —— 不发请求,
/// 也不动正在放的那首。
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn refuse_without_source(
    ui: &MainWindow,
    track: &TrackDto,
) -> bool {
    if track.facets.no_source {
        crate::notice::show(ui, NO_SOURCE.to_owned());
    }
    track.facets.no_source
}

/// 开机静默自检:`GET /health` 一次,健康就一声不吭。
///
/// Server 页删掉之后,这是协议版本协商唯一的运行时入口(`api::health` 内部
/// 比对 `PROTOCOL_VERSION`)。
///
/// 坏消息走横幅:这是**开机那一刻**的一次探测,不是一个会自己更新的状态。
/// 写进播放状态行的话,上游恢复之后没有任何东西会重算它,那句「失败: 上游超时」
/// 就一直挂在歌单顶上(见 `crate::notice`)。
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn startup_check(ui: &MainWindow) {
    let weak = ui.as_weak();
    slint::spawn_local(async move {
        let result = api::health().await.map(|_dto| ());
        if let Some(message) = describe_startup(&result)
            && let Some(ui) = weak.upgrade()
        {
            crate::notice::show(&ui, message);
        }
    })
    .expect("event loop must be running");
}

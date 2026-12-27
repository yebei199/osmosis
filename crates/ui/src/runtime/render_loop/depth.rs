//! 封面的远近图什么时候取、取到了交给谁。当前效果是化字或走进封面时才取,一张封面取一次;
//! 取不到这首不再问:化字画平的,走进封面由化字顶上。

use core::time::Duration;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use slint::ComponentHandle as _;

use crate::imagery::depth::{self, Found};
use crate::music::CoverFeed;
use crate::viz::effect::takes_depth;
use crate::{DepthMap, DepthUpdate, MainWindow, Viz};

/// 服务端忙时隔多久再问,最多再问几次。
const RETRY_AFTER: Duration = Duration::from_secs(4);
const RETRIES: u32 = 3;

/// 一张封面的远近图问到哪一步了。
#[derive(Default)]
struct Ledger {
    /// 问的是第几张封面(见 [`CoverFeed::origin`])。
    asked: Option<u64>,
    /// 还能再问几次。
    left: u32,
    ready: Option<Arc<DepthMap>>,
}

impl Ledger {
    /// 摆着的是第 `turn` 张封面;`wanted`:当前效果用得上。这一帧要不要去问。
    fn ask(
        &mut self,
        turn: Option<u64>,
        wanted: bool,
    ) -> bool {
        if self.asked != turn {
            // 换了封面,为上一张问的都作废。
            *self = Self::default();
        }
        if !wanted || turn.is_none() || self.asked.is_some()
        {
            return false;
        }
        self.asked = turn;
        self.left = RETRIES;
        true
    }

    /// 第 `turn` 张有了答复。交回要不要再问一次。
    fn answer(&mut self, turn: u64, found: Found) -> bool {
        if self.asked != Some(turn) {
            return false;
        }
        match found {
            Found::Map(map) => {
                self.ready = Some(Arc::new(map));
                false
            }
            Found::Busy if self.left > 0 => {
                self.left -= 1;
                true
            }
            Found::Busy | Found::Missing => false,
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct DepthDesk {
    ledger: Rc<RefCell<Ledger>>,
}

impl DepthDesk {
    /// 每帧一次:跟上摆着的那张封面,该问就去问。
    pub(super) fn follow(
        &self,
        ui: &MainWindow,
        cover: &CoverFeed,
    ) {
        let origin = cover.origin();
        let turn = origin.as_ref().map(|(turn, _)| *turn);
        let asks =
            self.ledger.borrow_mut().ask(turn, wanted(ui));
        if asks && let Some((turn, url)) = origin {
            self.fetch(ui, turn, url);
        }
    }

    /// 有一张在等人取。
    pub(super) fn pending(&self) -> bool {
        self.ledger.borrow().ready.is_some()
    }

    pub(super) fn take(&self) -> DepthUpdate {
        self.ledger.borrow_mut().ready.take().map_or(
            DepthUpdate::Unchanged,
            DepthUpdate::Show,
        )
    }

    fn fetch(
        &self,
        ui: &MainWindow,
        turn: u64,
        url: String,
    ) {
        let desk = self.clone();
        let weak = ui.as_weak();
        let _ = slint::spawn_local(async move {
            let found = depth::fetch(&url).await;
            if let Some(ui) = weak.upgrade()
                && desk.receive(&ui, turn, found)
            {
                desk.retry(&ui, turn, url);
            }
        });
    }

    /// 收下答复,交回要不要过一会儿再问。取到了就叫醒渲染循环:它可能正定格着。
    fn receive(
        &self,
        ui: &MainWindow,
        turn: u64,
        found: Found,
    ) -> bool {
        let again =
            self.ledger.borrow_mut().answer(turn, found);
        if self.pending() {
            crate::runtime::pace::settle(ui);
        }
        again
    }

    fn retry(
        &self,
        ui: &MainWindow,
        turn: u64,
        url: String,
    ) {
        let desk = self.clone();
        let weak = ui.as_weak();
        slint::Timer::single_shot(RETRY_AFTER, move || {
            let Some(ui) = weak.upgrade() else { return };
            let current =
                desk.ledger.borrow().asked == Some(turn);
            if !current {
                return;
            }
            if wanted(&ui) {
                desk.fetch(&ui, turn, url);
            } else {
                // 换到别的效果去了:不问,换回来时从头问。
                *desk.ledger.borrow_mut() =
                    Ledger::default();
            }
        });
    }
}

fn wanted(ui: &MainWindow) -> bool {
    takes_depth(ui.global::<Viz>().get_viz_effect())
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    fn map() -> Found {
        Found::Map(DepthMap {
            width: 1,
            height: 1,
            near: vec![9],
        })
    }

    /// 当作服务端答了第 `turn` 张。给整条渲染循环的测试用。
    pub(in super::super) fn deliver(
        desk: &DepthDesk,
        ui: &MainWindow,
        turn: u64,
    ) {
        desk.receive(ui, turn, map());
    }

    /// 用不上时不问;用得上了问一次,之后每帧都不再问。
    #[test]
    fn a_cover_is_asked_about_once_and_only_when_wanted() {
        let mut ledger = Ledger::default();
        assert!(!ledger.ask(Some(1), false));
        assert!(!ledger.ask(None, true), "没有封面可问");
        assert!(ledger.ask(Some(1), true));
        assert!(!ledger.ask(Some(1), true));
        assert!(!ledger.ask(Some(1), false));
        assert!(!ledger.ask(Some(1), true));
        assert!(
            ledger.ask(Some(2), true),
            "换了封面该再问"
        );
    }

    /// 没有的那张不再问。
    #[test]
    fn a_missing_map_is_final() {
        let mut ledger = Ledger::default();
        ledger.ask(Some(1), true);
        assert!(!ledger.answer(1, Found::Missing));
        assert!(ledger.ready.is_none());
        assert!(!ledger.ask(Some(1), true));
    }

    /// 忙就再问,最多三次。
    #[test]
    fn a_busy_server_is_asked_three_more_times() {
        let mut ledger = Ledger::default();
        ledger.ask(Some(1), true);
        let again: Vec<bool> = (0..5)
            .map(|_| ledger.answer(1, Found::Busy))
            .collect();
        assert_eq!(again, [true, true, true, false, false]);
    }

    /// 路上换了封面:上一张的答复不算,取到还没交出去的也作废。
    #[test]
    fn an_answer_for_the_previous_cover_is_dropped() {
        let mut ledger = Ledger::default();
        ledger.ask(Some(1), true);
        ledger.ask(Some(2), true);
        ledger.answer(1, map());
        assert!(ledger.ready.is_none());

        ledger.answer(2, map());
        assert!(ledger.ready.is_some());
        ledger.ask(None, true);
        assert!(ledger.ready.is_none());
    }
}

//! 后台备料。同一时刻只备一张:连着换几首歌,中间那几张直接跳过,不会一串几百毫秒的活
//! 同时占着内存。

use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread;

/// `O` 是要备的料,`T` 是备好的。每一单带着轮次,取的人据此认出过了期的。
pub(super) struct Workshop<O, T> {
    make: fn(O) -> T,
    running: Option<(u64, Receiver<T>)>,
    next: Option<(u64, O)>,
}

impl<O, T> Workshop<O, T>
where
    O: Send + 'static,
    T: Send + 'static,
{
    pub(super) fn new(make: fn(O) -> T) -> Self {
        Self {
            make,
            running: None,
            next: None,
        }
    }

    /// 下一单。还没开工的上一单作废。
    pub(super) fn order(&mut self, turn: u64, order: O) {
        self.next = Some((turn, order));
        self.start();
    }

    /// 第 `turn` 轮的还在备。
    pub(super) fn busy(&self, turn: u64) -> bool {
        let running =
            self.running.as_ref().map(|(at, _)| *at);
        let next = self.next.as_ref().map(|(at, _)| *at);
        [running, next].contains(&Some(turn))
    }

    /// 取走备好的一单:它是第几轮的,与备出来的东西。
    pub(super) fn collect(&mut self) -> Option<(u64, T)> {
        let (turn, made) = self.running.as_ref()?;
        let made = match made.try_recv() {
            Ok(made) => Some((*turn, made)),
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => {
                log::warn!("布景没备成,这首用不上");
                None
            }
        };
        self.running = None;
        self.start();
        made
    }

    fn start(&mut self) {
        if self.running.is_some() {
            return;
        }
        let Some((turn, order)) = self.next.take() else {
            return;
        };
        let (done, made) = channel();
        let make = self.make;
        let started = thread::Builder::new()
            .name("diorama".to_owned())
            .spawn(move || {
                // 收的人不在了就是整个场景都关了,白做一张而已。
                let _ = done.send(make(order));
            });
        match started {
            Ok(_) => self.running = Some((turn, made)),
            Err(err) => log::warn!("起不来备料线程: {err}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use similar_asserts::assert_eq;

    use super::*;

    /// 一直取到手上没活为止。
    fn drain(
        workshop: &mut Workshop<Receiver<u8>, u8>,
    ) -> Vec<(u64, u8)> {
        let mut made = Vec::new();
        for _ in 0..2_000 {
            made.extend(workshop.collect());
            if workshop.running.is_none() {
                return made;
            }
            thread::sleep(Duration::from_millis(1));
        }
        panic!("两秒还没备完");
    }

    /// 放行了才备得完的一单。
    fn wait(order: Receiver<u8>) -> u8 {
        order.recv().expect("该有人放行")
    }

    /// 备的时候又来两单:正在备的照做完,中间那单跳过,最后那单接着备。
    #[test]
    fn only_the_latest_waiting_order_is_made() {
        let mut workshop = Workshop::new(wait);
        let gates = [1, 2, 3].map(|turn| {
            let (open, gate) = channel();
            workshop.order(turn, gate);
            open
        });
        assert!(workshop.busy(1));
        assert!(!workshop.busy(2));
        assert!(workshop.busy(3));
        assert_eq!(workshop.collect(), None);

        gates[0].send(10).expect("第一单在等");
        gates[2].send(30).expect("第三单在等");
        assert_eq!(
            drain(&mut workshop),
            [(1, 10), (3, 30)]
        );
        assert!(!workshop.busy(3));
    }

    /// 备料那边崩了:这单没有结果,之后照常能接新的。
    #[test]
    fn a_failed_order_does_not_block_the_next() {
        let mut workshop = Workshop::new(wait);
        let (open, gate) = channel();
        workshop.order(1, gate);
        drop(open);
        assert!(drain(&mut workshop).is_empty());

        let (open, gate) = channel();
        workshop.order(2, gate);
        open.send(7).expect("第二单在等");
        assert_eq!(drain(&mut workshop), [(2, 7)]);
    }
}

//! 在后台线程里算 [`Cloud`]。同一时刻只算一张:算着的时候又来一张,等手上那张算完再算
//! 最新的,中间的不算;换了封面,算出来的旧的不交。

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use super::{Cloud, Depth, Print};

type Job = (Print, Depth);

pub(crate) struct Carver<T = Cloud> {
    carve: fn(&Print, &Depth) -> T,
    working: Option<Receiver<T>>,
    /// 手上那张算出来也没用了。
    stale: bool,
    next: Option<Job>,
}

impl Default for Carver {
    fn default() -> Self {
        Self::with(Cloud::of)
    }
}

impl<T: Send + 'static> Carver<T> {
    fn with(carve: fn(&Print, &Depth) -> T) -> Self {
        Self {
            carve,
            working: None,
            stale: false,
            next: None,
        }
    }

    pub(crate) fn ask(
        &mut self,
        print: Print,
        depth: Depth,
    ) {
        self.forget();
        self.next = Some((print, depth));
        self.start();
    }

    /// 换了封面:手上的、等着的都不要了。
    pub(crate) fn forget(&mut self) {
        self.next = None;
        self.stale = self.working.is_some();
    }

    /// 算好了就交一次。
    pub(crate) fn take(&mut self) -> Option<T> {
        let done = match self.working.as_ref()?.try_recv() {
            Ok(done) => Some(done),
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => {
                log::warn!("封面的立体没算成,画平的");
                None
            }
        };
        self.working = None;
        let stale = std::mem::take(&mut self.stale);
        self.start();
        done.filter(|_| !stale)
    }

    /// 有一张还没交,得接着来问。
    pub(crate) fn busy(&self) -> bool {
        self.next.is_some()
            || (self.working.is_some() && !self.stale)
    }

    fn start(&mut self) {
        if self.working.is_some() {
            return;
        }
        let Some((print, depth)) = self.next.take() else {
            return;
        };
        let carve = self.carve;
        let (done, working) = channel();
        let spawned = std::thread::Builder::new()
            .name("carve".to_owned())
            .spawn(move || {
                // 没人等了就算了。
                let _ = done.send(carve(&print, &depth));
            });
        match spawned {
            Ok(_) => self.working = Some(working),
            Err(err) => {
                log::warn!("封面的立体没处算: {err}");
            }
        }
    }
}

#[cfg(test)]
mod tests;

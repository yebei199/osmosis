//! 一首歌出声之后多久封面跳起来:第一版拍子、整首结果、远近图各用了多久,一首记一行日志,
//! 给实测用。少哪样封面都不涨(docs/adr/0052)。

use std::sync::{Arc, Mutex, PoisonError};

use web_time::Instant;

/// 第一版拍子从哪来。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Origin {
    /// 以前听过,存在磁盘上。
    Saved,
    /// 上一首放着的时候听好的。
    Ahead,
    /// 开始放了才听的。
    Live,
}

impl Origin {
    fn name(self) -> &'static str {
        match self {
            Self::Saved => "存盘",
            Self::Ahead => "提前听好",
            Self::Live => "现听",
        }
    }
}

/// 一首歌的账。
struct Account {
    track: String,
    sound: Option<Instant>,
    first: Option<(Origin, Instant)>,
    whole: Option<Instant>,
    depth: Option<Instant>,
    told: bool,
}

impl Account {
    fn new(track: &str) -> Self {
        Self {
            track: track.to_owned(),
            sound: None,
            first: None,
            whole: None,
            depth: None,
            told: false,
        }
    }

    fn complete(&self) -> bool {
        self.sound.is_some()
            && self.whole.is_some()
            && self.depth.is_some()
    }

    /// 要记的那一行。没出过声、已经记过的没有。
    fn tell(&mut self) -> Option<String> {
        let sound = self.sound?;
        if std::mem::replace(&mut self.told, true) {
            return None;
        }
        // 出声之前就好了的算 0
        let after = |at: Option<Instant>| {
            at.map_or_else(
                || "没有".to_owned(),
                |at| {
                    let waited =
                        at.saturating_duration_since(sound);
                    format!("{} 毫秒", waited.as_millis())
                },
            )
        };
        let (origin, first) = self.first.unzip();
        Some(format!(
            "涨落 {}: 来源 {}, 第一版 {}, 整首 {}, 远近图 {}",
            self.track,
            origin.map_or("没有", Origin::name),
            after(first),
            after(self.whole),
            after(self.depth),
        ))
    }
}

/// 眼下这首的账。克隆出来的是同一本,听的线程、界面、渲染循环各记各的。
#[derive(Clone, Default)]
pub(crate) struct Debut(Arc<Mutex<Option<Account>>>);

impl Debut {
    /// 换到 `track` 了,还没出声。上一首没凑齐的就这样记下。
    pub(crate) fn begin(&self, track: &str) {
        let last =
            self.account().replace(Account::new(track));
        say(last.and_then(|mut last| last.tell()));
    }

    /// `track` 出声了。
    pub(crate) fn sound(&self, track: &str, now: Instant) {
        self.note(Some(track), |account| {
            account.sound.get_or_insert(now);
        });
    }

    /// `track` 有了一版拍子。不是眼下这首的不记。
    pub(crate) fn rhythm(
        &self,
        track: &str,
        origin: Origin,
        whole: bool,
        now: Instant,
    ) {
        self.note(Some(track), |account| {
            account.first.get_or_insert((origin, now));
            if whole {
                account.whole.get_or_insert(now);
            }
        });
    }

    /// 眼下这张封面的远近图交给画面了。
    pub(crate) fn depth(&self, now: Instant) {
        self.note(None, |account| {
            account.depth.get_or_insert(now);
        });
    }

    fn note(
        &self,
        track: Option<&str>,
        write: impl FnOnce(&mut Account),
    ) {
        let line = {
            let mut account = self.account();
            let Some(account) =
                account.as_mut().filter(|it| {
                    track.is_none_or(|track| {
                        it.track == track
                    })
                })
            else {
                return;
            };
            write(account);
            account
                .complete()
                .then(|| account.tell())
                .flatten()
        };
        // 日志可能要等磁盘,不拿着锁写:渲染循环也要这把锁
        say(line);
    }

    fn account(
        &self,
    ) -> std::sync::MutexGuard<'_, Option<Account>> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

fn say(line: Option<String>) {
    if let Some(line) = line {
        log::info!("{line}");
    }
}

#[cfg(test)]
mod tests {
    use core::time::Duration;

    use similar_asserts::assert_eq;

    use super::*;

    /// 眼下这本账此刻会写成什么。
    fn line(debut: &Debut) -> Option<String> {
        debut.account().as_mut().and_then(Account::tell)
    }

    /// 从出声算起;出声之前就好了的是 0,只认第一回,别的歌的不混进来。
    #[test]
    fn waits_are_counted_from_the_first_sound() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let debut = Debut::default();
        debut.begin("a");
        debut.depth(at(50));
        debut.sound("a", at(100));
        debut.rhythm("b", Origin::Live, true, at(200));
        debut.rhythm("a", Origin::Live, false, at(2_600));
        debut.rhythm("a", Origin::Live, false, at(4_000));
        assert_eq!(
            line(&debut).as_deref(),
            Some(
                "涨落 a: 来源 现听, 第一版 2500 毫秒, \
                 整首 没有, 远近图 0 毫秒"
            )
        );
    }

    /// 凑齐了当场记一行,之后不再记;没出过声的不记。
    #[test]
    fn each_song_is_told_once() {
        let now = Instant::now();
        let debut = Debut::default();
        debut.begin("a");
        assert_eq!(line(&debut), None);
        debut.sound("a", now);
        debut.rhythm("a", Origin::Saved, true, now);
        assert!(!debut.account().as_ref().unwrap().told);
        debut.depth(now);
        assert!(debut.account().as_ref().unwrap().told);
        assert_eq!(line(&debut), None);
    }
}

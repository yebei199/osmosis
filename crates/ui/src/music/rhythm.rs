//! 在放的这首歌的节奏,给播放页的画面(docs/adr/0047)。后台听出来的,整首下完几秒后才到。
//!
//! 手上那份记着自己是哪一首的,取的时候说要哪一首,所以换歌时这里什么都不必清。

use std::sync::{Arc, Mutex, PoisonError};

use crate::viz::VizStretch;

#[derive(Default)]
struct Heard {
    track: String,
    stretches: Option<Arc<[VizStretch]>>,
}

/// 克隆出来的是同一份。听的那条线程往里放,渲染循环每帧来取。
#[derive(Clone, Default)]
pub(crate) struct RhythmFeed(Arc<Mutex<Heard>>);

impl RhythmFeed {
    /// `track` 的节奏听出来了。上一首的顶掉。
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn store(
        &self,
        track: String,
        passages: &[audio::rhythm::Passage],
    ) {
        let stretches = passages.iter().map(seen).collect();
        *self.heard() = Heard {
            track,
            stretches: Some(stretches),
        };
    }

    /// `track` 的节奏。还没听出来、听不出来都是 `None`。
    pub(crate) fn of(
        &self,
        track: &str,
    ) -> Option<Arc<[VizStretch]>> {
        let heard = self.heard();
        heard
            .stretches
            .clone()
            .filter(|_| heard.track == track)
    }

    fn heard(&self) -> std::sync::MutexGuard<'_, Heard> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn seen(passage: &audio::rhythm::Passage) -> VizStretch {
    VizStretch {
        start: passage.start,
        end: passage.end,
        loudness: passage.level,
        beats: passage.beats.map_or(0, Into::into),
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU8;

    use audio::rhythm::Passage;
    use similar_asserts::assert_eq;

    use super::*;

    /// 只认自己那一首;下一首的到了就顶掉。
    #[test]
    fn a_rhythm_belongs_to_its_own_song() {
        let feed = RhythmFeed::default();
        assert!(feed.of("").is_none(), "一首都没听过");

        let heard = [
            Passage {
                start: 0.0,
                end: 1.5,
                level: -30.0,
                beats: None,
            },
            Passage {
                start: 1.5,
                end: 3.0,
                level: -12.0,
                beats: NonZeroU8::new(3),
            },
        ];
        feed.store("a".to_owned(), &heard);
        assert!(feed.of("b").is_none());
        let stretches = feed.of("a").expect("是这一首的");
        assert_eq!(
            stretches.to_vec(),
            [
                VizStretch {
                    start: 0.0,
                    end: 1.5,
                    loudness: -30.0,
                    beats: 0,
                },
                VizStretch {
                    start: 1.5,
                    end: 3.0,
                    loudness: -12.0,
                    beats: 3,
                },
            ]
        );

        feed.store("b".to_owned(), &heard);
        assert!(feed.of("a").is_none());
        assert!(feed.of("b").is_some());
    }
}

//! 在放的这首歌的节奏,给播放页的画面(docs/adr/0052)。后台听出来的,先有开头,再一段一段补齐。
//! 听出来的只在 [`audio::survey::Surveyor`] 手上有,这里每帧去问,换算成画面要的样子。

use std::sync::Arc;
#[cfg(not(target_arch = "wasm32"))]
use std::{cell::RefCell, rc::Rc};

#[cfg(not(target_arch = "wasm32"))]
use audio::{rhythm::Rhythm, survey::Surveyor};

use crate::viz::VizStretch;

/// 换算好的一版,与它是从哪一版换算来的。
#[cfg(not(target_arch = "wasm32"))]
type Converted = (Arc<Rhythm>, Arc<[VizStretch]>);

/// 测试摆的一首:歌的标识与听出来的。
#[cfg(test)]
type Staged = (String, Arc<Rhythm>);

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Default)]
pub(crate) struct RhythmFeed {
    surveyor: Surveyor,
    /// 最近换算的那一版。同一版每帧交出去的是同一份,画面靠它认出换没换。
    converted: Rc<RefCell<Option<Converted>>>,
    /// 测试摆的:哪一首、听出来什么。不必真的去听。
    #[cfg(test)]
    staged: Rc<RefCell<Option<Staged>>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl RhythmFeed {
    pub(super) fn new(surveyor: Surveyor) -> Self {
        Self {
            surveyor,
            ..Self::default()
        }
    }

    /// 当作 `track` 听出来的是 `rhythm`。
    #[cfg(test)]
    pub(crate) fn stage(
        &self,
        track: &str,
        rhythm: Rhythm,
    ) {
        self.staged.replace(Some((
            track.to_owned(),
            Arc::new(rhythm),
        )));
    }

    /// `track` 的节奏。还没听出来、听不出来都是 `None`。
    pub(crate) fn of(
        &self,
        track: &str,
    ) -> Option<Arc<[VizStretch]>> {
        let rhythm = self.heard(track)?;
        let mut converted = self.converted.borrow_mut();
        if let Some((from, stretches)) = converted.as_ref()
            && Arc::ptr_eq(from, &rhythm)
        {
            return Some(stretches.clone());
        }
        let stretches: Arc<[VizStretch]> = rhythm
            .passages
            .iter()
            .map(|passage| seen(passage, rhythm.loud))
            .collect();
        *converted = Some((rhythm, stretches.clone()));
        Some(stretches)
    }

    fn heard(&self, track: &str) -> Option<Arc<Rhythm>> {
        #[cfg(test)]
        if let Some((id, rhythm)) = &*self.staged.borrow()
            && id == track
        {
            return Some(rhythm.clone());
        }
        let heard = self.surveyor.found(track).rhythm?;
        Some(heard.rhythm)
    }
}

/// wasm 上没有原生音频栈,也就没有节奏。恒给 `None`,调用方不必判断平台。
#[cfg(target_arch = "wasm32")]
#[derive(Clone, Default)]
pub(crate) struct RhythmFeed;

#[cfg(target_arch = "wasm32")]
impl RhythmFeed {
    pub(crate) fn of(
        &self,
        _track: &str,
    ) -> Option<Arc<[VizStretch]>> {
        None
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn seen(
    passage: &audio::rhythm::Passage,
    loud: f32,
) -> VizStretch {
    VizStretch {
        start: passage.start,
        end: passage.end,
        loudness: passage.level - loud,
        beats: passage.beats.map_or(0, Into::into),
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU8;

    use audio::rhythm::Passage;
    use similar_asserts::assert_eq;

    use super::*;

    /// 只认自己那一首;响度换成比这首歌响起来时轻多少。同一版交出去的是同一份,换了一版才换。
    #[test]
    fn a_rhythm_belongs_to_its_own_song() {
        let feed = RhythmFeed::default();
        assert!(feed.of("a").is_none(), "一首都没听过");

        let rhythm = Rhythm {
            passages: vec![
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
            ],
            loud: -10.0,
        };
        feed.stage("a", rhythm.clone());
        assert!(feed.of("b").is_none());
        let stretches = feed.of("a").expect("是这一首的");
        assert_eq!(
            stretches.to_vec(),
            [
                VizStretch {
                    start: 0.0,
                    end: 1.5,
                    loudness: -20.0,
                    beats: 0,
                },
                VizStretch {
                    start: 1.5,
                    end: 3.0,
                    loudness: -2.0,
                    beats: 3,
                },
            ]
        );

        let again = feed.of("a").expect("还在");
        assert!(Arc::ptr_eq(&stretches, &again));
        feed.stage("a", rhythm);
        let newer = feed.of("a").expect("换了一版");
        assert!(!Arc::ptr_eq(&stretches, &newer));
    }
}

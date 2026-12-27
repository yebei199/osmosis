//! 布景没备好时由化字顶上,什么时候换过去。

/// 走进封面这一档里,这一帧由谁画。换到别的效果时重新来过。
#[derive(Clone, Copy, Debug, Default)]
pub struct Handover {
    standing_in: bool,
}

impl Handover {
    /// 这一帧由布景画吗。`ready`:布景备好了;`resting`:化字台上没有字。
    ///
    /// 化字顶上之后要等台上没有字才换回来:两者只有那时构图一样,唱到半句换会跳。
    pub fn opens(
        &mut self,
        ready: bool,
        resting: bool,
    ) -> bool {
        self.standing_in =
            !ready || (self.standing_in && !resting);
        !self.standing_in
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 切过来时布景已经备好:直接画,不管化字在做什么。
    #[test]
    fn a_ready_set_opens_at_once() {
        assert!(Handover::default().opens(true, false));
    }

    /// 没备好由化字顶上;备好了也等这句唱完。
    #[test]
    fn the_set_waits_for_the_line_to_end() {
        let mut handover = Handover::default();
        assert!(!handover.opens(false, true));
        assert!(!handover.opens(true, false));
        assert!(!handover.opens(true, false));
        assert!(handover.opens(true, true));
        assert!(handover.opens(true, false));
    }

    /// 换了封面,布景没了:又轮到化字。
    #[test]
    fn losing_the_set_brings_the_words_back() {
        let mut handover = Handover::default();
        assert!(handover.opens(true, false));
        assert!(!handover.opens(false, false));
        assert!(!handover.opens(true, false));
    }
}

//! 频谱行按低、中、高拆成三段电平。海报、流动背景、化字与封面实物都从这里听音乐。

/// 频谱行的长度:载荷里排在最前面的这么多字节。
pub(crate) const SPECTRUM: usize = 512;

/// 三段电平,各自归一到 0..=1。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Levels {
    pub bass: f32,
    pub mid: f32,
    pub treble: f32,
}

impl Levels {
    /// 整体有多响:三段各占一份,低频的 bin 少也不被高频淹掉。
    pub(crate) fn loudness(&self) -> f32 {
        (self.bass + self.mid + self.treble) / 3.0
    }
}

/// 把载荷开头的频谱行拆成三段电平(各段取均值 / 255)。
///
/// 段界与 `audio::spectrum` 的 bin 布局对齐:低频挤在行首。长度不足一行视为坏载荷,
/// 给静音电平 —— 载荷长度是跨 crate 的外部输入,坏了不 panic。
pub(crate) fn band_levels(audio: &[u8]) -> Levels {
    if audio.len() < SPECTRUM {
        return Levels::default();
    }
    let average = |range: core::ops::Range<usize>| {
        let len = range.len() as f32;
        audio[range]
            .iter()
            .map(|v| f32::from(*v))
            .sum::<f32>()
            / (len * 255.0)
    };
    Levels {
        bass: average(0..32),
        mid: average(32..160),
        treble: average(160..SPECTRUM),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 低段全 255、中段全 128、高段全 0 的合成行,三段均值各归其位;
    /// 后面跟着的波形行不掺进来。
    #[test]
    fn band_levels_average_the_three_ranges() {
        let mut audio = [255u8; 1024];
        audio[32..160].fill(128);
        audio[160..512].fill(0);
        let l = band_levels(&audio);
        assert!((l.bass - 1.0).abs() < 1e-3, "{l:?}");
        assert!(
            (l.mid - 128.0 / 255.0).abs() < 1e-3,
            "{l:?}"
        );
        assert_eq!(l.treble, 0.0);
    }

    /// 载荷长度不足(空、短):当静音,不 panic —— 长度是外部输入。
    #[test]
    fn a_short_payload_is_silence() {
        for audio in [&[][..], &[255u8; 10]] {
            assert_eq!(
                band_levels(audio),
                Levels::default()
            );
        }
    }

    /// 全满是 1,静音是 0。
    #[test]
    fn loudness_spans_silence_to_full() {
        assert_eq!(band_levels(&[0; 512]).loudness(), 0.0);
        let full = band_levels(&[255; 512]).loudness();
        assert!((full - 1.0).abs() < 1e-3, "{full}");
    }
}

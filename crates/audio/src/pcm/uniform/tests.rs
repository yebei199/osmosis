//! 标准答案是解析式:输出的第 n 帧就该是 `A·sin(2πf·n/48000)`。幅度、镜像、延迟哪一样错了,
//! 残差都会变大,不必各写一套量法。

use std::cell::Cell;
use std::num::NonZero;
use std::time::Duration;

use rodio::buffer::SamplesBuffer;
use rodio::{ChannelCount, Sample, SampleRate, Source};
use similar_asserts::assert_eq;

use crate::pcm::normalize;

const OUT: u32 = 48_000;
const RATES: [u32; 4] = [44_100, 88_200, 96_000, 192_000];
/// 开头结尾各留这么多帧不比:信号在那里突然出现、突然消失,本来就不是一条正弦。
/// 比滤波器长一点(最长 1280 帧输出)。
const EDGE: usize = 1_500;
/// 残差门槛,-80dB(对满幅)。线性插值在 10kHz 上是 -23dB。
const QUIET: f32 = 1e-4;

/// 一段采样,每取一个都先经过手里的那个函数。
struct Tampered<F>(SamplesBuffer, F);

impl<F> Iterator for Tampered<F>
where
    F: FnMut(&mut SamplesBuffer) -> Option<Sample>,
{
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        (self.1)(&mut self.0)
    }
}

impl<F> Source for Tampered<F>
where
    F: FnMut(&mut SamplesBuffer) -> Option<Sample>,
{
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        self.0.channels()
    }

    fn sample_rate(&self) -> SampleRate {
        self.0.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

fn sine(
    freq: f64,
    rate: u32,
    frames: usize,
) -> impl Iterator<Item = Sample> {
    (0..frames).map(move |n| {
        let turns = freq * n as f64 / f64::from(rate);
        (turns * std::f64::consts::TAU).sin() as Sample
    })
}

fn buffer(
    channels: u16,
    rate: u32,
    samples: Vec<Sample>,
) -> SamplesBuffer {
    SamplesBuffer::new(
        NonZero::new(channels).unwrap(),
        NonZero::new(rate).unwrap(),
        samples,
    )
}

/// 放完,拆成左右两路。
fn play(source: impl Source) -> (Vec<Sample>, Vec<Sample>) {
    let out: Vec<Sample> = normalize(source).collect();
    let (frames, rest) = out.as_chunks::<2>();
    assert!(rest.is_empty(), "不能剩半帧");
    frames.iter().map(|[l, r]| (*l, *r)).unzip()
}

/// 去掉两头之后,两路声音差得最远的那一处。
fn worst(
    got: &[Sample],
    want: impl Iterator<Item = Sample>,
) -> Sample {
    let body = got.len() - EDGE;
    got.iter()
        .zip(want)
        .take(body)
        .skip(EDGE)
        .map(|(got, want)| (got - want).abs())
        .fold(0.0, Sample::max)
}

/// 听得见的频率原样出来:幅度不掉、没有假音、不早不晚。
#[test]
fn every_audible_tone_survives_resampling_unchanged() {
    for rate in RATES {
        for freq in [1_000.0, 10_000.0, 15_000.0, 18_000.0]
        {
            let tone = sine(freq, rate, rate as usize / 5);
            let (left, _) =
                play(buffer(1, rate, tone.collect()));
            let off =
                worst(&left, sine(freq, OUT, left.len()));
            assert!(
                off < QUIET,
                "{rate}Hz 的 {freq}Hz 差了 {off}"
            );
        }
    }
}

/// 48kHz 装不下的频率要滤掉,不能折回来变成听得见的假音(30kHz 会变成 18kHz)。
#[test]
fn tones_above_the_output_range_are_removed() {
    for rate in [88_200, 96_000, 192_000] {
        let tone = sine(30_000.0, rate, rate as usize / 5);
        let (left, _) =
            play(buffer(1, rate, tone.collect()));
        let off = worst(&left, std::iter::repeat(0.0));
        assert!(off < QUIET, "{rate}Hz 残留 {off}");
    }
}

/// 多长进、多长出,一帧不少:比一块短的、正好一块的、多一帧的都一样。
#[test]
fn the_length_in_time_is_kept_to_the_frame() {
    for rate in [44_100_u32, 88_200, 96_000, 192_000, OUT] {
        for frames in [1_usize, 10, 1_176, 1_177, 4_410] {
            let (left, _) = play(buffer(
                2,
                rate,
                vec![0.25; frames * 2],
            ));
            let want = (frames as f64 * f64::from(OUT)
                / f64::from(rate))
            .ceil();
            assert_eq!(
                left.len(),
                want as usize,
                "{rate}Hz {frames} 帧"
            );
        }
    }
}

/// 曲尾的声音推得出来,而且在它该在的那一刻。
#[test]
fn a_click_near_the_end_comes_out_on_time() {
    // 离结尾 1/300 秒:两侧都是整数帧,147 对 160
    let mut samples = vec![0.0; 4_410];
    samples[4_410 - 147] = 1.0;
    let (left, _) = play(buffer(1, 44_100, samples));
    let loudest = (0..left.len())
        .max_by(|a, b| {
            left[*a].abs().total_cmp(&left[*b].abs())
        })
        .unwrap();
    assert_eq!(loudest, 4_800 - 160);
}

/// 左右各走各的;单声道两边一样;多声道取前两路。
#[test]
fn channels_keep_their_places() {
    let rate = 44_100;
    let frames = 8_820;
    let left: Vec<_> =
        sine(1_000.0, rate, frames).collect();
    let right: Vec<_> =
        sine(3_000.0, rate, frames).collect();
    for channels in [2_u16, 6] {
        let mut samples = Vec::new();
        for (l, r) in left.iter().zip(&right) {
            samples.extend([*l, *r]);
            samples.extend((2..channels).map(|_| 0.9_f32));
        }
        let (l, r) = play(buffer(channels, rate, samples));
        let n = l.len();
        assert!(worst(&l, sine(1_000.0, OUT, n)) < QUIET);
        assert!(worst(&r, sine(3_000.0, OUT, n)) < QUIET);
    }
    let (l, r) = play(buffer(1, rate, left));
    assert_eq!(l, r);
}

/// 已经是 48kHz 立体声的,一个比特都不动,也不多取一帧。
#[test]
fn a_source_already_in_format_passes_untouched() {
    let samples: Vec<_> = sine(997.0, OUT, 200).collect();
    let pulled = Cell::new(0);
    let mut source = normalize(Tampered(
        buffer(2, OUT, samples.clone()),
        |inner: &mut SamplesBuffer| {
            pulled.set(pulled.get() + 1);
            inner.next()
        },
    ));
    assert_eq!(pulled.get(), 0, "还没人要就取了");
    let first = [source.next(), source.next()];
    assert_eq!(pulled.get(), 2, "多取了");
    let mut got: Vec<_> =
        first.into_iter().flatten().collect();
    got.extend(source);
    assert_eq!(got, samples);
}

/// 跳过去之后放出来的,与从头放到那里的是同一段声音。
#[test]
fn after_a_seek_it_sounds_like_playing_through() {
    for rate in RATES {
        let frames = rate as usize / 2;
        let song: Vec<_> = sine(1_000.0, rate, frames)
            .zip(sine(7_777.0, rate, frames))
            .map(|(a, b)| a * 0.4 + b * 0.4)
            .collect();
        let whole: Vec<_> =
            normalize(buffer(1, rate, song.clone()))
                .collect();

        let mut source = normalize(buffer(1, rate, song));
        // 先放一段,让滤波器里有东西、手上有预读
        for _ in 0..4_000 {
            source.next();
        }
        source
            .try_seek(Duration::from_millis(250))
            .unwrap();
        let after: Vec<_> = source.collect();

        let through = &whole[OUT as usize / 4 * 2..];
        assert_eq!(after.len(), through.len(), "{rate}Hz");
        let off = worst(&after, through.iter().copied());
        assert!(off < QUIET, "{rate}Hz 差了 {off}");
    }
}

/// 跳进一段静音,就该是彻底的静音:跳之前的声音一点都不漏过来。
#[test]
fn nothing_from_before_a_seek_leaks_through() {
    let mut song = vec![0.8; 22_050];
    song.resize(44_100, 0.0);
    let mut source = normalize(buffer(1, 44_100, song));
    for _ in 0..4_001 {
        source.next();
    }
    source.try_seek(Duration::from_millis(750)).unwrap();
    assert!(source.all(|sample| sample == 0.0));
}

/// 像解码器那样一段一段换格式:取到新一段的第一个采样,才报新格式。
struct Reel {
    spans: Vec<(u16, u32, Vec<Sample>)>,
    span: usize,
    at: usize,
}

impl Iterator for Reel {
    type Item = Sample;
    fn next(&mut self) -> Option<Sample> {
        if self.at == self.spans[self.span].2.len() {
            if self.span + 1 == self.spans.len() {
                return None;
            }
            self.span += 1;
            self.at = 0;
        }
        self.at += 1;
        Some(self.spans[self.span].2[self.at - 1])
    }
}

impl Source for Reel {
    fn current_span_len(&self) -> Option<usize> {
        Some(self.spans[self.span].2.len())
    }
    fn channels(&self) -> ChannelCount {
        NonZero::new(self.spans[self.span].0).unwrap()
    }
    fn sample_rate(&self) -> SampleRate {
        NonZero::new(self.spans[self.span].1).unwrap()
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

/// 中途换采样率、换声道数,每一段都按自己的格式放,长度也都对。
#[test]
fn a_format_change_midway_plays_each_part_in_its_own_format()
 {
    let part = |channels: u16, rate: u32| {
        let samples =
            sine(1_000.0, rate, rate as usize / 5)
                .flat_map(|s| {
                    std::iter::repeat_n(s, channels.into())
                })
                .collect();
        (channels, rate, samples)
    };
    let (left, right) = play(Reel {
        spans: vec![
            part(1, 44_100),
            part(2, 96_000),
            part(2, OUT),
            part(1, 44_100),
        ],
        span: 0,
        at: 0,
    });
    let each = OUT as usize / 5;
    assert_eq!(left.len(), each * 4);
    assert_eq!(left, right);
    for (index, got) in left.chunks(each).enumerate() {
        let off = worst(got, sine(1_000.0, OUT, each));
        assert!(off < QUIET, "第 {index} 段差了 {off}");
    }
}

/// 解码器碰上一个坏包会报一次「没了」。跳过它接着放,不能把后半首掐掉。
#[test]
fn one_bad_packet_does_not_end_the_song() {
    let mut asked = 0;
    let song = buffer(2, 44_100, vec![0.5; 4_410 * 2]);
    let (left, _) = play(Tampered(
        song,
        |inner: &mut SamplesBuffer| {
            asked += 1;
            if asked == 2_001 { None } else { inner.next() }
        },
    ));
    assert_eq!(left.len(), 4_800);
}

//! 把任意采样率的立体声变成 [`OUTPUT_SAMPLE_RATE`]:rubato 的 FFT 重采样,低通与变率一次做完。
//!
//! 它按块进出、自带延迟。这里把两件事藏掉:开头的延迟丢掉,结尾补零推出尾巴,
//! 于是第 n 帧输出就是输入的第 `n / OUTPUT_SAMPLE_RATE` 秒,总长与输入一样。

use rodio::{Sample, SampleRate};
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler as _};

use super::{Frame, OUTPUT_CHANNELS, OUTPUT_SAMPLE_RATE};

/// 一块至少几帧,按输入输出里采样率低的那一侧算。滤波器与块一样长:1024 帧时 21kHz 以内
/// 都是平的,延迟约 13ms。再短,过渡带就伸进听得见的高频。
const LEAST_BLOCK: u32 = 1024;

const CHANNELS: usize = OUTPUT_CHANNELS as usize;

pub(super) struct Resampler {
    fft: Fft<Sample>,
    rate: SampleRate,
    /// 攒着的输入,交错;满 `block` 帧就变一次。
    input: Vec<Sample>,
    block: usize,
    output: Vec<Sample>,
    /// 开头还有几帧是滤波器的延迟,要丢掉。
    late: usize,
    /// 收到与交出的帧数。
    taken: u64,
    given: u64,
}

impl Resampler {
    pub(super) fn new(rate: SampleRate) -> Self {
        let common = gcd(rate.get(), OUTPUT_SAMPLE_RATE);
        let (from, to) = (
            rate.get() / common,
            OUTPUT_SAMPLE_RATE / common,
        );
        // 延迟是半块,取偶数倍才两侧都是整数帧
        let times = LEAST_BLOCK
            .div_ceil(from.min(to))
            .next_multiple_of(2);
        let block = (from * times) as usize;
        let fft = Fft::new(
            rate.get() as usize,
            OUTPUT_SAMPLE_RATE as usize,
            block,
            CHANNELS,
            FixedSync::Both,
        )
        .expect("采样率与块长都非零");
        Self {
            input: Vec::with_capacity(block * CHANNELS),
            output: vec![
                0.0;
                fft.output_frames_max() * CHANNELS
            ],
            late: fft.output_delay(),
            fft,
            rate,
            block,
            taken: 0,
            given: 0,
        }
    }

    /// 收的是哪个采样率。
    pub(super) fn rate(&self) -> SampleRate {
        self.rate
    }

    /// 收一帧。攒满一块,变好的就追加到 `out`。
    pub(super) fn push(
        &mut self,
        frame: Frame,
        out: &mut Vec<Sample>,
    ) {
        self.input.extend_from_slice(&frame);
        self.taken += 1;
        if self.input.len() == self.block * CHANNELS {
            self.turn(out);
        }
    }

    /// 没有了:把滤波器里剩下的推出来,补足到与输入一样长。
    pub(super) fn finish(mut self, out: &mut Vec<Sample>) {
        let due = (self.taken
            * u64::from(OUTPUT_SAMPLE_RATE))
        .div_ceil(u64::from(self.rate.get()));
        while self.given < due {
            self.input.resize(self.block * CHANNELS, 0.0);
            self.turn(out);
        }
        let extra = (self.given - due) as usize;
        out.truncate(out.len() - extra * CHANNELS);
    }

    /// 从头开始:滤波器里不留先前的声音。跳转之后用。
    pub(super) fn reset(&mut self) {
        self.fft.reset();
        self.input.clear();
        self.late = self.fft.output_delay();
        self.taken = 0;
        self.given = 0;
    }

    /// 变一整块。
    fn turn(&mut self, out: &mut Vec<Sample>) {
        let frames = self.output.len() / CHANNELS;
        let input = InterleavedSlice::new(
            self.input.as_slice(),
            CHANNELS,
            self.block,
        )
        .expect("输入攒满了一块");
        let mut output = InterleavedSlice::new_mut(
            self.output.as_mut_slice(),
            CHANNELS,
            frames,
        )
        .expect("输出按一块开好");
        let (_, made) = self
            .fft
            .process_into_buffer(&input, &mut output, None)
            .expect("两侧缓冲都按块长开好");
        self.input.clear();
        let late = self.late.min(made);
        self.late -= late;
        self.given += (made - late) as u64;
        out.extend_from_slice(
            &self.output[late * CHANNELS..made * CHANNELS],
        );
    }
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

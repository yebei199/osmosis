use std::num::NonZero;
use std::sync::mpsc;

use rodio::buffer::SamplesBuffer;

use super::*;

const RATE: u32 = 48_000;

/// 一段方波,每帧按 `loud(第几帧)` 给出的幅度翻正负:它的均方根就是幅度本身。
fn square(
    channels: u16,
    frames: usize,
    loud: impl Fn(usize) -> Vec<f32>,
) -> SamplesBuffer {
    let samples: Vec<f32> = (0..frames)
        .flat_map(|frame| {
            let sign =
                if frame % 2 == 0 { 1.0 } else { -1.0 };
            loud(frame)
                .into_iter()
                .map(move |loud| loud * sign)
        })
        .collect();
    SamplesBuffer::new(
        NonZero::new(channels).expect("非零"),
        NonZero::new(RATE).expect("非零"),
        samples,
    )
}

fn heard(
    source: SamplesBuffer,
    duration: Duration,
) -> Vec<f32> {
    let levels = levels_of(source, duration, &|| true)
        .expect("有声音就该量得出来");
    assert_eq!(levels.len(), PARTS);
    levels
}

#[track_caller]
fn assert_flat(levels: &[f32], expected: f32) {
    for (part, level) in levels.iter().enumerate() {
        assert!(
            (level - expected).abs() < 1e-3,
            "第 {part} 份是 {level},该是 {expected}"
        );
    }
}

/// 前一半幅度 0.25、后一半 1:最响的那份是 1,轻的那半是 0.25 的 1.5 次方,即 0.125。
#[test]
fn a_quiet_half_reads_much_lower() {
    // 450 块整,正中落在块与块之间
    let frames = 450 * BLOCK_FRAMES;
    let song = || {
        square(1, frames, |frame| {
            vec![if frame < frames / 2 {
                0.25
            } else {
                1.0
            }]
        })
    };
    let levels = heard(song(), Duration::ZERO);
    assert_flat(&levels[..120], 0.125);
    assert_flat(&levels[120..], 1.0);

    // 报的总长是实际的两倍:后一半没有声音,前一半照样对得上时间
    let seconds = 2.0 * frames as f64 / f64::from(RATE);
    let levels =
        heard(song(), Duration::from_secs_f64(seconds));
    assert_flat(&levels[..60], 0.125);
    assert_flat(&levels[60..120], 1.0);
    assert_flat(&levels[120..], 0.0);
}

/// 两个声道一起算:只有左边响的一段,均方根是 √½,1.5 次方是 0.5946。
#[test]
fn both_channels_count() {
    let frames = 480 * BLOCK_FRAMES;
    let levels = heard(
        square(2, frames, |frame| {
            if frame < frames / 2 {
                vec![1.0, 0.0]
            } else {
                vec![1.0, 1.0]
            }
        }),
        Duration::ZERO,
    );
    assert_flat(&levels[..120], 0.594_6);
    assert_flat(&levels[120..], 1.0);
}

/// 再长的歌,手上也不超过那么多块;合并之后各处还在原来的位置上。
#[test]
fn a_long_song_stays_bounded_and_in_place() {
    let mut energy = Energy::default();
    // 约十小时
    let blocks = 1_600_000;
    for block in 0..blocks {
        let loud =
            if block < blocks / 4 { 0.0625 } else { 1.0 };
        energy.push(loud);
        assert!(energy.blocks.len() < MAX_BLOCKS);
    }
    let levels = energy.levels(0.0).expect("有声音");
    assert_flat(&levels[..59], 0.125);
    assert_flat(&levels[61..], 1.0);
}

#[test]
fn silence_is_all_zero() {
    let quiet = square(1, 10_000, |_| vec![0.0]);
    assert_flat(&heard(quiet, Duration::ZERO), 0.0);
}

#[test]
fn nothing_heard_or_given_up_means_no_levels() {
    let nothing = square(1, 0, |_| vec![0.0]);
    assert!(
        levels_of(nothing, Duration::ZERO, &|| true)
            .is_none()
    );
    let song = square(1, 10_000, |_| vec![1.0]);
    assert!(
        levels_of(song, Duration::ZERO, &|| false)
            .is_none()
    );
}

/// 份数变少取平均,跨在边上的按盖住几成算;变多就重复。
#[test]
fn resampling_averages_what_each_part_covers() {
    let close = |levels: Vec<f32>, expected: &[f32]| {
        assert_eq!(levels.len(), expected.len());
        for (level, expected) in levels.iter().zip(expected)
        {
            assert!(
                (level - expected).abs() < 1e-5,
                "{levels:?} 该是 {expected:?}"
            );
        }
    };
    close(resample(&[1.0, 0.0, 0.5, 0.5], 2), &[0.5; 2]);
    close(resample(&[0.0, 1.0], 4), &[0.0, 0.0, 1.0, 1.0]);
    // 三份变两份:第一份盖住整个 0 与半个 0.6,第二份盖住另外半个与整个 0.9
    close(resample(&[0.0, 0.6, 0.9], 2), &[0.2, 0.8]);
}

/// 一个真的 WAV 文件,与播完它的那一路流。
fn whole_song(dir: &Path, name: &str) -> StreamHealth {
    let path = dir.join(name);
    std::fs::write(
        &path,
        crate::loader::tests::wav(44_100),
    )
    .expect("写测试音频");
    let health = StreamHealth::default();
    health.keep_file(path);
    health
}

/// 手上正忙时又排了两首:只量最新那首,中间那首直接丢掉。
#[test]
fn only_the_latest_song_in_line_is_measured() {
    let dir = tempfile::tempdir().expect("临时目录");
    let meter = Meter::default();
    meter.0.bench().working = true;
    let (sender, done) = mpsc::channel();
    for name in ["早", "晚"] {
        let sender = sender.clone();
        assert!(meter.measure(
            &whole_song(dir.path(), name),
            Duration::ZERO,
            move |levels| {
                sender
                    .send((name, levels.len()))
                    .expect("还在等");
            },
        ));
    }
    drop(sender);
    meter.0.work();
    assert_eq!(
        done.iter().collect::<Vec<_>>(),
        [("晚", PARTS)]
    );
    assert!(!meter.0.bench().working);
}

/// 整首没下完不量;解不开的不交结果,台子照样空出来给下一首。
#[test]
fn unfinished_or_broken_songs_yield_nothing() {
    let dir = tempfile::tempdir().expect("临时目录");
    let meter = Meter::default();
    assert!(!meter.measure(
        &StreamHealth::default(),
        Duration::ZERO,
        |_| panic!("还没下完就量了"),
    ));

    let broken = dir.path().join("broken");
    std::fs::write(&broken, b"<html>403</html>")
        .expect("写坏文件");
    let health = StreamHealth::default();
    health.keep_file(broken);
    meter.0.bench().working = true;
    assert!(meter.measure(&health, Duration::ZERO, |_| {
        panic!("解不开还交了结果")
    }));
    meter.0.work();
    assert!(!meter.0.bench().working);
}

/// 后台线程那条路:量完在别的线程上交结果。
#[test]
fn a_song_is_measured_off_this_thread() {
    let dir = tempfile::tempdir().expect("临时目录");
    let (sender, done) = mpsc::channel();
    assert!(Meter::default().measure(
        &whole_song(dir.path(), "song"),
        Duration::ZERO,
        move |levels| {
            let here = std::thread::current().id();
            sender.send((here, levels)).expect("还在等");
        },
    ));
    let (worker, levels) = done
        .recv_timeout(Duration::from_secs(30))
        .expect("该量得出来");
    assert_ne!(worker, std::thread::current().id());
    assert_eq!(levels.len(), PARTS);
}

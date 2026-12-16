use similar_asserts::assert_eq;

use super::fixtures::*;
use super::*;

/// 背后没有解码线程时,`try_seek` 必须报错而不是假装跳了。
///
/// 假装跳了的话进度条会跳走,而声音还在原地 —— 两个说法对不上。
#[test]
fn a_channel_without_a_decoder_cannot_be_seeked() {
    let (_tx, rx) = async_channel::bounded(4);
    let mut source = ChannelSource::new(rx);

    let err = source
        .try_seek(Duration::from_secs(3))
        .expect_err("没有解码器就跳不了");

    assert!(
        matches!(err, SeekError::NotSupported { .. }),
        "该如实说不支持,实际 {err}"
    );
}

/// 跳转期间对外是"正在跳",跳完回到"没事"。界面靠它显示「缓冲中」。
#[test]
fn the_seek_state_reports_while_it_is_fetching() {
    /// 假源取字节要多久。够长到断言跑得完,够短到测试不难受。
    const FETCH: Duration = Duration::from_millis(200);

    let mut source = buffered_with(
        Marker {
            at: 0.0,
            seekable: true,
            delay: FETCH,
        },
        8,
    );
    let state = source.seek_state();
    assert!(!state.is_seeking(), "还没跳,不该说在跳");

    source
        .try_seek(Duration::from_secs(3))
        .expect("能跳的源该收下这次跳转");

    assert!(
        state.is_seeking(),
        "请求送出去之后、字节到位之前,对外就该是「在跳」"
    );
    assert!(pull_until(&mut source, 3.0).is_some());
    assert!(!state.is_seeking(), "跳完了就不该再说在跳");
}

/// 通道里的采样原样播出。
#[test]
fn channel_source_yields_what_was_sent() {
    let (tx, rx) = async_channel::bounded(4);
    for sample in [0.1, -0.2, 0.3] {
        tx.try_send(sample).expect("发不进通道");
    }
    drop(tx);

    let played: Vec<Sample> =
        ChannelSource::new(rx).collect();

    assert_eq!(played, vec![0.1, -0.2, 0.3]);
}

/// **通道暂时空时给静音,不能结束。**
///
/// 返回 `None` 对 rodio 就是"这首放完了",它会把源丢掉 ——
/// 于是一次几十毫秒的网络抖动会让这一首**永久**没声,而连接一切正常。
#[test]
fn channel_source_fills_underrun_with_silence() {
    let (tx, rx) = async_channel::bounded(4);
    tx.try_send(0.5).expect("发不进通道");
    // 发送端还活着,只是暂时没有新数据 —— 正是抖动时的样子。

    let mut source = ChannelSource::new(rx);

    assert_eq!(source.next(), Some(0.5));
    assert_eq!(
        source.next(),
        Some(0.0),
        "欠数据时该给静音而不是结束"
    );
    assert_eq!(source.next(), Some(0.0));
}

#[test]
fn starvation_refills_without_losing_the_tail() {
    use crate::sync::{
        Feed,
        Pulled::{End, Sample, Starved},
    };

    let (tx, rx) = async_channel::bounded(3);
    let mut source = ChannelSource::new(rx);
    assert_eq!(source.pull(), Starved);
    tx.try_send(0.1).expect("起播");
    assert_eq!(source.pull(), Sample(0.1));

    assert_eq!(source.pull(), Starved);
    for sample in [0.2, 0.3] {
        tx.try_send(sample).expect("重填");
        assert_eq!(source.pull(), Starved);
    }
    tx.try_send(0.4).expect("装满");
    for sample in [0.2, 0.3, 0.4] {
        assert_eq!(source.pull(), Sample(sample));
    }

    assert_eq!(source.pull(), Starved);
    tx.try_send(0.5).expect("曲尾");
    assert_eq!(source.pull(), Starved);
    drop(tx);
    assert_eq!(source.pull(), Sample(0.5));
    assert_eq!(source.pull(), End);
}

/// 发送端关闭才是真的结束。
#[test]
fn channel_source_ends_when_channel_closes() {
    let (tx, rx) = async_channel::bounded(4);
    drop(tx);

    let mut source = ChannelSource::new(rx);

    // 关闭时若还欠着静音,先把它补完;补完必须结束。
    let played: Vec<Sample> =
        source.by_ref().take(SILENCE_BURST * 2).collect();
    assert!(
        played.len() < SILENCE_BURST * 2,
        "发送端关闭后不该无限产出静音"
    );
    assert_eq!(source.next(), None);
}

/// 跳完之后新通道的第一个采样必须是左声道(#137 ⑤)。
///
/// rodio 的源跳转时保留当前声道相位:跳之前吐到了右声道,跳完接着吐右声道。解码线程
/// 跳转那一刻已经取走奇数个采样(通道容量 2,再加手上那个没送出去的)的话，新通道就从
/// 右声道开头，而下游按「通道第一个采样是左声道」拼帧 —— 左右对调，一直错到换歌。
#[test]
fn a_seek_starts_the_new_channel_on_the_left_channel() {
    const LEFT: Sample = 0.25;
    const RIGHT: Sample = -0.25;
    let frames = OUTPUT_SAMPLE_RATE as usize * 10;
    let data: Vec<Sample> =
        (0..frames).flat_map(|_| [LEFT, RIGHT]).collect();
    let buffer = rodio::buffer::SamplesBuffer::new(
        ChannelCount::new(OUTPUT_CHANNELS).expect("非零"),
        SampleRate::new(OUTPUT_SAMPLE_RATE).expect("非零"),
        data,
    );
    let mut source = buffered_with(buffer, 2);
    // 让解码线程把通道塞满、手上再攥一个:取走的正好是奇数个
    std::thread::sleep(Duration::from_millis(100));

    source
        .try_seek(Duration::from_secs(5))
        .expect("内存里的源跳得动");

    let first = first_real_sample(&mut source);
    assert_eq!(first, Some(LEFT));
}

/// 同步源在实时的送声线程上调 `Feed::seek`(#192):它不等解码线程的裁决，送出请求就回来。
/// 结论照旧由 `SeekState` 补上;没有解码器这种快失败仍然当场报错。
#[test]
fn seeking_as_a_feed_does_not_wait_for_the_verdict() {
    use crate::sync::Feed;
    let mut source = buffered_with(
        Marker {
            at: 0.0,
            seekable: true,
            delay: Duration::from_millis(200),
        },
        8,
    );

    let started = std::time::Instant::now();
    Feed::seek(&mut source, Duration::from_secs(3))
        .expect("能跳的源该收下这次跳转");
    let waited = started.elapsed();

    assert!(
        waited < SEEK_VERDICT_WINDOW / 2,
        "送声线程上等了 {waited:?}"
    );
    assert!(source.seek_state().is_seeking());
    assert!(pull_until(&mut source, 3.0).is_some());

    let (_tx, rx) = async_channel::bounded(4);
    let err = Feed::seek(
        &mut ChannelSource::new(rx),
        Duration::from_secs(3),
    )
    .expect_err("没有解码器就跳不了");
    assert!(matches!(err, SeekError::NotSupported { .. }));
}

/// 存量只在缓冲第一次装满之后才报(#192):起播预填那一段的低水位不是「满载下供不上」。
#[test]
fn the_level_is_reported_only_once_the_buffer_has_filled() {
    use crate::sync::Feed;
    let (_tx, rx) = async_channel::bounded(4);
    assert_eq!(
        ChannelSource::new(rx).level(),
        None,
        "从没装满过"
    );

    let source = buffered_with(
        rodio::source::SineWave::new(440.0),
        64,
    );
    let deadline =
        std::time::Instant::now() + Duration::from_secs(1);
    let mut level = source.level();
    while level.is_none()
        && std::time::Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(5));
        level = source.level();
    }
    let level = level.expect("缓冲装满之后该报存量");
    assert!(level <= 64, "{level}");
}

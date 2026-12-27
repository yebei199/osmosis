use std::sync::mpsc;

use similar_asserts::assert_eq;

use super::*;
use crate::loudness::PARTS;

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
    let surveyor = Surveyor::default();
    surveyor.0.bench().working = true;
    let (sender, done) = mpsc::channel();
    for name in ["早", "晚"] {
        let sender = sender.clone();
        assert!(surveyor.survey(
            &whole_song(dir.path(), name),
            Duration::ZERO,
            Findings::levels(move |levels| {
                sender
                    .send((name, levels.len()))
                    .expect("还在等");
            }),
        ));
    }
    drop(sender);
    surveyor.0.work();
    assert_eq!(
        done.iter().collect::<Vec<_>>(),
        [("晚", PARTS)]
    );
    assert!(!surveyor.0.bench().working);
}

/// 整首没下完不量;解不开的不交结果,台子照样空出来给下一首。
#[test]
fn unfinished_or_broken_songs_yield_nothing() {
    let dir = tempfile::tempdir().expect("临时目录");
    let surveyor = Surveyor::default();
    assert!(!surveyor.survey(
        &StreamHealth::default(),
        Duration::ZERO,
        Findings::levels(|_| panic!("还没下完就量了")),
    ));

    let broken = dir.path().join("broken");
    std::fs::write(&broken, b"<html>403</html>")
        .expect("写坏文件");
    let health = StreamHealth::default();
    health.keep_file(broken);
    surveyor.0.bench().working = true;
    assert!(surveyor.survey(
        &health,
        Duration::ZERO,
        Findings::levels(|_| panic!("解不开还交了结果")),
    ));
    surveyor.0.work();
    assert!(!surveyor.0.bench().working);
}

/// 后台线程那条路:量完在别的线程上交结果。
#[test]
fn a_song_is_measured_off_this_thread() {
    let dir = tempfile::tempdir().expect("临时目录");
    let (sender, done) = mpsc::channel();
    assert!(Surveyor::default().survey(
        &whole_song(dir.path(), "song"),
        Duration::ZERO,
        Findings::levels(move |levels| {
            let here = std::thread::current().id();
            sender.send((here, levels)).expect("还在等");
        }),
    ));
    let (worker, levels) = done
        .recv_timeout(Duration::from_secs(30))
        .expect("该量得出来");
    assert_ne!(worker, std::thread::current().id());
    assert_eq!(levels.len(), PARTS);
}

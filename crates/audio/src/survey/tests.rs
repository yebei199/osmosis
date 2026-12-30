use std::cell::RefCell;
use std::sync::mpsc;

use similar_asserts::assert_eq;

use super::*;
use crate::loudness::PARTS;
use crate::rhythm::Passage;

/// 一首歌,读出来了不必说一声。
fn song(id: &str) -> Song {
    Song {
        id: id.to_owned(),
        duration: Duration::ZERO,
        saved: None,
        report: Box::new(|_| ()),
    }
}

/// 听到第 `until` 秒的一版。
fn heard(until: f64, whole: bool) -> Heard {
    let bar = Passage {
        start: 0.0,
        end: until,
        level: -9.0,
        beats: std::num::NonZeroU8::new(4),
    };
    Heard {
        rhythm: Arc::new(Rhythm {
            passages: vec![bar],
            loud: -9.0,
        }),
        until,
        whole,
        saved: false,
    }
}

/// 台子上 `id` 的节奏听到第几秒、是不是整首。
fn progress(
    surveyor: &Surveyor,
    id: &str,
) -> Option<(f64, bool)> {
    let heard = surveyor.found(id).rhythm?;
    Some((heard.until, heard.whole))
}

/// 整首已经下完的一路流。
fn whole(length: u64) -> StreamHealth {
    let health = StreamHealth::default();
    health.opened(length);
    health.keep_file("用不着真的在".into());
    health
}

/// 排好的台子,不起线程:活由测试自己干。
fn desk() -> Surveyor {
    let surveyor = Surveyor::default();
    surveyor.0.bench().working = true;
    surveyor
}

/// 把排着的活干完,磁盘上什么都没有。听一首时先记一笔「开始」、交 30 秒的一版,叫一次 `midway`,
/// 还要就交 90 秒的整首,再记一笔「听完」。
fn worked(
    surveyor: &Surveyor,
    midway: impl Fn(&str),
) -> Vec<String> {
    surveyor.0.bench().working = true;
    let diary = RefCell::new(Vec::new());
    surveyor.0.work(&|job, wanted, tell| {
        if matches!(job.step, Step::Recall(_)) {
            return Outcome::Missed;
        }
        let id = &job.song.id;
        diary.borrow_mut().push(format!("{id}开始"));
        tell(Finding::Rhythm(heard(30.0, false)));
        midway(id);
        if wanted() {
            tell(Finding::Rhythm(heard(90.0, true)));
            diary.borrow_mut().push(format!("{id}听完"));
        }
        Outcome::Done
    });
    diary.into_inner()
}

/// 先备着的也得等在放的那首;后来备的顶掉先备的,顶不掉在放的。
#[test]
fn the_playing_song_always_goes_first() {
    let surveyor = desk();
    surveyor.prepare(song("早备"), whole(1));
    surveyor.prepare(song("晚备"), whole(2));
    surveyor.play(song("在放"), whole(3));
    assert_eq!(
        worked(&surveyor, |_| ()),
        ["在放开始", "在放听完", "晚备开始", "晚备听完"]
    );
}

/// 听在放的那首时备下一首:在放的不受影响。
#[test]
fn preparing_does_not_disturb_the_playing_song() {
    let surveyor = desk();
    surveyor.play(song("甲"), whole(1));
    let diary = worked(&surveyor, |id| {
        if id == "甲" {
            surveyor.prepare(song("乙"), whole(2));
        }
    });
    assert_eq!(
        diary,
        ["甲开始", "甲听完", "乙开始", "乙听完"]
    );
}

/// 正听着下一首,在放的那首这时才下完:先放下,听完在放的再从头听它。
#[test]
fn the_playing_song_interrupts_the_next_one() {
    let surveyor = desk();
    let slow = StreamHealth::default();
    surveyor.play(song("甲"), slow.clone());
    surveyor.prepare(song("乙"), whole(2));
    let diary = worked(&surveyor, |id| {
        if id == "乙" {
            slow.keep_file("用不着真的在".into());
        }
    });
    assert_eq!(
        diary,
        ["乙开始", "甲开始", "甲听完", "乙开始", "乙听完"]
    );
}

/// 备着的那首开始放了:听到一半的接着听,听完的不再听,都不从头来。
#[test]
fn a_prepared_song_is_handed_over() {
    let surveyor = desk();
    let next = whole(1);
    surveyor.prepare(song("乙"), next.clone());
    let diary = worked(&surveyor, |_| {
        surveyor.play(song("乙"), next.clone());
    });
    assert_eq!(diary, ["乙开始", "乙听完"]);
    assert_eq!(surveyor.preparing(), None);

    let surveyor = desk();
    surveyor.prepare(song("乙"), next.clone());
    worked(&surveyor, |_| ());
    surveyor.0.bench().working = true;
    surveyor.play(song("乙"), next.clone());
    assert!(worked(&surveyor, |_| ()).is_empty());
    assert_eq!(
        progress(&surveyor, "乙"),
        Some((90.0, true))
    );
}

/// 队列里连着两首同样的歌,在放的还没下完就备上了第二首:只听一遍,先下完的那路就够;
/// 轮到第二首时整首的都在,也不再听。
#[test]
fn the_same_song_twice_is_one_job() {
    let surveyor = desk();
    let slow = StreamHealth::default();
    slow.opened(5);
    surveyor.play(song("甲"), slow.clone());
    surveyor.prepare(song("甲"), whole(5));
    let diary = worked(&surveyor, |_| {
        slow.keep_file("用不着真的在".into());
    });
    assert_eq!(diary, ["甲开始", "甲听完"]);
    assert_eq!(surveyor.preparing().as_deref(), Some("甲"));

    surveyor.0.bench().working = true;
    surveyor.arrive("甲");
    surveyor.play(song("甲"), whole(5));
    assert!(worked(&surveyor, |_| ()).is_empty());
    assert_eq!(
        progress(&surveyor, "甲"),
        Some((90.0, true))
    );
    assert_eq!(surveyor.preparing(), None);
}

/// 从头重听时会再交一遍短的:盖不掉手上长的,也不当新东西说出去。
#[test]
fn a_shorter_version_never_replaces_a_longer_one() {
    let steps = [
        (heard(30.0, false), true),
        (heard(60.0, false), true),
        (heard(30.0, false), false),
        (heard(60.0, false), false),
        (heard(59.0, true), true),
        (heard(90.0, false), false),
        (heard(59.0, true), false),
    ];
    let mut found = Found::default();
    for (version, news) in steps {
        let until = version.until;
        assert_eq!(
            found.take(Finding::Rhythm(version)),
            news,
            "{until}"
        );
    }
    assert_eq!(found.rhythm, Some(heard(59.0, true)));
}

/// 下一首在新歌还没出声时就听好了;新歌出声不碰它,轮到它时整首的都在。
#[test]
fn a_prepared_song_keeps_its_findings_until_its_turn() {
    let surveyor = desk();
    surveyor.play(song("甲"), whole(1));
    worked(&surveyor, |_| ());

    surveyor.arrive("乙");
    surveyor.0.bench().working = true;
    surveyor.prepare(song("丙"), whole(3));
    worked(&surveyor, |_| ());
    surveyor.0.bench().working = true;
    surveyor.play(song("乙"), whole(2));
    worked(&surveyor, |_| ());
    assert_eq!(
        progress(&surveyor, "丙"),
        Some((90.0, true))
    );
    assert_eq!(progress(&surveyor, "甲"), None);

    surveyor.0.bench().working = true;
    surveyor.arrive("丙");
    assert_eq!(
        progress(&surveyor, "丙"),
        Some((90.0, true))
    );
    surveyor.play(song("丙"), whole(3));
    assert!(worked(&surveyor, |_| ()).is_empty());
    assert_eq!(
        progress(&surveyor, "丙"),
        Some((90.0, true))
    );
    assert_eq!(progress(&surveyor, "乙"), None);
}

/// 新歌还在加载、下一首也备上了,这时又切回旧歌:旧歌读出来的还在。
#[test]
fn going_back_before_the_new_song_sounds_loses_nothing() {
    let surveyor = desk();
    surveyor.play(song("甲"), whole(1));
    worked(&surveyor, |_| ());

    surveyor.0.bench().working = true;
    surveyor.arrive("乙");
    surveyor.prepare(song("丙"), whole(3));
    surveyor.arrive("甲");
    surveyor.play(song("甲"), whole(1));
    assert!(worked(&surveyor, |_| ()).is_empty());
    assert_eq!(
        progress(&surveyor, "甲"),
        Some((90.0, true))
    );
}

/// 单曲循环:换了一路流,音频还是那一份就不再听;音频换了要重听。
#[test]
fn a_repeated_song_is_not_heard_twice() {
    let surveyor = desk();
    let play = |length| {
        surveyor.0.bench().working = true;
        surveyor.play(song("甲"), whole(length));
        worked(&surveyor, |_| ()).len()
    };
    assert_eq!([play(1), play(1), play(2)], [2, 0, 2]);
}

/// 队列改了:备着的那首听到一半也放下,之后不再碰。
#[test]
fn a_forgotten_song_is_dropped_midway() {
    let surveyor = desk();
    surveyor.prepare(song("乙"), whole(1));
    let diary = worked(&surveyor, |_| {
        surveyor.forget_next();
    });
    assert_eq!(diary, ["乙开始"]);
    assert!(!surveyor.0.bench().working);
}

/// 一个真的 WAV 文件。
fn recording(dir: &Path) -> std::path::PathBuf {
    let path = dir.join("song");
    std::fs::write(
        &path,
        crate::loader::tests::wav(44_100),
    )
    .expect("写测试音频");
    path
}

/// 直接干一趟,交回结果与读出来的。
fn tried(
    song: Song,
    step: Step,
    wanted: bool,
) -> (Outcome, Vec<Finding>) {
    let job = Job {
        ticket: 1,
        song: Arc::new(song),
        step,
    };
    let findings = RefCell::new(Vec::new());
    let outcome = read(&job, &|| wanted, &|finding| {
        findings.borrow_mut().push(finding);
    });
    (outcome, findings.into_inner())
}

/// 文件在 `path` 的一路流。
fn stream_at(path: std::path::PathBuf) -> StreamHealth {
    let stream = StreamHealth::default();
    stream.opened(9);
    stream.keep_file(path);
    stream
}

const PATIENCE: Duration = Duration::from_secs(30);

/// 没下完就排上,下完时自己醒,在别的线程上读;说一声的时候台子上已经有了。
#[test]
fn a_song_is_measured_once_it_is_whole() {
    let dir = tempfile::tempdir().expect("临时目录");
    let stream = StreamHealth::default();
    let surveyor = Surveyor::default();
    let (sender, news) = mpsc::channel();
    let report = move |finding: &Finding| {
        // 测试已经看够了就没人收了
        let _ = sender.send((
            std::thread::current().id(),
            finding.clone(),
        ));
    };
    surveyor.play(
        Song {
            report: Box::new(report),
            ..song("甲")
        },
        stream.clone(),
    );
    assert!(news.try_recv().is_err(), "还没下完就量了");

    stream.keep_file(recording(dir.path()));
    let (worker, finding) =
        news.recv_timeout(PATIENCE).expect("该量得出来");
    assert_ne!(worker, std::thread::current().id());
    let Finding::Levels(levels) = finding else {
        panic!("响度该先到:{finding:?}");
    };
    assert_eq!(levels.len(), PARTS);
    assert_eq!(surveyor.found("甲").levels, Some(levels));
}

/// 存过的不等下完就交,而且是整首。
#[test]
fn a_saved_song_needs_no_download() {
    let dir = tempfile::tempdir().expect("临时目录");
    let saved = Saved::new(dir.path(), &[1; 32]);
    let whole = Heard {
        saved: true,
        ..heard(2.0, true)
    };
    let reading = Reading {
        levels: vec![1.0],
        rhythm: Rhythm::clone(&whole.rhythm),
    };
    saved.save(77, &reading);
    let recalled = |length| {
        let song = Song {
            saved: Some(saved.clone()),
            ..song("甲")
        };
        tried(song, Step::Recall(length), true)
    };
    assert_eq!(
        recalled(Some(77)),
        (
            Outcome::Done,
            vec![
                Finding::Levels(vec![1.0].into()),
                Finding::Rhythm(whole),
            ]
        )
    );
    for other in [Some(78), None] {
        assert_eq!(
            recalled(other),
            (Outcome::Missed, Vec::new())
        );
    }
}

/// 解不开的、中途不要了的、文件没了的:都不交结果、不存。只有文件没了的还值得再听。
#[test]
fn unreadable_songs_leave_nothing() {
    let dir = tempfile::tempdir().expect("临时目录");
    let shelf = dir.path().join("存档");
    let broken = dir.path().join("broken");
    std::fs::write(&broken, b"<html>403</html>")
        .expect("写坏文件");
    for (path, wanted, expected) in [
        (broken, true, Outcome::Done),
        (recording(dir.path()), false, Outcome::Done),
        (dir.path().join("没了"), true, Outcome::Gone),
    ] {
        let song = Song {
            saved: Some(Saved::new(&shelf, &[1; 32])),
            ..song("甲")
        };
        let step = Step::Listen(stream_at(path));
        assert_eq!(
            tried(song, step, wanted),
            (expected, Vec::new())
        );
        assert!(!shelf.exists());
    }
}

/// 文件没了就先搁着,不反复去试;同一首换一路流来,照样听得出来。
#[test]
fn a_vanished_file_is_read_again_from_another_stream() {
    let dir = tempfile::tempdir().expect("临时目录");
    let surveyor = desk();
    let levels = |stream| {
        surveyor.0.bench().working = true;
        surveyor.play(song("甲"), stream);
        surveyor.0.work(&read);
        surveyor.found("甲").levels.map(|all| all.len())
    };
    let gone = stream_at(dir.path().join("没了"));
    assert_eq!(levels(gone), None);
    let back = stream_at(recording(dir.path()));
    assert_eq!(levels(back), Some(PARTS));
}

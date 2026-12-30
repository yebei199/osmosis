use std::time::{Duration, SystemTime};

use similar_asserts::assert_eq;

use super::*;

const LENGTH: u64 = 12_345;

fn reading() -> Reading {
    Reading {
        levels: vec![0.0, 0.5, 1.0],
        rhythm: Rhythm {
            passages: vec![
                Passage {
                    start: 0.0,
                    end: 1.25,
                    level: -30.5,
                    beats: None,
                },
                Passage {
                    start: 1.25,
                    end: 3.25,
                    level: -9.0,
                    beats: NonZeroU8::new(4),
                },
            ],
            loud: -8.5,
        },
    }
}

fn song(dir: &Path, key: u8) -> Saved {
    Saved::new(dir, &[key; 32])
}

/// 存进去的原样拿得回来;别的歌、换了一份音频的都拿不到。目录里不留半份。
#[test]
fn a_reading_survives_the_disk() {
    let dir = tempfile::tempdir().expect("临时目录");
    let place = dir.path().join("还没建");
    let saved = song(&place, 1);
    assert_eq!(saved.load(LENGTH), None);

    saved.save(LENGTH, &reading());
    assert_eq!(saved.load(LENGTH), Some(reading()));
    assert_eq!(saved.load(LENGTH + 1), None);
    assert_eq!(song(&place, 2).load(LENGTH), None);
    let files = fs::read_dir(&place).expect("列目录");
    assert_eq!(files.count(), 1);
}

/// 坏在哪个字节、断在哪里都认得出来;重存之后又好了。
#[test]
fn a_damaged_file_counts_as_none() {
    let good = encode(LENGTH, &reading());
    for at in 0..good.len() {
        let mut bad = good.clone();
        bad[at] ^= 1;
        assert_eq!(decode(&bad, LENGTH), None, "{at}");
        assert_eq!(decode(&good[..at], LENGTH), None);
    }

    let dir = tempfile::tempdir().expect("临时目录");
    let saved = song(dir.path(), 1);
    fs::write(&saved.0, &good[..20]).expect("写半份");
    assert_eq!(saved.load(LENGTH), None);
    saved.save(LENGTH, &reading());
    assert_eq!(saved.load(LENGTH), Some(reading()));
}

/// 校验和是对的,只是算法或模型换过:照样不用。
#[test]
fn another_version_counts_as_none() {
    let sealed = |mut bytes: Vec<u8>| {
        bytes.truncate(bytes.len() - 8);
        let sum = checksum(&bytes);
        bytes.extend(sum.to_le_bytes());
        bytes
    };
    let good = encode(LENGTH, &reading());
    assert_eq!(
        decode(&sealed(good.clone()), LENGTH),
        Some(reading())
    );
    // 抬头里依次是:8 字节的记号、4 字节的算法版本、模型的哈希
    for at in [8, 12] {
        let mut other = good.clone();
        other[at] ^= 1;
        assert_eq!(decode(&sealed(other), LENGTH), None);
    }
}

/// 份数与总大小都压得住,先走的是最久没用的;别的文件不动,上次的半份顺手清掉。
#[test]
fn the_directory_stays_within_its_budget() {
    let dir = tempfile::tempdir().expect("临时目录");
    let other = dir.path().join("别的文件");
    fs::write(&other, b"x").expect("写别的文件");
    let abandoned = dir.path().join("abc.part");
    fs::write(&abandoned, b"x").expect("写半份");

    let kept = |budget: Budget| -> Vec<u8> {
        for key in 1..=4 {
            let saved = song(dir.path(), key);
            saved.write(&[key; 100], budget).expect("写");
            let age =
                Duration::from_secs(100 - u64::from(key));
            File::open(&saved.0)
                .and_then(|file| {
                    file.set_modified(
                        SystemTime::now() - age,
                    )
                })
                .expect("排先后");
        }
        (1..=4)
            .filter(|&key| song(dir.path(), key).0.exists())
            .collect()
    };
    let few = Budget {
        bytes: 10_000,
        files: 2,
    };
    assert_eq!(kept(few), [3, 4]);
    let small = Budget {
        bytes: 350,
        files: 100,
    };
    assert_eq!(kept(small), [2, 3, 4]);
    assert!(other.exists());
    assert!(!abandoned.exists());
}

/// 大得不像话的不存。
#[test]
fn an_oversized_reading_is_not_kept() {
    let dir = tempfile::tempdir().expect("临时目录");
    let saved = song(dir.path(), 1);
    let huge = vec![0; LARGEST as usize + 1];
    saved.write(&huge, BUDGET).expect("不算出错");
    assert!(!saved.0.exists());
}

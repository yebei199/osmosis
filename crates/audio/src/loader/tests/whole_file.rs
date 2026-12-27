//! 整首下完之后,拿得到那个完整的文件:量响度靠它(docs/adr/0050)。

use std::time::{Duration, Instant};

use similar_asserts::assert_eq;

use super::super::*;
use super::timing::keep_alive_server;
use super::wav;

/// 等到整首下完,交回那个文件里的内容与它在哪。
fn wait_for_file(
    health: &StreamHealth,
) -> (std::path::PathBuf, Vec<u8>) {
    let give_up = Instant::now() + Duration::from_secs(20);
    while health.whole_file().is_none() {
        assert!(Instant::now() < give_up, "等不到完整文件");
        std::thread::sleep(Duration::from_millis(5));
    }
    let path = health.whole_file().expect("刚见过");
    let bytes = std::fs::read(path).expect("文件该在");
    (path.to_owned(), bytes)
}

fn block_on<T>(work: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("起不了 runtime")
        .block_on(work)
}

/// 没有缓存(试听、没登录):播放用的临时文件就是它,放着的时候一直在。
#[test]
fn an_uncached_song_is_whole_while_it_plays() {
    let song = wav(200_000);
    let (url, _) = keep_alive_server(song.clone());
    let (playing, health) = block_on(load_track(
        &url,
        None,
        StreamHealth::default(),
    ))
    .expect("该开得了流");
    let (_, bytes) = wait_for_file(&health);
    assert_eq!(bytes.len(), song.len());
    assert!(bytes == song);
    drop(playing);
}

/// 留进缓存的:给的是缓存里那份。再放一次从缓存开,当场就有。
#[test]
fn a_cached_song_points_at_the_cache() {
    let dir = tempfile::tempdir().expect("缓存目录");
    let entry = CacheEntry::new(dir.path(), &[7; 32]);
    let song = wav(200_000);
    let (url, _) = keep_alive_server(song.clone());
    let (playing, health) = block_on(load_track(
        &url,
        Some(entry.clone()),
        StreamHealth::default(),
    ))
    .expect("该开得了流");
    let (path, bytes) = wait_for_file(&health);
    assert!(path.extension().is_some_and(|e| e == "audio"));
    assert!(bytes == song);
    drop(playing);

    let again = StreamHealth::default();
    assert!(block_on(entry.open(&again)).is_some());
    assert_eq!(again.whole_file(), Some(path.as_path()));
}

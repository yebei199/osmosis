//! 完整曲目在同一文件系统内用硬链接留存。播放临时文件由 stream-download
//! 管理，切歌取消、跳转留下的空洞和未通过解码探测的响应都不进缓存。

use std::fs::{self, File};
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use stream_download::storage::temp::TempStorageProvider;
use tempfile::NamedTempFile;

use super::{
    Loaded, Source, StreamHealth, decode, runtime,
};

const CAPACITY: u64 = 256 << 20;
const MAX_TRACKS: usize = 256;

/// A complete track in the bounded on-disk cache.
#[derive(Clone)]
pub struct CacheEntry(PathBuf);

impl CacheEntry {
    /// Use a digest scoped to session, platform and track. Never persist raw tokens.
    pub fn new(dir: &Path, key: &[u8; 32]) -> Self {
        use std::fmt::Write;
        let mut name = String::new();
        for byte in key {
            write!(name, "{byte:02x}").expect("写字符串");
        }
        Self(dir.join(name).with_extension("audio"))
    }

    /// Decode a cache hit off the UI thread. `health` learns where the file is.
    pub async fn open(
        &self,
        health: &StreamHealth,
    ) -> Option<Loaded> {
        let path = self.0.clone();
        let hit = runtime()
            .spawn_blocking(move || {
                let file = match File::open(&path) {
                    Ok(file) => file,
                    Err(error) => {
                        if error.kind()
                            != io::ErrorKind::NotFound
                        {
                            log::warn!(
                                "无法打开歌曲缓存: {error}"
                            );
                        }
                        return None;
                    }
                };
                let len = file.metadata().ok()?.len();
                if let Err(error) = file.set_modified(
                    std::time::SystemTime::now(),
                ) {
                    log::warn!(
                        "更新缓存访问时间失败: {error}"
                    );
                }
                let input: Box<dyn Source> =
                    Box::new(BufReader::new(file));
                match decode(input, Some(len)) {
                    Ok(decoder) => Some(decoder),
                    Err(error) => {
                        log::warn!("歌曲缓存损坏: {error}");
                        if let Err(error) =
                            fs::remove_file(path)
                        {
                            log::warn!(
                                "清除损坏缓存失败: {error}"
                            );
                        }
                        None
                    }
                }
            })
            .await
            .unwrap_or_else(|error| {
                log::warn!("读取歌曲缓存失败: {error}");
                None
            });
        if hit.is_some() {
            health.keep_file(self.0.clone());
        }
        hit
    }

    fn dir(&self) -> &Path {
        self.0.parent().expect("缓存目录")
    }

    // 两个进程也可能共享目录。临时文件持锁到读端释放，进程异常退出会
    // 自动解锁。下次下载清走遗留文件，不依赖时间戳猜它还在不在用。
    fn temporary(&self) -> io::Result<NamedTempFile> {
        fs::create_dir_all(self.dir())?;
        let _guard = self.lock_directory()?;
        for item in fs::read_dir(self.dir())? {
            let item = item?;
            if item
                .path()
                .extension()
                .is_none_or(|ext| ext != "part")
                || !item.file_type()?.is_file()
            {
                continue;
            }
            let file = File::open(item.path())?;
            match file.try_lock() {
                Ok(()) => fs::remove_file(item.path())?,
                Err(std::fs::TryLockError::WouldBlock) => {}
                Err(std::fs::TryLockError::Error(
                    error,
                )) => return Err(error),
            }
        }
        let file = tempfile::Builder::new()
            .suffix(".part")
            .tempfile_in(self.dir())?;
        file.as_file().lock()?;
        Ok(file)
    }

    fn lock_directory(&self) -> io::Result<File> {
        let lock = File::open(self.dir())?;
        lock.lock()?;
        Ok(lock)
    }

    fn publish(
        &self,
        temp: &Path,
        len: u64,
    ) -> io::Result<()> {
        if len == 0
            || len > CAPACITY
            || temp.metadata()?.len() != len
        {
            return Ok(());
        }
        // 预取、播放和其他进程共用同一份空间预算。
        let _guard = self.lock_directory()?;
        if self.0.try_exists()? {
            return Ok(());
        }
        let mut entries = Vec::new();
        let mut bytes = len;
        for entry in fs::read_dir(self.dir())? {
            let entry = entry?;
            if entry
                .path()
                .extension()
                .is_some_and(|ext| ext == "audio")
                && entry.file_type()?.is_file()
            {
                let meta = entry.metadata()?;
                bytes += meta.len();
                entries.push((
                    meta.modified()?,
                    meta.len(),
                    entry.path(),
                ));
            }
        }
        entries.sort_unstable();
        let mut count = entries.len() + 1;
        for (_, size, path) in entries {
            if bytes <= CAPACITY && count <= MAX_TRACKS {
                break;
            }
            fs::remove_file(path)?;
            bytes -= size;
            count -= 1;
        }
        fs::hard_link(temp, &self.0)
    }
}

#[derive(Default)]
pub(super) struct Recording {
    entry: Option<CacheEntry>,
    temp: Arc<OnceLock<PathBuf>>,
}

impl Recording {
    pub(super) fn new(entry: Option<CacheEntry>) -> Self {
        Self {
            entry,
            ..Default::default()
        }
    }

    pub(super) fn storage(&self) -> TempStorageProvider {
        let entry = self.entry.clone();
        let path = self.temp.clone();
        TempStorageProvider::with_tempfile_builder(
            move || {
                let cached = entry.as_ref().and_then(|entry| {
                    entry
                        .temporary()
                        .inspect_err(|error| {
                            log::warn!(
                                "歌曲缓存不可写，使用临时目录: {error}"
                            );
                        })
                        .ok()
                });
                let file = match cached {
                    Some(file) => file,
                    None => NamedTempFile::new()?,
                };
                path.get_or_init(|| file.path().to_owned());
                Ok(file)
            },
        )
    }

    /// 整首下完了:能留就留进缓存。交回整首所在的文件,没留成的是播放用的临时文件。
    pub(super) fn finish(
        self,
        len: u64,
    ) -> Option<PathBuf> {
        let temp = self.temp.get()?.clone();
        let Some(entry) = self
            .entry
            .filter(|entry| temp.starts_with(entry.dir()))
        else {
            return Some(temp);
        };
        match entry.publish(&temp, len) {
            Ok(()) if entry.0.exists() => {
                return Some(entry.0);
            }
            Err(error)
                if error.kind()
                    != io::ErrorKind::NotFound =>
            {
                log::warn!("保留歌曲缓存失败: {error}");
            }
            _ => {}
        }
        Some(temp)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CAPACITY, CacheEntry, File, MAX_TRACKS,
        NamedTempFile,
    };

    #[test]
    fn cleanup_keeps_active_downloads()
    -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let entry = CacheEntry::new(dir.path(), &[0; 32]);
        let stale = dir.path().join("stale.part");
        File::create(&stale)?;
        let active = entry.temporary()?;
        let _next = entry.temporary()?;
        assert!(!stale.exists());
        assert!(active.path().exists());
        Ok(())
    }

    #[test]
    fn small_files_also_obey_the_entry_limit()
    -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        for i in 0..MAX_TRACKS {
            File::create(
                dir.path().join(format!("{i}.audio")),
            )?;
        }
        let file = NamedTempFile::new_in(dir.path())?;
        file.as_file().set_len(1)?;
        let entry = CacheEntry::new(dir.path(), &[0; 32]);
        entry.publish(file.path(), 1)?;
        drop(file);
        assert!(entry.0.exists());
        similar_asserts::assert_eq!(
            std::fs::read_dir(dir.path())?.count(),
            MAX_TRACKS
        );
        Ok(())
    }

    #[test]
    fn only_complete_files_fit_and_oldest_is_evicted() {
        let dir =
            tempfile::tempdir().expect("独立缓存目录");
        let save = |key: u8, size, expected| {
            let entry =
                CacheEntry::new(dir.path(), &[key; 32]);
            let file = NamedTempFile::new_in(dir.path())
                .expect("创建下载文件");
            file.as_file()
                .set_len(size)
                .expect("设置测试文件长度");
            entry
                .publish(file.path(), expected)
                .expect("发布缓存");
            entry.0
        };
        assert!(!save(0, 8, 9).exists());
        assert!(
            !save(1, CAPACITY + 1, CAPACITY + 1).exists()
        );
        let old = save(2, 1, 1);
        File::open(&old)
            .expect("打开旧缓存")
            .set_modified(std::time::UNIX_EPOCH)
            .expect("设置旧缓存时间");
        let recent = save(3, 1, 1);
        assert!(
            save(4, CAPACITY - 1, CAPACITY - 1).exists()
        );
        assert!(!old.exists());
        assert!(recent.exists());
    }
}

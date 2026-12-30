//! 有上限的缓存目录:留几份、一共多大、先删哪个。歌曲缓存与节奏存档守同一条规矩,各用各的目录。

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

/// 一个目录里最多放多少。
#[derive(Clone, Copy, Debug)]
pub(crate) struct Budget {
    pub(crate) bytes: u64,
    pub(crate) files: usize,
}

/// `key` 那一份在目录里叫什么。
pub(crate) fn named(
    dir: &Path,
    key: &[u8; 32],
    extension: &str,
) -> PathBuf {
    use std::fmt::Write;
    let mut name = String::new();
    for byte in key {
        write!(name, "{byte:02x}").expect("写字符串");
    }
    dir.join(name).with_extension(extension)
}

/// 独占这个目录,等到为止。两个进程也可能共用它。交回的文件放掉就解锁。
pub(crate) fn lock(dir: &Path) -> io::Result<File> {
    let lock = File::open(dir)?;
    lock.lock()?;
    Ok(lock)
}

/// 要往 `target` 放 `incoming` 字节:从最久没用的删起,直到放得下。只管同一个目录里扩展名
/// 相同的,别的不数也不删;`target` 上原来那份会被盖掉,不算。要先拿着 [`lock`]。
pub(crate) fn make_room(
    target: &Path,
    incoming: u64,
    budget: Budget,
) -> io::Result<()> {
    let dir = target.parent().expect("缓存目录");
    let mut entries = Vec::new();
    let mut bytes = incoming;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension() == target.extension()
            && path != target
            && entry.file_type()?.is_file()
        {
            let meta = entry.metadata()?;
            bytes += meta.len();
            entries.push((
                meta.modified()?,
                meta.len(),
                path,
            ));
        }
    }
    entries.sort_unstable();
    let mut count = entries.len() + 1;
    for (_, size, path) in entries {
        if bytes <= budget.bytes && count <= budget.files {
            break;
        }
        fs::remove_file(path)?;
        bytes -= size;
        count -= 1;
    }
    Ok(())
}

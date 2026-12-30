//! 听好的一首存进磁盘,重播时不必再听。一首一份,抬头记着是从哪份音频、用哪个模型、按哪版算法听的,
//! 对不上或读坏了都当作没有:重听之后原地盖掉。

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::num::NonZeroU8;
use std::path::{Path, PathBuf};

use super::{Passage, Rhythm};
use crate::disk::{self, Budget};

const MAGIC: [u8; 8] = *b"osm-beat";

/// 从解码之后到交出来的任何一步(梅尔谱、挑拍点、修小节、量响度)改得答案不一样了,就加一。
const ALGORITHM: u32 = 1;

/// 模型是哪一个:构建时核对过的那行哈希。
const MODEL: &str = include_str!("../../beat-model.sha256");

const EXTENSION: &str = "rhythm";
/// 写到一半的。改了名才算数。
const PARTIAL: &str = ".part";

/// 一首约 4 KB。红心近千首,留两倍有余。
const BUDGET: Budget = Budget {
    bytes: 8 << 20,
    files: 2_048,
};

/// 一份最大多少字节。15 分钟、半秒一小节的歌约 40 KB,再大的不是我们写的。
const LARGEST: u64 = 64 << 10;

/// 通读一首歌得到的全部:播放条的响度与节奏。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Reading {
    pub(crate) levels: Vec<f32>,
    pub(crate) rhythm: Rhythm,
}

/// 一首歌的存档在哪。
#[derive(Clone, Debug)]
pub struct Saved(PathBuf);

impl Saved {
    /// `key` 是这首歌的标识的摘要。
    pub fn new(dir: &Path, key: &[u8; 32]) -> Self {
        Self(disk::named(dir, key, EXTENSION))
    }

    /// 从 `length` 字节的那份音频听出来的。没有、坏了、版本不对都是 `None`。
    pub(crate) fn load(
        &self,
        length: u64,
    ) -> Option<Reading> {
        let file = File::open(&self.0)
            .inspect_err(|error| {
                if error.kind() != io::ErrorKind::NotFound {
                    log::warn!("打不开节奏存档: {error}");
                }
            })
            .ok()?;
        let mut bytes = Vec::new();
        (&file)
            .take(LARGEST)
            .read_to_end(&mut bytes)
            .ok()?;
        let reading = decode(&bytes, length);
        if reading.is_none() {
            log::info!("节奏存档坏了或版本不对,重听");
        } else if let Err(error) =
            file.set_modified(std::time::SystemTime::now())
        {
            log::warn!(
                "更新节奏存档的访问时间失败: {error}"
            );
        }
        reading
    }

    /// 存不进去只是下次重听,记进日志就算了。
    pub(crate) fn save(
        &self,
        length: u64,
        reading: &Reading,
    ) {
        let bytes = encode(length, reading);
        if let Err(error) = self.write(&bytes, BUDGET) {
            log::warn!("存不进节奏存档: {error}");
        }
    }

    /// 先写旁边再改名,断在哪一步都不会留下半份。
    fn write(
        &self,
        bytes: &[u8],
        budget: Budget,
    ) -> io::Result<()> {
        let size = bytes.len() as u64;
        if size > LARGEST {
            return Ok(());
        }
        let dir = self.0.parent().expect("存档目录");
        fs::create_dir_all(dir)?;
        let _guard = disk::lock(dir)?;
        clear_abandoned(dir)?;
        disk::make_room(&self.0, size, budget)?;
        let mut temp = tempfile::Builder::new()
            .suffix(PARTIAL)
            .tempfile_in(dir)?;
        temp.write_all(bytes)?;
        temp.persist(&self.0)?;
        Ok(())
    }
}

/// 写的人都拿着目录锁,所以这时还在的半份都是上次没写完就退出留下的。
fn clear_abandoned(dir: &Path) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry
            .file_name()
            .as_encoded_bytes()
            .ends_with(PARTIAL.as_bytes())
        {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

/// 抬头:哪种文件、哪版算法、哪个模型、哪份音频。
fn stamp(length: u64) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.extend(ALGORITHM.to_le_bytes());
    out.extend(MODEL.as_bytes());
    out.extend(length.to_le_bytes());
    out
}

/// 抬头、内容、校验和,数都是小端。
fn encode(length: u64, reading: &Reading) -> Vec<u8> {
    let Reading {
        levels,
        rhythm: Rhythm { passages, loud },
    } = reading;
    let mut out = stamp(length);
    out.extend(loud.to_le_bytes());
    out.extend((levels.len() as u32).to_le_bytes());
    for level in levels {
        out.extend(level.to_le_bytes());
    }
    out.extend((passages.len() as u32).to_le_bytes());
    for passage in passages {
        out.extend(passage.start.to_le_bytes());
        out.extend(passage.end.to_le_bytes());
        out.extend(passage.level.to_le_bytes());
        out.push(passage.beats.map_or(0, NonZeroU8::get));
    }
    out.extend(checksum(&out).to_le_bytes());
    out
}

/// [`encode`] 反过来。差一个字节都是 `None`。
fn decode(bytes: &[u8], length: u64) -> Option<Reading> {
    let (body, sum) = bytes.split_last_chunk()?;
    if u64::from_le_bytes(*sum) != checksum(body) {
        return None;
    }
    let mut rest =
        body.strip_prefix(stamp(length).as_slice())?;
    let rest = &mut rest;
    let loud = f32::from_le_bytes(take(rest)?);
    let count = u32::from_le_bytes(take(rest)?);
    let levels = (0..count)
        .map(|_| take(rest).map(f32::from_le_bytes))
        .collect::<Option<_>>()?;
    let count = u32::from_le_bytes(take(rest)?);
    let passages = (0..count)
        .map(|_| passage(rest))
        .collect::<Option<_>>()?;
    rest.is_empty().then_some(Reading {
        levels,
        rhythm: Rhythm { passages, loud },
    })
}

fn passage(rest: &mut &[u8]) -> Option<Passage> {
    Some(Passage {
        start: f64::from_le_bytes(take(rest)?),
        end: f64::from_le_bytes(take(rest)?),
        level: f32::from_le_bytes(take(rest)?),
        beats: NonZeroU8::new(u8::from_le_bytes(take(
            rest,
        )?)),
    })
}

/// 取走开头 `N` 个字节。
fn take<const N: usize>(
    rest: &mut &[u8],
) -> Option<[u8; N]> {
    let (head, tail) = rest.split_first_chunk()?;
    *rest = tail;
    Some(*head)
}

/// FNV-1a。只为认出坏掉的文件,不防人改。
fn checksum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |sum, byte| {
        (sum ^ u64::from(*byte))
            .wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests;

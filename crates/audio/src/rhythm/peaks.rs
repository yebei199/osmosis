//! 从模型的逐帧几率里挑出拍点与首拍,与它原配的最简后处理一致。

use super::mel::FPS;
use super::model::Logits;

/// 前后各几帧(70 毫秒)之内只认最高的那一帧。
const REACH: usize = 3;

/// 听到的拍点与首拍,秒,各自从早到晚。每个首拍都同时是一个拍点。
#[derive(Debug, Default, PartialEq)]
pub(super) struct Heard {
    pub(super) beats: Vec<f64>,
    pub(super) downs: Vec<f64>,
}

pub(super) fn pick(logits: &[Logits]) -> Heard {
    let beats = peaks(logits, 0);
    let mut downs = peaks(logits, 1);
    for down in &mut downs {
        *down = nearest(&beats, *down).unwrap_or(*down);
    }
    // 两个首拍可能挪到同一个拍点上
    downs.dedup();
    Heard { beats, downs }
}

fn peaks(logits: &[Logits], which: usize) -> Vec<f64> {
    let top = |at: usize| {
        let from = at.saturating_sub(REACH);
        let to = (at + REACH + 1).min(logits.len());
        logits[from..to]
            .iter()
            .map(|frame| frame[which])
            .fold(f32::MIN, f32::max)
    };
    let tops = (0..logits.len()).filter(|&at| {
        let value = logits[at][which];
        value > 0.0 && value >= top(at)
    });
    merged(tops)
        .into_iter()
        .map(|frame| frame / FPS as f64)
        .collect()
}

/// 一样高、又紧挨着的几帧合成一个,取它们的平均。
fn merged(frames: impl Iterator<Item = usize>) -> Vec<f64> {
    let mut out: Vec<f64> = Vec::new();
    let mut count = 0.0;
    for frame in frames.map(|frame| frame as f64) {
        match out.last_mut() {
            Some(last) if frame - *last <= 1.0 => {
                count += 1.0;
                *last += (frame - *last) / count;
            }
            _ => {
                out.push(frame);
                count = 1.0;
            }
        }
    }
    out
}

fn nearest(beats: &[f64], at: f64) -> Option<f64> {
    beats.iter().copied().min_by(|a, b| {
        (a - at).abs().total_cmp(&(b - at).abs())
    })
}

#[cfg(test)]
mod tests;

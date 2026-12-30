//! 跑听拍子的模型:梅尔谱进,每帧「是拍点」「是首拍」两个对数几率出。
//! 来历、怎么导出、有多大见本 crate 的 README。

use std::sync::Arc;

use tract_onnx::prelude::{
    Framework, InferenceModelExt, IntoRunnable, Tensor,
    TractResult, TypedRunnableModel, TypedSimpleState,
    tvec,
};
use tract_onnx::tract_core::internal::format_err;
use tract_onnx::tract_core::plan::eval;

use super::mel::{BANDS, Frame};

/// 模型一次听几帧,是训练时的长度,写死在权重文件里。
const CHUNK: usize = 1500;
/// 一段两头各有几帧不可信(训练时没管过边上),相邻两段因此要叠上一截。
const BORDER: usize = 6;
const STEP: usize = CHUNK - 2 * BORDER;

/// 每帧的对数几率:[是拍点, 是首拍]。大于 0 就是过半。
pub(super) type Logits = [f32; 2];

/// 权重从哪来,只有这一处知道。编译时没给就没有节奏(见 build.rs)。
pub(super) fn weights() -> Option<&'static [u8]> {
    #[cfg(beat_model)]
    return Some(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/beat-model.onnx"
    )));
    #[cfg(not(beat_model))]
    None
}

/// 一段一段地听完整首,每多听一段就把到此为止的交给 `each`,末一段只在返回值里。跑不了记进日志;中途不要了安静地放下。两种都交回 `None`。
pub(super) fn infer(
    weights: &[u8],
    mel: &[Frame],
    wanted: &dyn Fn() -> bool,
    each: &mut dyn FnMut(&[Logits]),
) -> Option<Vec<Logits>> {
    let heard = run(weights, mel, wanted, each)
        .inspect_err(|error| {
            if wanted() {
                log::warn!("听拍子的模型跑不了: {error:#}");
            }
        })
        .ok();
    give_back();
    heard
}

/// 把放掉的内存还给系统。glibc 自己不还,听完一首会一直多占一百多 MB。
fn give_back() {
    #[cfg(target_env = "gnu")]
    // SAFETY: 没有前提,只整理分配器手上空着的内存。
    unsafe {
        libc::malloc_trim(0);
    }
}

fn run(
    weights: &[u8],
    mel: &[Frame],
    wanted: &dyn Fn() -> bool,
    each: &mut dyn FnMut(&[Logits]),
) -> TractResult<Vec<Logits>> {
    let plan = tract_onnx::onnx()
        .model_for_read(&mut &*weights)?
        .into_optimized()?
        .into_runnable()?;
    hear(&plan, mel, wanted, each)
}

/// 切成一段段叠着的听,再接成整首。
fn hear(
    plan: &Arc<TypedRunnableModel>,
    mel: &[Frame],
    wanted: &dyn Fn() -> bool,
    each: &mut dyn FnMut(&[Logits]),
) -> TractResult<Vec<Logits>> {
    let mut heard = Vec::with_capacity(mel.len());
    for start in starts(mel.len()) {
        // 每段换一个新的:它留着上一段的中间结果,接着用的话峰值要多出近一百 MB
        give_back();
        let mut state = plan.spawn()?;
        let chunk =
            listen(&mut state, &cut(mel, start), wanted)?;
        // 叠着的地方听前一段的:从已有的末尾接着写
        let from =
            (heard.len() as isize - start).unsigned_abs();
        heard.extend_from_slice(
            &chunk[from..CHUNK - BORDER],
        );
        if heard.len() < mel.len() {
            each(&heard);
        }
    }
    heard.truncate(mel.len());
    Ok(heard)
}

/// 每一段从第几帧起,可以是负的(歌开头之前)。最后一段往回挪,正好收在歌的结尾。
fn starts(frames: usize) -> Vec<isize> {
    let mut starts: Vec<isize> = (0..frames)
        .step_by(STEP)
        .map(|start| start as isize - BORDER as isize)
        .collect();
    if frames > STEP
        && let Some(last) = starts.last_mut()
    {
        *last = frames as isize - (CHUNK - BORDER) as isize;
    }
    starts
}

/// 取一段,歌的开头之前与结尾之后都是静音。
fn cut(mel: &[Frame], start: isize) -> Vec<f32> {
    let mut chunk = vec![0.0; CHUNK * BANDS];
    let lead = start.min(0).unsigned_abs();
    let from = start.max(0).unsigned_abs();
    let to = mel.len().min(from + CHUNK - lead);
    let inside = mel[from..to].as_flattened();
    chunk[lead * BANDS..][..inside.len()]
        .copy_from_slice(inside);
    chunk
}

/// 听一段。一段要一秒上下,所以逐个算子问一遍还要不要。
fn listen(
    state: &mut TypedSimpleState,
    chunk: &[f32],
    wanted: &dyn Fn() -> bool,
) -> TractResult<Vec<Logits>> {
    let input = Tensor::from_shape(&[CHUNK, BANDS], chunk)?;
    let output = state.run_plan_with_eval(
        tvec!(input.into()),
        |context, memory, node, inputs| {
            if wanted() {
                eval(context, memory, node, inputs)
            } else {
                Err(format_err!("不要了"))
            }
        },
    )?;
    let view = output[0].try_as_plain_ram()?;
    let (pairs, _) = view.as_slice::<f32>()?.as_chunks();
    Ok(pairs.to_vec())
}

#[cfg(test)]
mod tests;

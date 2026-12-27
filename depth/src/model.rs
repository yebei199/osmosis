//! 跑模型。这里没有自己的规则,单测也够不着它:要一份 99 MB 的权重。

use std::path::Path;

use tract_linalg::multithread::{
    Executor, set_default_executor,
};
use tract_onnx::prelude::{
    Arc, DatumExt, Framework, InferenceModelExt,
    IntoRunnable, Tensor, TractResult, TypedRunnableModel,
    tvec,
};

use crate::picture::SIDE;

/// 用几条线程。多一条快三分之一,再多就要和同一台机器上别的服务抢 CPU。
const THREADS: usize = 2;

const SHAPE: [usize; 4] =
    [1, 3, SIDE as usize, SIDE as usize];

/// 每个像素多近,越大越近,单位由模型随意定。
pub fn infer(
    model: &Path,
    input: &[f32],
) -> TractResult<Vec<f32>> {
    set_default_executor(Executor::multithread(THREADS));
    let model = load(model)?;
    let input = Tensor::from_shape(&SHAPE, input)?;
    let output = model.run(tvec!(input.into()))?;
    to_vec(&output[0])
}

fn load(
    path: &Path,
) -> TractResult<Arc<TypedRunnableModel>> {
    // 文件里自带的中间形状与定死的 518 输入对不上,不忽略就载不进来。
    tract_onnx::onnx()
        .with_ignore_value_info(true)
        .model_for_path(path)?
        .with_input_fact(0, f32::fact(SHAPE).into())?
        .into_optimized()?
        .into_runnable()
}

fn to_vec(tensor: &Tensor) -> TractResult<Vec<f32>> {
    let view = tensor.try_as_plain_ram()?;
    Ok(view.as_slice::<f32>()?.to_vec())
}

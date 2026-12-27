//! `osmosis-depth <模型.onnx>`:stdin 进一张图,stdout 出它的远近图(8 位灰度 PNG,255 最近)。
//!
//! 算一张就退,模型占的内存随进程一起还回去。时限与内存上限由起它的一方设
//! (`server/src/routes/covers/engine.rs`),这里不自己设。

mod model;
mod picture;
mod relief;

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

/// 图不对:解不开,或太大。sysexits 的 EX_DATAERR,服务端认这个数。
const UNFIT_PICTURE: u8 = 65;

/// 自己出错:没给模型、模型坏了、写不出去。sysexits 的 EX_SOFTWARE。
const OWN_FAULT: u8 = 70;

struct Failure {
    code: u8,
    why: String,
}

/// 把一个错误归到 `code` 那一类。
fn blame<E: std::fmt::Display>(
    code: u8,
) -> impl Fn(E) -> Failure {
    move |error| Failure {
        code,
        why: format!("{error:#}"),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure { code, why }) => {
            eprintln!("{why}");
            ExitCode::from(code)
        }
    }
}

fn run() -> Result<(), Failure> {
    let bytes = read_stdin()?;
    // 先解图再载模型:图不对的话,那 99 MB 就不必读了。
    let input = picture::decode(&bytes)
        .map(|rgb| picture::to_input(&rgb))
        .map_err(blame(UNFIT_PICTURE))?;
    drop(bytes);
    let depths = model::infer(&model_path()?, &input)
        .map_err(blame(OWN_FAULT))?;
    let png = relief::to_png(&depths)
        .map_err(blame(OWN_FAULT))?;
    std::io::stdout()
        .write_all(&png)
        .map_err(blame(OWN_FAULT))
}

fn read_stdin() -> Result<Vec<u8>, Failure> {
    let mut bytes = Vec::new();
    std::io::stdin()
        .read_to_end(&mut bytes)
        .map_err(blame(OWN_FAULT))?;
    Ok(bytes)
}

fn model_path() -> Result<PathBuf, Failure> {
    std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .ok_or("用法: osmosis-depth <模型.onnx>")
        .map_err(blame(OWN_FAULT))
}

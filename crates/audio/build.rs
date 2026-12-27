//! 把听拍子的权重编进库里(见 README「听拍子的模型」)。
//!
//! 权重不在版本库里,编译时用环境变量 `OSMOSIS_BEAT_MODEL` 给出它的路径。没给就编出一份没有节奏的;
//! 给了但与钉住的哈希对不上就编不过。

use std::path::Path;
use std::{env, fs};

use sha2::{Digest, Sha256};

const VARIABLE: &str = "OSMOSIS_BEAT_MODEL";
/// `sha256sum` 的格式:哈希与文件名。发版脚本读的是同一份。
const PINNED: &str = "beat-model.sha256";

fn main() {
    println!("cargo::rerun-if-env-changed={VARIABLE}");
    println!("cargo::rerun-if-changed={PINNED}");
    println!("cargo::rustc-check-cfg=cfg(beat_model)");
    let Some(path) = env::var_os(VARIABLE)
        .filter(|path| !path.is_empty())
    else {
        return;
    };
    let path = Path::new(&path);
    println!("cargo::rerun-if-changed={}", path.display());
    let model = fs::read(path).unwrap_or_else(|error| {
        panic!(
            "{VARIABLE} 指的 {}: {error}",
            path.display()
        )
    });
    let pinned =
        fs::read_to_string(PINNED).expect("读钉住的哈希");
    let actual: String = Sha256::digest(&model)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert_eq!(
        Some(actual.as_str()),
        pinned.split_whitespace().next(),
        "{} 不是 {PINNED} 钉住的那份权重",
        path.display()
    );
    let out = env::var_os("OUT_DIR").expect("cargo 会给");
    fs::write(
        Path::new(&out).join("beat-model.onnx"),
        model,
    )
    .expect("把权重放进 OUT_DIR");
    println!("cargo::rustc-cfg=beat_model");
}

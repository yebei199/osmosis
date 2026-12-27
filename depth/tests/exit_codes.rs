//! 退出码是与服务端的约定:65 是图不对(那边答 404),别的非零是自己出错(那边答 5xx)。

use std::io::Write;
use std::process::{Command, Output, Stdio};

fn run(args: &[&str], stdin: &[u8]) -> Output {
    let mut child =
        Command::new(env!("CARGO_BIN_EXE_osmosis-depth"))
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("起不来");
    child
        .stdin
        .take()
        .expect("stdin 是管道")
        .write_all(stdin)
        .expect("喂不进去");
    child.wait_with_output().expect("等不到退出")
}

fn picture() -> Vec<u8> {
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(4, 4)
        .write_to(&mut png, image::ImageFormat::Png)
        .expect("内存里编码不该失败");
    png.into_inner()
}

/// 图不对时不必先有模型。
#[test]
fn a_bad_picture_exits_65() {
    let output = run(&["/no/such/model"], b"<html>");
    assert_eq!(output.status.code(), Some(65));
    assert!(output.stdout.is_empty());
    assert!(!output.stderr.is_empty(), "该说一句为什么");
}

#[test]
fn a_missing_model_is_its_own_fault() {
    for args in [&["/no/such/model"][..], &[]] {
        let output = run(args, &picture());
        assert_eq!(output.status.code(), Some(70));
        assert!(!output.stderr.is_empty());
    }
}

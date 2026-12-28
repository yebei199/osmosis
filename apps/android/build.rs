fn main() {
    // NativeActivity 只能加载符号齐全的库。预编译依赖可能用到本机 NDK
    // 没有的 C++ 符号，默认的共享库链接会把错误推迟到设备启动时。
    println!(
        "cargo::rustc-link-arg-cdylib=-Wl,--no-undefined"
    );
}

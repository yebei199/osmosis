# xtask 拥有编译逻辑,但工具链供给仍归 nix 与 docker

构建逻辑写在 `xtask/`(Rust bin,经 cargo alias 暴露为 `cargo xtask`,正式依赖为空),
Android SDK/NDK/gradle 的**获取**归 `Android.nix` 与 `docker/Dockerfile`。`just` 保留为命令目录。

## 为什么不让 xtask 也接管容器与 nix

xtask 得先有 rustc 才能跑,**无法自举出自己的工具链**,而「怎么把 Android SDK 弄到这台机器上」
正是 nix 与 docker 在解决的问题。让它去 `docker run`,就是用 Rust 拼挂载点、uid、缓存卷的命令行,
那是 shell 比 Rust 好写的东西。外层调用形态是:

```sh
nix-shell Android.nix --run 'cargo xtask android'
docker run ... cargo xtask android
```

## 为什么打包逻辑不用 shell

打 APK 大半是「调外部工具 + 拷文件」,本是 shell 的主场。用 Rust 换的是两处会安静出错的正确性:

- **ABI → target triple 的映射**是 `match`,漏一个 ABI 编译期就报错,而不是产出一个装上去闪退的 APK。
- **platform jar 的选择**按 API level 数值取最大,`android-9` 不会赢过 `android-34`。

这些逻辑因此也有单元测试。代价是拷文件的代码比 shell 啰嗦。

## 架构边界检查也归 xtask

`cargo xtask boundaries` 把架构约束变成断言:`contract` 的依赖(0001)、`app-core` 的纯度(0002)、
临时目录不用整机共享的固定名字、vendored `.proto` 与上游一致(没设 `BANG_DREAM_REPO` 时跳过)。

它**不能**写成 CI workflow 里的一段 bash:那样本地跑不到同一份代码,只能手打等价命令来验证,
正是它要防的那类漂移。CI 与 `just ci` 调的是同一个命令。

## 保留 just

`just --list` 就是文档;构建逻辑的实现在 `xtask`。包一下 adb 这类一行命令的 recipe 不进 xtask,
包成 Rust 子命令是纯亏。

`just ci` 对应 `.github/workflows/ci.yml` 的检查。CI 只在非 draft PR 和手动触发时跑,
直接 push 任何分支都没有 CI,所以提交前跑 `just ci` 是那条路上唯一的防线。

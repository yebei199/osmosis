# 每个端一个平台入口 crate

`apps/` 下每个端一个 crate:`desktop`(bin)与 `android`(cdylib)。入口只做本平台的事:初始化日志与渲染后端、
接上系统能力(媒体控件、下载落点等),再把控制权交给 `crates/ui`。依赖方向单向:`apps/*` → `ui`,反向禁止。
(`apps/web`、`apps/ios` 已废弃,不是 workspace 成员。)

## 为什么不是单 crate 加 feature

- **`crate-type` 是 per-crate 的,不能按 feature 切换。** Android 要 `cdylib`,桌面要 `bin`。
  单 crate 只能取并集,每次桌面构建都在白造一个用不上的 `.so`。
- **平台专属依赖会进入所有端的依赖图。** `[target.'cfg(...)'.dependencies]` 能缓解,
  但 feature 一旦统一就会失效。

`crates/ui` 只有一个,因为 `slint::include_modules!()` 生成的类型只存在于编译 `.slint` 的那个 crate 里。
这是 Slint 的构建模型强加的,不是我们的选择。

## 连带约束

- **crate 不能命名为 `core`。** `core` 在 extern prelude 里,本地包同名会让 `use core::...` 变成歧义,
  客户端领域 crate 因此叫 `app-core`。`std`、`alloc`、`test` 同理。
- **`default-members` 只含桌面链路**(`contract`、`api`、`app-core`、`ui`、`render3d`、`apps/desktop`)。
  其余成员靠 `-p` 显式构建;`apps/android` 只经 `cargo xtask android` 或带 `--target`。
- **平台入口函数要挂 `cfg(target_os = ...)`。** `slint::android` 在 host target 上不存在,不挂就是 E0433。
  `default-members` 只管 cargo 编谁,IDE 照样按 host cfg 解析这些文件;cfg 由 rustc 与 IDE 共用,一行治两边。

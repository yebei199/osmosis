# Slint 状态面住在 global 单例里,不由 MainWindow 转发

日期:2026-08-14。状态:已采纳。

## 决策

**Rust ↔ UI 的属性与回调按域拆成 `export global` 单例**(`crates/ui/slint/globals/`):`Player`
(播放与传输)、`Viz`(可视化与播放页)、`Library`(歌单/搜索/红心)、`Session`(登录)、`Profile`
(个人页,与登录态分开)、`Shell`(版式等外壳状态),另有 `Poster`、`Waveform`、`DayNight`。

子组件直接读写 global,**不做属性转发**;Rust 侧用 `ui.global::<Player>().set_xxx()`。

**由窗口几何派生的量不进 global**,留在拿得到窗口的组件上(`MainWindow` 的导航指示器、`PlayPage` 的
分地方)。global 不在元素树里,没有 `root` 可指,拿不到窗口宽高与 safe-area inset。例外是渲染循环要读的
`Viz.placement` 与 `Viz.word-stage`:`PlayPage` 算好写进去。

## 否决

- **属性留在 `MainWindow`,子组件用 `<=>` 拿到。** Rust 侧零改动,但 `MainWindow` 仍是几百个属性的上帝
  对象,每个子组件挂一段转发样板,每加一个属性动两处。
- **只把属性分组、视图树不拆。** `app.slint` 仍过不了行数硬线。

## 代价与约束

- `Shell.compact` 由 `MainWindow` 的 `changed` 回调命令式赋值,以剪断布局求值环。改成绑定,环会回来。
- `renaming-for` / `confirming-for` 存的是哪个歌单而不是布尔,状态随歌单切换自动作废。不能简化成布尔。
- **贴边几何只能靠真机验证**:桌面窗口比手机扁,safe-area inset 恒 0。

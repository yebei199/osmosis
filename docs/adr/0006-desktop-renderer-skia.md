# desktop 渲染器从 femtovg 切到 skia

日期:2026-07-12。状态:已采纳。

`apps/desktop` 用 slint 的 `renderer-skia` 加 `unstable-wgpu-29`,与 `apps/android` 同一个组合。
没有 `renderer-skia-wgpu` 这种 feature,skia 的 wgpu 路径就是这两者相加,[0005](0005-wgpu-device-as-shared-base.md)
的纹理共享不受影响。

## 理由

1. **`inner-shadow-*` 只有这条路。** 采纳时(Slint 1.17)只有 Skia 实现它。它画的是沿边框内侧一整圈的
   阴影环,`offset-y` 取负即可做出「光从上方来、底部内侧留一道反光」。`@linear-gradient` 叠层只能模拟
   线性亮度过渡,**圆角拐弯处那圈连续的光环凑不出来**。用法见 `crates/ui/slint/widgets.slint`。
2. **desktop 与 android 同一个渲染器。** android 本来就强制 skia,两端用不同渲染器时文字与 Path
   抗锯齿有细微差异。
3. **文字与 Path 质量更好。** 上游自己承认 femtovg 的 text/path quality sometimes sub-optimal。

## 代价

- skia 静态库首次编译很慢,二进制显著变大。
- `renderer-software` 仍要编进 desktop,`mcp` 特性依赖它。

## 否决

- **不切,用 `@linear-gradient` 叠层模拟厚度。** 零成本,但凑不出圆角处的连续光环,底部反光要叠三层才勉强像。
  单为一个内阴影不值得切,但加上「统一 android」这条独立收益就值了。
- **两套都写(基础渐变 + inner-shadow 渐进叠加)。** 两端长得不一样,调参时永远对不齐。

## 相关

`docs/slint/visual-effects-and-shaders.md`:Slint 视觉效果上限的调研。

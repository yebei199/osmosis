# 播放键是封面透镜,光带按钮与 warp 退役

日期:2026-11-11。状态:封面透镜与「玻璃只许三处」2026-12-26 由 [`0044`](0044-each-page-is-a-poster-coloured-by-its-cover.md) 取代,
播放键现在的样子见 [`0050`](0050-the-bar-is-a-poster-strip-and-the-song-is-its-progress-track.md);光带按钮与 warp 退役仍有效;
「播放页之外不要帧」与「播放页底层用糊封面」由 `0044` 第 5 条与 [`0046`](0046-cover-and-lyrics-share-the-play-page.md) 修订。

## 背景

播放键外圈曾是一条跟着音乐翻涌的反馈式 shader(warp),条身与次要按钮各有一张 shader 光带底。
两者带来:放着歌就要帧的常驻动效;一个全光谱的第二色族;一整串封面取色、尺寸回写与开关的接缝。

## 决策

- **按钮上不跑 shader**:warp 与光带按钮整条删除。
- **「动态效果」开关是减弱动效**:关掉后 `.slint` 的弹簧换成 200ms ease-out(`Motion.calm`),日夜
  开关的弹簧收成临界阻尼。值存在 `api::settings` 的 `motion`,跟着设备走。
- 没有显卡的端播放页垫一张静止的糊封面(解码时顺手出的 48px 糊图,拉伸铺满)。
- 将来要在条上加会动的东西,先过 [`0035`](0035-render-on-demand-with-one-wake-path.md) 的两个问题,
  并且不许再起按钮级的 pass。

## 备选方案

**保留 warp,只把颜色收进色板。** 不选:问题不只是颜色,是「放着歌就要帧」本身。

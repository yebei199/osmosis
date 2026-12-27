# 封面点云是 bevy 场景里的一个 mesh

日期:2026-07-30。状态:被 [`0047`](0047-lyrics-are-made-of-the-cover.md) 取代,点云已删除。相关 issue:#22。

当时要解决:播放页把封面采样成几万颗粒子,逐实体逐帧写 `Transform` 跑不动。定为一个 mesh、自定义材质、
位移全在顶点着色器里。点云和正在唱的句子没有关系,由化字取代。

仍有效的事实(封面实物沿用):小米 13(Adreno)上 `AlphaMode::Blend` 的半透明小元素整片不显示,
安卓改用 `Mask`,见 `crates/render3d/README.md`。

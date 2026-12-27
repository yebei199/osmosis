//! 封面字节变成可显示的图,以及记住它。
//!
//! 三份分开是因为键不同:`cover` 只管解码,`artwork` 按歌单 id 存,
//! `thumbnail` 按封面 URL 存 —— 键不同,缓存、去重与淘汰的规则就全都不同。
//! `palette` 从像素里认出色相,`tone` 由色相定出一整套颜色,
//! `halftone` 把一张图印成海报上的网点,`figure` 是没有封面可印时画出来的那几张:
//! 日期与标志(docs/adr/0044)。`wave` 把一首歌的响度画成播放条上那排网点(docs/adr/0050)。`depth` 是封面的远近图,向服务端要,只有走进封面用。
//! 取字节那一步不在这里,归 `api`。
//!
//! 整组只在原生 target 上编:解码要 image,而 web 的封面等播放链路通了一起做。

pub mod artwork;
pub mod cover;
pub mod depth;
pub mod figure;
pub mod halftone;
mod palette;
pub mod thumbnail;
mod tone;
pub mod wave;

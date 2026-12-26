//! 换封面:新封面交给封面实物,没有封面时清空。没在显示时收到的先存着。
//!
//! 旧纹理随最后一个句柄放掉而释放,不手动删 —— 退场那张封套还引用着它。

use bevy::asset::RenderAssetUsages;
use bevy::prelude::{Assets, Image};
use bevy::render::render_resource::{
    Extent3d, TextureDimension, TextureFormat,
};

use super::Scene;
use crate::seam::{CoverUpdate, is_whole};

/// 没在显示的那段时间里收到的封面消息。只有最后一条作数。
///
/// 存像素而不传成纹理:没在显示时 bevy 一帧不跑,交给它的图既传不上去也放不掉,
/// 换几首歌就攒几张。
#[derive(Debug, Default, PartialEq)]
pub(crate) enum Kept {
    #[default]
    Nothing,
    Clear,
    Show(u32, u32, Vec<u8>),
}

impl Kept {
    pub(crate) fn receive(
        &mut self,
        cover: CoverUpdate<'_>,
    ) {
        *self = match cover {
            CoverUpdate::Unchanged => return,
            CoverUpdate::Clear => Self::Clear,
            CoverUpdate::Show(width, height, rgba) => {
                Self::Show(width, height, rgba.to_vec())
            }
        };
    }

    fn update(&self) -> CoverUpdate<'_> {
        match self {
            Self::Nothing => CoverUpdate::Unchanged,
            Self::Clear => CoverUpdate::Clear,
            Self::Show(width, height, rgba) => {
                CoverUpdate::Show(*width, *height, rgba)
            }
        }
    }
}

impl Scene {
    /// 这一帧没在显示:只收下封面,不画。
    pub fn keep(&mut self, cover: CoverUpdate<'_>) {
        self.away = true;
        self.kept.receive(cover);
    }

    /// 重新露面:存着的封面直接落到终态,离开的那段时间不补放。
    pub(crate) fn come_back(&mut self) {
        if !std::mem::take(&mut self.away) {
            return;
        }
        let kept = std::mem::take(&mut self.kept);
        self.receive_cover(kept.update());
        self.sleeve.settle(&mut self.app);
        self.last_time = None;
    }

    pub(crate) fn receive_cover(
        &mut self,
        cover: CoverUpdate<'_>,
    ) {
        match cover {
            CoverUpdate::Unchanged => {}
            // 不挂着上一首的封面等新图:印着它的那张甩走,落位一张空封套。
            CoverUpdate::Clear => {
                self.sleeve.clear(&mut self.app);
            }
            CoverUpdate::Show(width, height, rgba) => {
                self.apply_cover(width, height, rgba);
            }
        }
    }

    /// 把新封面的像素传成纹理,交给封面实物。不合法的整帧忽略。
    fn apply_cover(
        &mut self,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) {
        if !is_whole(width, height, rgba) {
            return;
        }
        let mut image = Image::new_uninit(
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            // 封面是 sRGB 编码的;按线性读会整体发暗,画出来的就不是封面的颜色了。
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        );
        image.data = Some(rgba.to_vec());
        let next = self
            .app
            .world_mut()
            .resource_mut::<Assets<Image>>()
            .add(image);
        self.sleeve.show(&mut self.app, next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 离开时换了几次封面,回来只认最后一条;没有新消息不冲掉它。
    #[test]
    fn only_the_last_message_is_kept() {
        let mut kept = Kept::default();
        kept.receive(CoverUpdate::Show(1, 1, &[1; 4]));
        kept.receive(CoverUpdate::Clear);
        assert_eq!(kept, Kept::Clear);

        kept.receive(CoverUpdate::Show(1, 1, &[2; 4]));
        kept.receive(CoverUpdate::Unchanged);
        assert!(matches!(
            kept.update(),
            CoverUpdate::Show(1, 1, [2, 2, 2, 2])
        ));
    }

    /// 什么都没收到,回来也什么都不换。
    #[test]
    fn nothing_kept_changes_nothing() {
        assert!(matches!(
            Kept::default().update(),
            CoverUpdate::Unchanged
        ));
    }
}

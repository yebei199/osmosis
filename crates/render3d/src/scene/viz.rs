//! 封面实物每一帧:装镜头、推进 bevy、把结果包成一张 slint 图。

use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::render_asset::RenderAssets;
use bevy::render::texture::GpuImage;

use super::PERF_WINDOW;
use super::Scene;
use crate::camera::lens;
use crate::levels::band_levels;
use crate::seam::{SharedTexture, VizFrame};
use crate::sleeve;

impl Scene {
    /// 封面实物的一帧:本 crate 里 bevy 侧唯一的驱动入口。
    ///
    /// 返回透明底的场景图,UI 侧把它铺满整窗;主体摆在哪由相机移轴做(`placement`)。
    ///
    /// `width` / `height` 为窗口物理像素尺寸,与当前纹理不同就按需重建纹理
    /// (动态分辨率),0 尺寸忽略。纹理未就绪(首帧或刚重建)时返回空图;尺寸不变时
    /// 纹理身份稳定,只包装一次、之后复用 —— 内容每帧由 bevy 重画,Slint 重绘时实时采样。
    pub fn render_viz_frame(
        &mut self,
        frame: &VizFrame<'_>,
    ) -> slint::Image {
        let VizFrame {
            time,
            audio,
            cover,
            pointer,
            placement,
            width,
            height,
        } = *frame;
        if width > 0
            && height > 0
            && (width, height) != self.size
        {
            self.resize(width, height);
        }

        self.come_back();
        self.apply_lens(placement.axis());

        // 过渡按播放页时钟推进 —— 门关着时钟不走,换歌的交接跟着定格,
        // 重开门从定格处继续。首帧没有上一帧可减,当作没走。
        let delta =
            self.last_time.map_or(0.0, |last| time - last);
        self.last_time = Some(time);

        self.receive_cover(cover);
        self.apply_pointer(&pointer, delta);

        let levels = band_levels(audio);
        self.sleeve.drive(
            &mut self.app,
            &sleeve::Drive {
                time,
                delta,
                bass: levels.bass,
                mid: levels.mid,
                treble: levels.treble,
                side: placement.side,
            },
        );

        self.drive_and_finish()
    }

    /// 把主轴对到窗口的 `axis` 处(移轴),与上一次不同才写回 —— 写 `Camera` 或 `Projection`
    /// 会让 bevy 重算投影。
    fn apply_lens(&mut self, axis: Vec2) {
        let next = lens(self.size.0, self.size.1, axis);
        if self.lens == Some(next) {
            return;
        }
        self.lens = Some(next);
        next.mount(self.app.world_mut(), self.camera);
    }

    /// update 一帧并把离屏纹理(按身份缓存)包装成 Image 交回。
    fn drive_and_finish(&mut self) -> slint::Image {
        self.perf += super::probed_update(&mut self.app);
        self.frames += 1;

        let Some(tex) = self.extract_texture(&self.target)
        else {
            if self.frames == 120 {
                // 两秒还没就绪,多半是渲染子世界里没准备出 GpuImage —— 值得告警排查。
                log::warn!(
                    "render3d: 已 120 帧仍未取到离屏纹理,3D 面板不会显示"
                );
            }
            return self.image.clone().unwrap_or_default();
        };

        if self.frames.is_multiple_of(PERF_WINDOW) {
            log::info!(
                "render3d: 近 {PERF_WINDOW} 帧均耗时 —— app.update() {:.2}ms({}x{})",
                self.perf / f64::from(PERF_WINDOW),
                self.size.0,
                self.size.1,
            );
            self.perf = 0.0;
        }

        // 尺寸稳定时纹理身份稳定 → 只包装一次 Image,之后每帧由 bevy 重画内容,
        // Slint 重绘时实时采样同一张。
        let key = (tex.width(), tex.height());
        if self.image_key != Some(key) {
            let (w, h) = key;
            match slint::Image::try_from(tex) {
                Ok(img) => {
                    log::info!(
                        "render3d: 纹理就绪(第 {} 帧),{w}x{h} 已导入 Slint",
                        self.frames,
                    );
                    self.image = Some(img);
                    self.image_key = Some(key);
                }
                Err(e) => log::error!(
                    "wgpu 纹理导入 Slint 失败: {e:?}"
                ),
            }
        }

        self.image.clone().unwrap_or_default()
    }

    /// 从 bevy 的渲染子世界里取出某张离屏目标图对应的 `wgpu::Texture`。
    fn extract_texture(
        &self,
        handle: &Handle<Image>,
    ) -> Option<SharedTexture> {
        let gpu_images = self
            .app
            .get_sub_app(RenderApp)?
            .world()
            .get_resource::<RenderAssets<GpuImage>>()?;
        let gpu_image = gpu_images.get(handle)?;
        // GpuImage.texture: render_resource::Texture, Deref 到 wgpu::Texture。
        Some((*gpu_image.texture).clone())
    }
}

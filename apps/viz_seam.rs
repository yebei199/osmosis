//! ui 与 render3d 之间的缝:把 ui 的控制量平凡拷成 render3d 的镜像参数。
//!
//! 两个入口 crate(desktop、android)各自 `#[path]` 引这一份。放在这里而不放进哪个库,是因为
//! ui 与 render3d 刻意互不依赖,而入口同时依赖两边,是接它们的天然组合根。

/// 有显卡的端画得出的三块画面,共用 [`render3d::Scene`] 建的那套 device。
pub struct Stage {
    scene: render3d::Scene,
    press: render3d::Press,
    flow: render3d::Flow,
}

impl Stage {
    /// 顺带配好 Slint 的 wgpu 后端,必须在建窗口之前调。
    pub fn new() -> Self {
        let scene = render3d::Scene::new();
        let gpu = scene.gpu();
        Self {
            press: render3d::Press::new(gpu.clone()),
            flow: render3d::Flow::new(gpu),
            scene,
        }
    }
}

impl ui::Painter for Stage {
    fn scene(
        &mut self,
        controls: &ui::VizControls,
        width: u32,
        height: u32,
    ) -> Option<slint::Image> {
        Some(self.scene.render_viz_frame(
            &render3d::VizFrame {
                time: controls.time,
                audio: &controls.audio,
                cover: cover(&controls.cover),
                pointer: render3d::Pointer {
                    x: controls.pointer.x,
                    y: controls.pointer.y,
                    down: controls.pointer.down,
                    active: controls.pointer.active,
                },
                effect: controls.effect,
                placement: render3d::Placement {
                    x: controls.placement.x,
                    y: controls.placement.y,
                    side: controls.placement.side,
                },
                width,
                height,
            },
        ))
    }

    fn press(
        &mut self,
        controls: &ui::PressControls,
    ) -> ui::Painted {
        let ui::PressColors {
            field,
            deep,
            glow,
            print,
            bright,
        } = controls.colors;
        let ui::PressLayout {
            width,
            height,
            sheet,
            art,
            text_edge,
        } = controls.layout;
        painted(self.press.paint(&render3d::PressFrame {
            delta: controls.delta,
            playing: controls.playing,
            audio: heard(controls.audio.as_ref()),
            ink: controls.ink.as_deref(),
            colors: render3d::PressColors {
                field,
                deep,
                glow,
                print,
                bright,
            },
            layout: render3d::PressLayout {
                width,
                height,
                sheet,
                art,
                text_edge,
            },
            pointer: controls.pointer,
            scale: controls.scale,
        }))
    }

    fn flow(
        &mut self,
        controls: &ui::FlowControls,
    ) -> ui::Painted {
        painted(self.flow.paint(&render3d::FlowFrame {
            delta: controls.delta,
            playing: controls.playing,
            audio: heard(controls.audio.as_ref()),
            cover: cover(&controls.cover),
            width: controls.width,
            height: controls.height,
        }))
    }
}

/// 没有声音可看就是空切片,那一侧当静音。
fn heard(
    audio: Option<&[u8; ui::VIZ_AUDIO_BYTES]>,
) -> &[u8] {
    audio.map_or(&[], |audio| audio.as_slice())
}

fn cover(
    update: &ui::CoverUpdate,
) -> render3d::CoverUpdate<'_> {
    match update {
        ui::CoverUpdate::Unchanged => {
            render3d::CoverUpdate::Unchanged
        }
        ui::CoverUpdate::Clear => {
            render3d::CoverUpdate::Clear
        }
        ui::CoverUpdate::Show(cover) => {
            render3d::CoverUpdate::Show(
                cover.width,
                cover.height,
                cover.rgba.as_slice(),
            )
        }
    }
}

fn painted(painted: render3d::Painted) -> ui::Painted {
    ui::Painted {
        image: painted.image,
        settling: painted.settling,
    }
}

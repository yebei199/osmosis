//! ui 与 render3d 之间的缝:把 ui 的 `VizControls` 平凡拷成 render3d 的镜像参数。
//!
//! 两个入口 crate(desktop、android)各自 `#[path]` 引这一份。放在这里而不放进哪个库,是因为
//! ui 与 render3d 刻意互不依赖,而入口同时依赖两边,是接它们的天然组合根。

/// 画播放页的一帧。
pub fn frame(
    scene: &mut render3d::Scene,
    controls: &ui::VizControls,
    width: u32,
    height: u32,
) -> Option<slint::Image> {
    // 场景那一趟只在播放页开着时走(#87):它是一整帧 bevy 全绘。
    if !controls.needs_scene {
        return Some(slint::Image::default());
    }
    Some(scene.render_viz_frame(&render3d::VizFrame {
        time: controls.time,
        audio: &controls.audio,
        cover: match &controls.cover {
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
        },
        pointer: render3d::Pointer {
            x: controls.pointer.x,
            y: controls.pointer.y,
            down: controls.pointer.down,
            active: controls.pointer.active,
        },
        effect: controls.effect,
        compact: controls.compact,
        width,
        height,
    }))
}

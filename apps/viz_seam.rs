//! ui 与 render3d 之间的缝:把 ui 的控制量平凡拷成 render3d 的镜像参数。
//!
//! 两个入口 crate(desktop、android)各自 `#[path]` 引这一份。放在这里而不放进哪个库,是因为
//! ui 与 render3d 刻意互不依赖,而入口同时依赖两边,是接它们的天然组合根。

/// 播放页的效果编号,与 `.slint` 的 `viz-effect` 对齐。别的编号都画封面实物。
const WORDS: i32 = 0;
const TERRAIN: i32 = 2;

/// 有显卡的端画得出的三块画面,共用 [`render3d::Scene`] 建的那套 device。
/// 播放页那块按效果由 `words`(化字)、`terrain`(声音地形)
/// 或 `scene`(封面实物)画。
pub struct Stage {
    scene: render3d::Scene,
    words: render3d::Words,
    terrain: render3d::Terrain,
    press: render3d::Press,
    flow: render3d::Flow,
}

impl Stage {
    /// 顺带配好 Slint 的 wgpu 后端,必须在建窗口之前调。
    pub fn new() -> Self {
        let scene = render3d::Scene::new();
        let gpu = scene.gpu();
        Self {
            words: render3d::Words::new(
                gpu.clone(),
                ui::LYRIC_FONTS,
            ),
            terrain: render3d::Terrain::new(gpu.clone()),
            press: render3d::Press::new(gpu.clone()),
            flow: render3d::Flow::new(gpu),
            scene,
        }
    }

    fn words(
        &mut self,
        controls: &ui::VizControls,
        lyrics: render3d::LyricUpdate<'_>,
        width: u32,
        height: u32,
    ) -> ui::Painted {
        let ui::VizWordStage {
            line_y,
            size,
            gloss_size,
            width: widest,
            presence,
        } = controls.words;
        painted(self.words.paint(&render3d::WordsFrame {
            time: controls.time,
            position_ms: controls.position_ms,
            still: controls.still,
            audio: &controls.audio,
            cover: cover(&controls.cover),
            pointer: pointer(controls.pointer),
            lyrics,
            placement: placement(controls.placement),
            words: render3d::WordStage {
                line_y,
                size,
                gloss_size,
                width: widest,
                presence,
            },
            width,
            height,
        }))
    }

    fn terrain(
        &mut self,
        controls: &ui::VizControls,
        width: u32,
        height: u32,
    ) -> ui::Painted {
        painted(self.terrain.paint(
            &render3d::TerrainFrame {
                time: controls.time,
                audio: &controls.audio,
                cover: cover(&controls.cover),
                pointer: pointer(controls.pointer),
                placement: placement(controls.placement),
                width,
                height,
            },
        ))
    }

    fn sleeve(
        &mut self,
        controls: &ui::VizControls,
        width: u32,
        height: u32,
    ) -> ui::Painted {
        let image = self.scene.render_viz_frame(
            &render3d::VizFrame {
                time: controls.time,
                audio: &controls.audio,
                cover: cover(&controls.cover),
                pointer: pointer(controls.pointer),
                placement: placement(controls.placement),
                width,
                height,
            },
        );
        ui::Painted {
            image,
            settling: false,
        }
    }
}

impl ui::Painter for Stage {
    fn scene(
        &mut self,
        controls: &ui::VizControls,
        width: u32,
        height: u32,
    ) -> Option<ui::Painted> {
        let verses = verses(&controls.lyrics);
        let lyrics = verses.as_deref().map_or(
            render3d::LyricUpdate::Unchanged,
            render3d::LyricUpdate::Show,
        );
        // 没在显示的几个也收着,切过去不等图。
        let kept = cover(&controls.cover);
        if controls.effect != WORDS {
            self.words.keep(kept, lyrics);
        }
        if controls.effect != TERRAIN {
            self.terrain.keep(kept);
        }
        if matches!(controls.effect, WORDS | TERRAIN) {
            self.scene.keep(kept);
        }
        Some(match controls.effect {
            WORDS => {
                self.words(controls, lyrics, width, height)
            }
            TERRAIN => {
                self.terrain(controls, width, height)
            }
            _ => self.sleeve(controls, width, height),
        })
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

/// 换了一份歌词才有;没有新消息是 `None`。
fn verses(
    lyrics: &ui::VizLyrics,
) -> Option<Vec<render3d::Verse>> {
    let ui::VizLyrics::Show(verses) = lyrics else {
        return None;
    };
    let copied = verses.iter().map(|verse| {
        let ui::VizVerse {
            start_ms,
            end_ms,
            text,
            gloss,
        } = verse.clone();
        render3d::Verse {
            start_ms,
            end_ms,
            text,
            gloss,
        }
    });
    Some(copied.collect())
}

fn pointer(from: ui::VizPointer) -> render3d::Pointer {
    let ui::VizPointer { x, y, down, active } = from;
    render3d::Pointer { x, y, down, active }
}

fn placement(
    from: ui::VizPlacement,
) -> render3d::Placement {
    let ui::VizPlacement { x, y, side } = from;
    render3d::Placement { x, y, side }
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

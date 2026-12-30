//! ui 与 render3d 之间的缝:把 ui 的控制量平凡拷成 render3d 的镜像参数。
//!
//! 两个入口 crate(desktop、android)各自 `#[path]` 引这一份。放在这里而不放进哪个库,是因为
//! ui 与 render3d 刻意互不依赖,而入口同时依赖两边,是接它们的天然组合根。

/// 播放页的效果编号,与 `.slint` 的 `viz-effect` 对齐。别的编号都画封面实物。
const WORDS: i32 = 0;
const TERRAIN: i32 = 2;
const DIORAMA: i32 = 3;

/// 有显卡的端画得出的三块画面,共用 [`render3d::Scene`] 建的那套 device。
/// 播放页那块按效果由 `words`(化字)、`terrain`(声音地形)、
/// `diorama`(走进封面)或 `scene`(封面实物)画。
pub struct Stage {
    scene: render3d::Scene,
    words: render3d::Words,
    terrain: render3d::Terrain,
    diorama: render3d::Diorama,
    /// 走进封面的布景没备好时由化字顶上。
    handover: render3d::Handover,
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
            diorama: render3d::Diorama::new(
                gpu.clone(),
                ui::LYRIC_FONTS,
            ),
            handover: render3d::Handover::default(),
            press: render3d::Press::new(gpu.clone()),
            flow: render3d::Flow::new(gpu),
            scene,
        }
    }

    fn words(
        &mut self,
        controls: &ui::VizControls,
        scored: Scored<'_>,
        width: u32,
        height: u32,
    ) -> ui::Painted {
        painted(self.words.paint(&words_frame(
            controls, scored, width, height,
        )))
    }

    /// 布景没备好时由化字顶上,备好了等台上没有字再换过来。
    fn diorama(
        &mut self,
        controls: &ui::VizControls,
        scored: Scored<'_>,
        width: u32,
        height: u32,
    ) -> ui::Painted {
        let news = news(controls, scored);
        let opens = self.handover.opens(
            self.diorama.ready(),
            self.words.resting(),
        );
        if opens {
            let shown = self.diorama.paint(&words_frame(
                controls, scored, width, height,
            ));
            if self.diorama.ready() {
                self.words.keep(news);
                return painted(shown);
            }
            // 旧布景收完了,新的还没备好:化字从散着的样子接过去。
            self.handover.opens(false, true);
            self.words.gather();
        } else {
            self.diorama.keep(news);
            self.diorama.prepare();
        }
        let mut shown =
            self.words(controls, scored, width, height);
        // 没在放歌时也要等到布景备好、换过去的那一帧。
        shown.settling |= self.diorama.preparing()
            || (self.diorama.ready()
                && self.words.resting());
        shown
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

    /// 没在显示的几个也收着,切过去不等图。走进封面那一档里化字怎么收由 [`Self::diorama`] 定。
    fn keep_others(
        &mut self,
        controls: &ui::VizControls,
        scored: Scored<'_>,
    ) {
        let kept = cover(&controls.cover);
        let news = news(controls, scored);
        let effect = controls.effect;
        if !matches!(effect, WORDS | DIORAMA) {
            self.words.keep(news);
        }
        if effect != TERRAIN {
            self.terrain.keep(kept);
        }
        if effect != DIORAMA {
            self.diorama.keep(news);
            self.handover = Default::default();
        }
        if matches!(effect, WORDS | TERRAIN | DIORAMA) {
            self.scene.keep(kept);
        }
    }
}

/// 换了才有的两份谱子。
#[derive(Clone, Copy)]
struct Scored<'a> {
    lyrics: render3d::LyricUpdate<'a>,
    rhythm: render3d::RhythmUpdate<'a>,
}

/// 化字与走进封面都要收的消息。
fn news<'a>(
    controls: &'a ui::VizControls,
    scored: Scored<'a>,
) -> render3d::News<'a> {
    render3d::News {
        cover: cover(&controls.cover),
        depth: depth(&controls.depth),
        lyrics: scored.lyrics,
        rhythm: scored.rhythm,
    }
}

/// 化字与走进封面都要的那一份。
fn words_frame<'a>(
    controls: &'a ui::VizControls,
    scored: Scored<'a>,
    width: u32,
    height: u32,
) -> render3d::WordsFrame<'a> {
    let ui::VizWordStage {
        line_y,
        size,
        gloss_size,
        width: widest,
        presence,
        top,
        bottom,
        next_y,
        open,
    } = controls.words;
    render3d::WordsFrame {
        time: controls.time,
        position_ms: controls.position_ms,
        still: controls.still,
        audio: &controls.audio,
        news: news(controls, scored),
        pointer: pointer(controls.pointer),
        placement: placement(controls.placement),
        words: render3d::WordStage {
            next_y,
            // 化字替走进封面顶着时收成一张封面,换过去才接得上。
            open: if controls.effect == DIORAMA {
                0.0
            } else {
                open
            },
            line_y,
            size,
            gloss_size,
            width: widest,
            presence,
            top,
            bottom,
        },
        width,
        height,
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
        let (stretches, refines) =
            stretches(&controls.rhythm);
        let scored = Scored {
            lyrics: verses.as_deref().map_or(
                render3d::LyricUpdate::Unchanged,
                render3d::LyricUpdate::Show,
            ),
            rhythm: match stretches.as_deref() {
                None => render3d::RhythmUpdate::Unchanged,
                Some(all) if refines => {
                    render3d::RhythmUpdate::Refine(all)
                }
                Some(all) => {
                    render3d::RhythmUpdate::Show(all)
                }
            },
        };
        self.keep_others(controls, scored);
        Some(match controls.effect {
            WORDS => {
                self.words(controls, scored, width, height)
            }
            TERRAIN => {
                self.terrain(controls, width, height)
            }
            DIORAMA => self
                .diorama(controls, scored, width, height),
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
            still: controls.still,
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

/// 换了一份节奏才有;没有新消息是 `None`,还没听出来是空的一份。后一项:是不是接着同一首歌的。
fn stretches(
    rhythm: &ui::VizRhythm,
) -> (Option<Vec<render3d::Stretch>>, bool) {
    let (all, refines): (&[ui::VizStretch], bool) =
        match rhythm {
            ui::VizRhythm::Unchanged => {
                return (None, false);
            }
            ui::VizRhythm::Show(all) => {
                (all.as_deref().unwrap_or_default(), false)
            }
            ui::VizRhythm::Refine(all) => (&all[..], true),
        };
    let copied = all.iter().map(|stretch| {
        let ui::VizStretch {
            start,
            end,
            loudness,
            beats,
        } = *stretch;
        render3d::Stretch {
            start,
            end,
            loudness,
            beats,
        }
    });
    (Some(copied.collect()), refines)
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

fn depth(
    update: &ui::DepthUpdate,
) -> render3d::DepthUpdate<'_> {
    match update {
        ui::DepthUpdate::Unchanged => {
            render3d::DepthUpdate::Unchanged
        }
        ui::DepthUpdate::Show(map) => {
            render3d::DepthUpdate::Show(
                map.width,
                map.height,
                map.near.as_slice(),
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

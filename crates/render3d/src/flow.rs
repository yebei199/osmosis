//! 播放页最底下的流动背景:把 [`Current`] 走到哪、
//! 封面是什么颜色交给 `flow.wgsl`,画成一张整窗的图。
//!
//! 移植自 Twilight Echo 的 `fluid_backdrop.rs`
//! (Apache-2.0,见 NOTICE)。
//!
//! 色斑与高斯画在固定的 256×256 上,只有上屏那趟按
//! 窗口尺寸跑。画面要变的东西都没变时一趟也不画。

mod current;
mod stain;

use bevy::color::ColorToComponents;
use bevy::math::{Vec2, Vec4};
use bevy::render::render_resource::ShaderType;
use slint::wgpu_29::wgpu;

use crate::canvas::{
    Canvas, FORMAT, Gpu, Painted, Pass, Program, Style,
    view_of,
};
use crate::levels::band_levels;
use crate::seam::CoverUpdate;
use current::Current;
use stain::{
    MAX_LIGHTNESS, MIN_LIGHTNESS, RICH_EXTRA, Stain,
};

/// 色斑与高斯那两张中间纹理的边长。
const FIELD: u32 = 256;
/// 它们的格式。8 位在暗部不够细,放大到整窗会看见一圈圈等高线。
const FIELD_FORMAT: wgpu::TextureFormat =
    wgpu::TextureFormat::Rgba16Float;

/// 没有封面时垫底的那一个像素:中性深色。
const BARE_PIXEL: [u8; 4] = [34, 35, 38, 255];

/// 一帧流动背景要的输入。
pub struct FlowFrame<'a> {
    /// 距上一帧多少秒。
    pub delta: f32,
    pub playing: bool,
    /// `spectrum` 布局的载荷;空切片 = 静音。
    pub audio: &'a [u8],
    pub cover: CoverUpdate<'a>,
    /// 画布的物理像素尺寸。
    pub width: u32,
    pub height: u32,
}

/// 与 `flow.wgsl` 的 `struct Flow` 逐字段对应。
#[derive(ShaderType)]
struct Uniforms {
    was: [Vec4; 5],
    now: [Vec4; 5],
    phase: f32,
    swell: f32,
    turn: f32,
    tone: Vec4,
    span: Vec4,
    size: Vec2,
}

/// 渐变的一头:一张封面的贴图与颜色。
#[derive(Clone)]
struct Side {
    view: wgpu::TextureView,
    stain: Stain,
    /// 垫底图,不是谁的封面。
    bare: bool,
}

impl Side {
    fn anchors(&self) -> [Vec4; 5] {
        self.stain.anchors.map(ColorToComponents::to_vec4)
    }
}

/// 中间纹理上现在画的是哪一刻。
#[derive(Clone, Copy)]
struct Drawn {
    covers: u64,
    phase: f32,
    swell: f32,
    turn: f32,
    /// 现在这一头是垫底图。
    bare: bool,
}

impl Drawn {
    /// 画面已经不是这一刻的了。没有封面就不画花活:渐变走完后底色停住。
    fn outdated_by(&self, next: &Self) -> bool {
        let still = next.bare && next.turn >= 1.0;
        let flowed = self.phase != next.phase
            || self.swell != next.swell;
        self.covers != next.covers
            || self.turn != next.turn
            || flowed && !still
    }
}

pub struct Flow {
    gpu: Gpu,
    program: Program,
    scene: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    present: wgpu::RenderPipeline,
    /// scene 与 present 两趟的 uniform。
    uniforms: wgpu::Buffer,
    /// 两张中间纹理:色斑画进 `a`,经 `b` 糊回 `a`。
    a: wgpu::TextureView,
    b: wgpu::TextureView,
    scene_bind: wgpu::BindGroup,
    across_bind: wgpu::BindGroup,
    down_bind: wgpu::BindGroup,
    present_bind: wgpu::BindGroup,
    current: Current,
    bare: Side,
    was: Side,
    now: Side,
    /// 换过几次封面,认中间纹理过没过期用。
    covers: u64,
    canvas: Option<Canvas>,
    drawn: Option<Drawn>,
    /// 画布上那张图是按什么尺寸画的。
    shown: Option<(u32, u32)>,
}

impl Flow {
    pub fn new(gpu: Gpu) -> Self {
        let program =
            Program::new(&gpu, include_str!("flow.wgsl"));
        let field = |label| {
            view_of(&gpu.texture(
                label,
                (FIELD, FIELD),
                FIELD_FORMAT,
                wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
            ))
        };
        let a = field("flow a");
        let b = field("flow b");
        let bare = Side {
            view: gpu.upload(
                "flow bare",
                (1, 1),
                wgpu::TextureFormat::Rgba8Unorm,
                &BARE_PIXEL,
            ),
            stain: Stain::neutral(),
            bare: true,
        };

        let uniforms = program.uniforms::<Uniforms>();
        let step = 1.0 / FIELD as f32;
        // blur 的 `size` 是取样步长,两个方向各一块。
        let blur_uniforms = |size| {
            let buffer = program.uniforms::<Uniforms>();
            program.write(
                &buffer,
                &Uniforms { size, ..blank() },
            );
            buffer
        };
        let across = blur_uniforms(Vec2::new(step, 0.0));
        let down = blur_uniforms(Vec2::new(0.0, step));

        let sheet = |fragment, format| {
            program
                .pipeline(&Style::sheet(fragment, format))
        };

        Self {
            scene: sheet("scene", FIELD_FORMAT),
            blur: sheet("blur", FIELD_FORMAT),
            present: sheet("present", FORMAT),
            scene_bind: program
                .bind(&uniforms, &bare.view, &bare.view),
            across_bind: program.bind(&across, &a, &a),
            down_bind: program.bind(&down, &b, &b),
            present_bind: program.bind(&uniforms, &a, &a),
            uniforms,
            a,
            b,
            current: Current::default(),
            was: bare.clone(),
            now: bare.clone(),
            bare,
            covers: 0,
            canvas: None,
            drawn: None,
            shown: None,
            program,
            gpu,
        }
    }

    pub fn paint(
        &mut self,
        frame: &FlowFrame<'_>,
    ) -> Painted {
        self.current.step(
            frame.delta,
            frame.playing,
            band_levels(frame.audio).bass,
        );
        self.receive(frame.cover);
        Painted {
            image: self.draw(frame.width, frame.height),
            settling: self.current.settling(),
        }
    }

    fn receive(&mut self, cover: CoverUpdate<'_>) {
        let Some(next) = self.turned_to(cover) else {
            return;
        };
        self.was = std::mem::replace(&mut self.now, next);
        self.scene_bind = self.program.bind(
            &self.uniforms,
            &self.was.view,
            &self.now.view,
        );
        self.current.turn_over();
        self.covers += 1;
    }

    /// 该渐变到哪一头。没有新消息,或已经是垫底图了,就是 `None`。
    fn turned_to(
        &self,
        cover: CoverUpdate<'_>,
    ) -> Option<Side> {
        let side = match cover {
            CoverUpdate::Unchanged => return None,
            CoverUpdate::Clear => None,
            CoverUpdate::Show(width, height, rgba) => {
                self.side_of(width, height, rgba)
            }
        };
        side.or_else(|| {
            (!self.now.bare).then(|| self.bare.clone())
        })
    }

    /// 用不了的封面(坏尺寸、全透明、超出显卡上限)是 `None`。
    fn side_of(
        &self,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Option<Side> {
        let limit = self.limit();
        if width > limit || height > limit {
            return None;
        }
        let stain = Stain::read(width, height, rgba)?;
        Some(Side {
            view: self.gpu.upload(
                "flow cover",
                (width, height),
                wgpu::TextureFormat::Rgba8Unorm,
                rgba,
            ),
            stain,
            bare: false,
        })
    }

    fn limit(&self) -> u32 {
        self.gpu.device.limits().max_texture_dimension_2d
    }

    fn draw(
        &mut self,
        width: u32,
        height: u32,
    ) -> slint::Image {
        let limit = self.limit();
        let size = (width.min(limit), height.min(limit));
        Canvas::fit(&mut self.canvas, &self.gpu, size);
        let Some(canvas) = &self.canvas else {
            self.shown = None;
            return slint::Image::default();
        };

        let pose = Drawn {
            covers: self.covers,
            phase: self.current.phase(),
            swell: self.current.swell(),
            turn: self.current.turn(),
            bare: self.now.bare,
        };
        let repaint = self
            .drawn
            .is_none_or(|drawn| drawn.outdated_by(&pose));
        if !repaint && self.shown == Some(size) {
            return canvas.image.clone();
        }

        self.write(&pose, size);
        let mut passes = Vec::with_capacity(4);
        if repaint {
            passes.extend([
                Pass::sheet(
                    &self.scene,
                    &self.scene_bind,
                    &self.a,
                ),
                Pass::sheet(
                    &self.blur,
                    &self.across_bind,
                    &self.b,
                ),
                Pass::sheet(
                    &self.blur,
                    &self.down_bind,
                    &self.a,
                ),
            ]);
            self.drawn = Some(pose);
        }
        passes.push(Pass::sheet(
            &self.present,
            &self.present_bind,
            &canvas.view,
        ));
        self.program.run(&passes);
        self.shown = Some(size);
        canvas.image.clone()
    }

    fn write(&self, pose: &Drawn, size: (u32, u32)) {
        let [was_low, was_high] = self.was.stain.span;
        let [now_low, now_high] = self.now.stain.span;
        self.program.write(
            &self.uniforms,
            &Uniforms {
                was: self.was.anchors(),
                now: self.now.anchors(),
                phase: pose.phase,
                swell: pose.swell,
                turn: pose.turn,
                tone: Vec4::new(
                    MIN_LIGHTNESS,
                    MAX_LIGHTNESS,
                    RICH_EXTRA,
                    0.0,
                ),
                span: Vec4::new(
                    was_low, was_high, now_low, now_high,
                ),
                size: Vec2::new(
                    size.0 as f32,
                    size.1 as f32,
                ),
            },
        );
    }
}

/// 全零的一份 uniform,给只用得上个别字段的趟打底。
fn blank() -> Uniforms {
    Uniforms {
        was: [Vec4::ZERO; 5],
        now: [Vec4::ZERO; 5],
        phase: 0.0,
        swell: 0.0,
        turn: 0.0,
        tone: Vec4::ZERO,
        span: Vec4::ZERO,
        size: Vec2::ZERO,
    }
}

#[cfg(test)]
mod tests {
    use super::Drawn;

    const DRAWN: Drawn = Drawn {
        covers: 1,
        phase: 2.0,
        swell: 0.3,
        turn: 1.0,
        bare: false,
    };

    /// 流动、涌动、渐变、换封面,任何一样变了都要重画。
    #[test]
    fn any_change_repaints_a_cover() {
        assert!(!DRAWN.outdated_by(&DRAWN));
        for next in [
            Drawn { covers: 2, ..DRAWN },
            Drawn {
                phase: 2.1,
                ..DRAWN
            },
            Drawn {
                swell: 0.4,
                ..DRAWN
            },
            Drawn { turn: 0.5, ..DRAWN },
        ] {
            assert!(DRAWN.outdated_by(&next));
        }
    }

    /// 没有封面:渐变照走,走完就停住,不再跟着音乐重画。
    #[test]
    fn a_bare_ground_holds_still_once_settled() {
        let bare = Drawn {
            bare: true,
            ..DRAWN
        };
        let moved = Drawn {
            phase: 9.0,
            swell: 0.9,
            ..bare
        };
        assert!(!bare.outdated_by(&moved));

        let turning = Drawn { turn: 0.5, ..bare };
        let further = Drawn { turn: 0.6, ..bare };
        assert!(turning.outdated_by(&further));
        assert!(turning.outdated_by(&bare));
    }

    #[test]
    fn the_shader_reads_what_this_side_writes() {
        crate::canvas::checks::assert_matches::<
            super::Uniforms,
        >(include_str!("flow.wgsl"));
    }
}

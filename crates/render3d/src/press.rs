//! 海报那块底的宿主:把状态机(`pulse`)与封面浓度交给
//! `press.wgsl` 画成一张图(docs/adr/0044)。

mod pulse;

use bevy::color::{ColorToComponents, LinearRgba, Srgba};
use bevy::math::Vec4;
use bevy::render::render_resource::ShaderType;
use slint::wgpu_29::wgpu;

use crate::canvas::{
    Canvas, FORMAT, Gpu, Painted, Pass, Program, Style,
};
use pulse::Pulse;

/// 浓度贴图的边长,一格一字节。
const INK_SIDE: u32 = 64;

/// 画这一帧要的全部输入。
pub struct PressFrame<'a> {
    pub delta: f32,
    pub playing: bool,
    /// `spectrum` 布局的载荷,前 512 字节是频谱;
    /// 空切片 = 静音。
    pub audio: &'a [u8],
    /// 换了封面才给:64×64、一格一字节的浓度;
    /// 空切片 = 没有封面,不印点。
    pub ink: Option<&'a [u8]>,
    pub colors: PressColors,
    pub layout: PressLayout,
    /// 指针在海报里的位置,逻辑像素;
    /// 不在海报里是 `None`。
    pub pointer: Option<[f32; 2]>,
    /// 一逻辑像素合几个物理像素。
    pub scale: f32,
}

/// 海报的五种颜色,sRGB `0..1`。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PressColors {
    pub field: [f32; 3],
    pub deep: [f32; 3],
    pub glow: [f32; 3],
    pub print: [f32; 3],
    pub bright: [f32; 3],
}

/// 海报的版面,逻辑像素。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PressLayout {
    pub width: f32,
    pub height: f32,
    /// 蒙版那张纸:x、y、宽、高。
    pub sheet: [f32; 4],
    /// 封面中心 x、y,半边长。
    pub art: [f32; 3],
    /// 字的右缘。
    pub text_edge: f32,
}

/// 与 `press.wgsl` 的 `struct Press` 逐字段对应。
#[derive(ShaderType)]
struct Uniforms {
    field: Vec4,
    deep: Vec4,
    glow: Vec4,
    print: Vec4,
    bright: Vec4,
    sheet: Vec4,
    art: Vec4,
    pointer: Vec4,
    level: Vec4,
    scale: f32,
    time: f32,
    beats: [Vec4; 4],
    bands: [Vec4; 8],
}

impl Uniforms {
    fn new(
        pulse: &Pulse,
        layout: &PressLayout,
        scale: f32,
    ) -> Self {
        let colors = pulse.colors();
        let shown = pulse.shown();
        let [x, y, half] = layout.art;
        let [at_x, at_y] = shown.pointer;
        let [bass, mid, treble] = shown.levels;
        Self {
            field: linear(colors.field),
            deep: linear(colors.deep),
            glow: linear(colors.glow),
            print: linear(colors.print),
            bright: linear(colors.bright),
            sheet: Vec4::from_array(layout.sheet),
            art: Vec4::new(x, y, half, layout.text_edge),
            pointer: Vec4::new(
                at_x,
                at_y,
                shown.hover,
                shown.print,
            ),
            level: Vec4::new(
                bass,
                mid,
                treble,
                shown.motion,
            ),
            scale,
            time: shown.time as f32,
            beats: shown.beats.map(|beat| {
                Vec4::new(beat.age, beat.strength, 0.0, 0.0)
            }),
            bands: std::array::from_fn(|i| {
                Vec4::from_array(std::array::from_fn(|j| {
                    shown.bands[i * 4 + j]
                }))
            }),
        }
    }
}

fn linear([r, g, b]: [f32; 3]) -> Vec4 {
    LinearRgba::from(Srgba::rgb(r, g, b)).to_vec4()
}

/// 传一张浓度贴图。长度不对(含空切片)给全 0 的:
/// 载荷来自别的 crate,坏了不让 wgpu 校验崩掉。
fn upload_ink(gpu: &Gpu, ink: &[u8]) -> wgpu::TextureView {
    const LEN: usize = (INK_SIDE * INK_SIDE) as usize;
    let blank = [0; LEN];
    let bytes = if ink.len() == LEN {
        ink
    } else {
        if !ink.is_empty() {
            log::warn!("浓度贴图长度不对: {}", ink.len());
        }
        &blank
    };
    gpu.upload(
        "press ink",
        (INK_SIDE, INK_SIDE),
        wgpu::TextureFormat::R8Unorm,
        bytes,
    )
}

/// 海报的印刷机。
pub struct Press {
    gpu: Gpu,
    program: Program,
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    /// 正在用的浓度,与重印之前的。
    ink_now: wgpu::TextureView,
    ink_was: wgpu::TextureView,
    bind: wgpu::BindGroup,
    canvas: Option<Canvas>,
    pulse: Pulse,
}

impl Press {
    pub fn new(gpu: Gpu) -> Self {
        let program =
            Program::new(&gpu, include_str!("press.wgsl"));
        let pipeline = program
            .pipeline(&Style::sheet("fragment", FORMAT));
        let uniforms = program.uniforms::<Uniforms>();
        let ink_now = upload_ink(&gpu, &[]);
        let ink_was = ink_now.clone();
        let bind =
            program.bind(&uniforms, &ink_now, &ink_was);
        Self {
            gpu,
            program,
            pipeline,
            uniforms,
            ink_now,
            ink_was,
            bind,
            canvas: None,
            pulse: Pulse::new(),
        }
    }

    pub fn paint(
        &mut self,
        frame: &PressFrame<'_>,
    ) -> Painted {
        // 先走时钟再换版:换版那一帧停在进度 0,接得上旧画面。
        self.pulse.step(
            frame.delta,
            frame.playing,
            frame.audio,
            frame.pointer,
        );
        self.reprint(frame.colors, frame.ink);
        Painted {
            image: self.draw(&frame.layout, frame.scale),
            settling: self.pulse.settling(),
        }
    }

    fn reprint(
        &mut self,
        colors: PressColors,
        ink: Option<&[u8]>,
    ) {
        let restart =
            self.pulse.reprint(colors, ink.is_some());
        if let Some(ink) = ink {
            let next = upload_ink(&self.gpu, ink);
            self.ink_was =
                std::mem::replace(&mut self.ink_now, next);
        } else if restart {
            // 只换了颜色:重印前后是同一份浓度。
            self.ink_was = self.ink_now.clone();
        } else {
            return;
        }
        self.bind = self.program.bind(
            &self.uniforms,
            &self.ink_now,
            &self.ink_was,
        );
    }

    /// 画进画布;尺寸为 0 时交回空图。
    fn draw(
        &mut self,
        layout: &PressLayout,
        scale: f32,
    ) -> slint::Image {
        let limits = self.gpu.device.limits();
        let limit = limits.max_texture_dimension_2d;
        let physical = |logical: f32| {
            ((logical * scale).round() as u32).min(limit)
        };
        let size = (
            physical(layout.width),
            physical(layout.height),
        );
        Canvas::fit(&mut self.canvas, &self.gpu, size);
        let Some(canvas) = &self.canvas else {
            return slint::Image::default();
        };
        self.program.write(
            &self.uniforms,
            &Uniforms::new(&self.pulse, layout, scale),
        );
        self.program.run(&[Pass::sheet(
            &self.pipeline,
            &self.bind,
            &canvas.view,
        )]);
        canvas.image.clone()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_shader_reads_what_this_side_writes() {
        crate::canvas::checks::assert_matches::<
            super::Uniforms,
        >(include_str!("press.wgsl"));
    }
}

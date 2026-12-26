//! 相机:播放页那一台的落位,以及把主轴对到窗口某一点上的「移轴镜头」。

use bevy::prelude::*;
// BSN(next-gen 场景系统,bevy_scene feature)的 bsn! 宏、Scene/SceneList、
// World::spawn_scene 都已在 bevy::prelude 里,无需额外 use。见 rebuild_content。
// 0.19 起相机相关类型拆到 bevy_camera,facade 以 `bevy::camera` 再导出。
use bevy::camera::{
    ClearColorConfig, RenderTarget, SubCameraView,
};
use bevy::core_pipeline::tonemapping::Tonemapping;

/// 相机位置,全程不变。
///
/// **正对**点云平面(y=0):偏一点就把那张平面看成俯视的梯形,封面就歪了。封面实物
/// 要的那一点俯视不靠挪相机,靠把它自己那座台面往前倾(见 `sleeve::motion::STAGE_PITCH`)——
/// 两个效果共用这一台相机,谁也不该为对方的取景改它。
///
/// 刻意**不**随视口长宽比后撤:点云是铺满视野的环境效果,后撤只会把粒子缩成看不见的
/// 点(小米13 竖屏 aspect 0.45 会后撤 2.2 倍,真机上实测粒子直接消失)。恒用这个距离,
/// 让点云自然溢出画面四边;封面实物按界面给的边长定尺寸(`sleeve::motion::stage_scale`)。
pub(crate) const BASE_CAMERA_POS: Vec3 =
    Vec3::new(0.0, 0.0, 8.0);

/// 竖直视野,即 bevy 透视投影的默认值。移轴时按它反推放大后的视野(见 [`lens`])。
pub(crate) const BASE_FOV: f32 =
    std::f32::consts::FRAC_PI_4;

/// 摆放相机(渲染进离屏目标图);返回相机实体供尺寸变化时改 RenderTarget、主体换地方时改镜头。
///
/// 场景里没有 bevy 的光:点云的颜色直接取自封面纹理,封面实物的那盏主光写死在
/// 它自己的着色器里(见 `sleeve.wgsl`)。
pub(crate) fn spawn_camera(
    app: &mut App,
    target: &Handle<Image>,
) -> Entity {
    // 相机:渲染进离屏目标图,而非屏幕。0.19 起 RenderTarget 是独立组件,不再是 Camera 的字段。
    app.world_mut()
        .spawn((
            Camera3d::default(),
            Camera {
                // 场景要叠在播放页的糊封面背景上,没画到的像素必须透明。
                clear_color: ClearColorConfig::Custom(
                    Color::NONE,
                ),
                ..default()
            },
            // 显式给出透视投影:移轴要改它的视野(见 [`lens`]),得有一份确定的起点。
            Projection::Perspective(
                PerspectiveProjection {
                    fov: BASE_FOV,
                    ..default()
                },
            ),
            RenderTarget::Image(target.clone().into()),
            // 默认的 TonyMcMapFace 需要 tonemapping_luts feature(会拉 LUT 资源)。
            // PoC 不启那个 feature,改用无需 LUT 的 None。要更好观感时再开该 feature。
            Tonemapping::None,
            // 位置全程不变,resize 也不动它(见 [`BASE_CAMERA_POS`])。
            Transform::from_translation(BASE_CAMERA_POS)
                .looking_at(Vec3::ZERO, Vec3::Y),
        ))
        .id()
}

/// 一台相机的「镜头」:子视图(移轴)与竖直视野。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Lens {
    /// `None` 表示不移轴,直接用整幅视野。
    pub sub_view: Option<SubCameraView>,
    /// 竖直视野,弧度。
    pub fov: f32,
}

impl Lens {
    /// 装到相机上。只碰子视图与视野,相机的位置和其余参数都不动。
    pub(crate) fn mount(
        &self,
        world: &mut World,
        camera: Entity,
    ) {
        let mut camera = world.entity_mut(camera);
        if let Some(mut cam) = camera.get_mut::<Camera>() {
            cam.sub_camera_view = self.sub_view;
        }
        if let Some(mut projection) =
            camera.get_mut::<Projection>()
            && let Projection::Perspective(perspective) =
                &mut *projection
        {
            perspective.fov = self.fov;
        }
    }
}

/// 把主轴对到窗口的 `axis` 处(归一到 0..1,左上原点),**图本身铺满整窗**。
///
/// 这是移轴(off-axis)投影:假想一幅更大的画面,主轴在它正中,渲染的只是其中偏到
/// 一边的那一窗。效果与「把居中渲好的图整张平移」逐像素相同,区别在于平移出来的
/// 那一边也有内容,不是一条空带。物体也不会因为离开画面中心而被斜着看:视线方向始终
/// 是 -z,封面的正面仍投成正的矩形 —— 缩到角上时也一样。
///
/// bevy 的 [`SubCameraView`] 把竖直视野对齐到**整幅**画面的高。整幅比窗高多少倍,
/// 视野的正切就得放大多少倍,否则窗里的东西会跟着放大。
///
/// 0 尺寸(首帧、刚重建)给不移轴的默认镜头 —— 那一帧本来也画不出东西。
pub(crate) fn lens(
    width: u32,
    height: u32,
    axis: Vec2,
) -> Lens {
    if width == 0 || height == 0 {
        return Lens {
            sub_view: None,
            fov: BASE_FOV,
        };
    }
    let size = UVec2::new(width, height);
    let window = size.as_vec2();
    let grow =
        Vec2::ONE + 2.0 * (axis - Vec2::splat(0.5)).abs();
    let full = (window * grow).ceil();
    Lens {
        sub_view: Some(SubCameraView {
            full_size: full.as_uvec2(),
            // 从取整之后的整幅反推:镜头移动时主轴不会随取整一格一格地跳。
            offset: full * 0.5 - axis * window,
            size,
        }),
        fov: 2.0
            * (full.y / window.y * (BASE_FOV * 0.5).tan())
                .atan(),
    }
}

#[cfg(test)]
mod tests;

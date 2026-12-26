use super::*;
// 取投影矩阵的 trait,不在 prelude 里。
use bevy::camera::CameraProjection;

/// 一个世界点在这台相机里落到视口的哪儿:归一到 0..1,**左上**原点。
///
/// 复刻 bevy 的投影链(裁剪矩阵 × 相机逆变换,再做透视除),不需要 GPU 也不需要 `App`。
fn viewport_of(
    lens: &Lens,
    width: u32,
    height: u32,
    point: Vec3,
) -> Vec2 {
    let projection = PerspectiveProjection {
        fov: lens.fov,
        aspect_ratio: width as f32 / height as f32,
        ..Default::default()
    };
    let clip_from_view = match &lens.sub_view {
        Some(sub) => {
            projection.get_clip_from_view_for_sub(sub)
        }
        None => projection.get_clip_from_view(),
    };
    let view_from_world =
        Transform::from_translation(BASE_CAMERA_POS)
            .looking_at(Vec3::ZERO, Vec3::Y)
            .to_matrix()
            .inverse();
    let ndc = (clip_from_view * view_from_world)
        .project_point3(point);
    Vec2::new(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5)
}

const WIDE: (u32, u32) = (1600, 900);
const PHONE: (u32, u32) = (1080, 2400);

/// 界面会用到的几种落点:宽版式居左、居中,紧凑版式居上、缩到左上角;外加偏右下的一处。
const SPOTS: [((u32, u32), Vec2); 5] = [
    (WIDE, Vec2::new(0.27, 0.44)),
    (WIDE, Vec2::new(0.5, 0.4)),
    (PHONE, Vec2::new(0.5, 0.25)),
    (PHONE, Vec2::new(0.13, 0.11)),
    (WIDE, Vec2::new(0.8, 0.7)),
];

/// 界面说封面中心在哪,主轴就落在哪。
#[test]
fn the_axis_lands_where_the_ui_put_the_cover() {
    for ((w, h), axis) in SPOTS {
        let lens = lens(w, h, axis);
        let at = viewport_of(&lens, w, h, Vec3::ZERO);
        assert!(
            (at - axis).length() < 1e-3,
            "要在 {axis},实际 {at}"
        );
    }
}

/// 移轴只平移、不缩放:同一个点离主轴多远,与不移轴时一模一样。
///
/// 这条守的是纵向移轴那一处视野换算 —— bevy 把视野对齐到整幅画面的高,
/// 漏掉换算的话主体越靠边就被放得越大,而上面那条只量主轴落点,照样全绿。
#[test]
fn shifting_the_lens_does_not_rescale_the_picture() {
    let flat = Lens {
        sub_view: None,
        fov: BASE_FOV,
    };
    for ((w, h), axis) in SPOTS {
        let shifted = lens(w, h, axis);
        for point in [
            Vec3::new(1.0, 0.7, 0.0),
            Vec3::new(-0.6, -1.3, 1.8),
        ] {
            let base = viewport_of(&flat, w, h, point)
                - viewport_of(&flat, w, h, Vec3::ZERO);
            let moved = viewport_of(&shifted, w, h, point)
                - viewport_of(&shifted, w, h, Vec3::ZERO);
            assert!(
                (base - moved).length() < 1e-3,
                "{axis}:{point} 离主轴 {moved},不移轴时是 {base}"
            );
        }
    }
}

/// 镜头从一处移到另一处,主轴跟着连续地走:整幅的尺寸取整不许让它一格一格地跳。
#[test]
fn a_moving_lens_glides() {
    let (w, h) = PHONE;
    let from = Vec2::new(0.5, 0.25);
    let to = Vec2::new(0.13, 0.11);
    for step in 0..=200 {
        let axis = from.lerp(to, step as f32 / 200.0);
        let lens = lens(w, h, axis);
        let at = viewport_of(&lens, w, h, Vec3::ZERO);
        let off =
            (at - axis) * Vec2::new(w as f32, h as f32);
        assert!(
            off.length() < 0.1,
            "第 {step} 步偏了 {off} 个像素"
        );
    }
}

/// 0 尺寸(首帧、刚重建)不移轴,也不让子视图带着 0 宽进投影里除零。
#[test]
fn a_zero_sized_target_gets_the_plain_lens() {
    for (w, h) in [(0, 900), (1600, 0), (0, 0)] {
        let lens = lens(w, h, Vec2::new(0.3, 0.4));
        assert_eq!(lens.sub_view, None);
        assert_eq!(lens.fov, BASE_FOV);
    }
}

/// 镜头真的装到了播放页那台相机上,换一副能换掉;相机自己的位置不动。
#[test]
fn mounting_a_lens_changes_only_the_lens() {
    // 只碰组件,不更新也不画:空的 `App` 就够,不要显卡。
    let mut app = App::new();
    let camera = spawn_camera(&mut app, &Handle::default());
    let shifted = lens(PHONE.0, PHONE.1, SPOTS[3].1);
    let plain = lens(0, 0, Vec2::ZERO);
    assert_ne!(shifted, plain);

    for lens in [shifted, plain] {
        lens.mount(app.world_mut(), camera);
        let camera = app.world().entity(camera);
        let Some(Projection::Perspective(projection)) =
            camera.get::<Projection>()
        else {
            panic!("播放页的相机是透视的");
        };
        assert_eq!(projection.fov, lens.fov);
        assert_eq!(
            camera
                .get::<Camera>()
                .expect("相机该在")
                .sub_camera_view,
            lens.sub_view
        );
        assert_eq!(
            camera
                .get::<Transform>()
                .expect("相机该有位置")
                .translation,
            BASE_CAMERA_POS
        );
    }
}

/// 界面给的落点是坏值时退回正中,越界的夹回窗口里。
#[test]
fn a_broken_placement_falls_back_to_the_centre() {
    let axis =
        |x, y| crate::Placement { x, y, side: 0.5 }.axis();
    assert_eq!(axis(f32::NAN, 0.4), Vec2::splat(0.5));
    assert_eq!(axis(0.4, f32::INFINITY), Vec2::splat(0.5));
    assert_eq!(axis(-0.2, 1.7), Vec2::new(0.0, 1.0));
}

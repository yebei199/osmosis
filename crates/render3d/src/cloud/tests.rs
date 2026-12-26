use similar_asserts::assert_eq;

use super::*;

// ── 窄视口 ────────────────────────────────────────────────────────

/// 横屏与方屏不收:物体类预设按相机距离取景,横向够宽就不必动。
#[test]
fn wide_viewports_keep_the_base_object_scale() {
    for (w, h) in [(1920u32, 1080u32), (1080, 1080)] {
        assert!(
            (object_scale(w, h) - OBJECT_SCALE).abs()
                < 1e-6,
            "{w}x{h} 不该收缩"
        );
    }
}

/// 竖屏按长宽比收:小米13 竖屏 aspect 0.45,球体不收就左右出画(真机实测)。
#[test]
fn portrait_viewports_shrink_by_the_aspect_ratio() {
    let scale = object_scale(1080, 2400);
    let aspect = 1080.0 / 2400.0;
    assert!(
        (scale - OBJECT_SCALE * aspect).abs() < 1e-6,
        "竖屏收缩量不对: {scale}"
    );
    assert!(scale < OBJECT_SCALE, "竖屏没收");
}

/// 0 尺寸(首帧/刚重建)退回基准倍数,不除零、不把物体缩没。
#[test]
fn a_zero_sized_viewport_falls_back_to_the_base_scale() {
    for (w, h) in [(0u32, 1080u32), (1080, 0), (0, 0)] {
        assert_eq!(object_scale(w, h), OBJECT_SCALE);
    }
}

// ── 每帧写进材质的那几个数 ────────────────────────────────────────

const FRAME: CloudFrame = CloudFrame {
    time: 12.5,
    levels: Levels {
        bass: 0.7,
        mid: 0.4,
        treble: 0.2,
    },
    color_mix: 0.3,
    burst: 0.6,
    viewport: (1600, 900),
    axis: Vec2::new(0.27, 0.44),
};

/// 每一帧的量都到了各自的字段上,建好就不变的那些不动。
#[test]
fn a_frame_lands_in_the_cloud_material() {
    // 只碰资产表,不画:空的 `App` 就够,不要显卡。
    let mut app = App::new();
    app.init_resource::<Assets<CloudMaterial>>();
    let handle = app
        .world_mut()
        .resource_mut::<Assets<CloudMaterial>>()
        .add(CloudMaterial {
            params: CloudParams {
                has_cover: 1.0,
                ..CloudParams::default()
            },
            cover: Handle::default(),
            prev_cover: Handle::default(),
        });

    write_frame(app.world_mut(), &handle, &FRAME);

    let params = app
        .world()
        .resource::<Assets<CloudMaterial>>()
        .get(&handle)
        .expect("材质该在")
        .params;
    assert_eq!(params.time, 12.5);
    assert_eq!(
        (params.bass, params.mid, params.treble),
        (0.7, 0.4, 0.2)
    );
    assert_eq!(
        (params.color_mix, params.burst),
        (0.3, 0.6)
    );
    assert_eq!(params.has_cover, 1.0);
    assert_eq!(params.intensity, INTENSITY);
    // 主轴在封面正中,视口的左边离它 27%、右边 73%:封面两侧都有外圈,右边宽得多。
    let (left, right) = (params.bounds.x, params.bounds.z);
    assert!(left < 0.0 && right > 1.0);
    assert!(
        ((0.5 - left) / (right - left) - 0.27).abs() < 0.01,
        "{left}..{right}"
    );
}

/// 0 尺寸那一帧(首帧、刚重建)框不出范围,沿用上一帧的。
#[test]
fn a_zero_sized_frame_keeps_the_last_bounds() {
    let mut params = CloudParams::default();
    params.follow(&FRAME);
    let before = params.bounds;
    assert_ne!(before, CloudParams::default().bounds);
    params.follow(&CloudFrame {
        time: 13.0,
        viewport: (0, 900),
        ..FRAME
    });
    assert_eq!(params.bounds, before);
    assert_eq!(params.time, 13.0);
}

/// 转的是点云自己,位置不动;横拖把正面转向右、纵拖把它转向下,都不歪头。
#[test]
fn turning_the_cloud_keeps_it_in_place() {
    let mut app = App::new();
    let cloud = app
        .world_mut()
        .spawn(Transform::from_translation(CLOUD_ORIGIN))
        .id();
    let mut spin = Spin::default();
    spin.drag(100.0, 50.0, 1.0 / 60.0);

    turn(app.world_mut(), cloud, spin.rotation());

    let at = app
        .world()
        .get::<Transform>(cloud)
        .expect("点云该在");
    assert_eq!(at.translation, CLOUD_ORIGIN);
    let front = at.rotation * Vec3::Z;
    assert!(front.x > 0.0 && front.y < 0.0, "{front}");
    // 横轴始终水平:没有绕视线的那一份转动。
    assert!((at.rotation * Vec3::X).y.abs() < 1e-6);
}

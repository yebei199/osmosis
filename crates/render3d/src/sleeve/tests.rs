use super::*;

/// 几个有代表性的位姿:原位、交接中途的两张、拖到上限。
fn poses() -> [Transform; 4] {
    [
        Transform::default(),
        pose(motion::incoming(0.3), 0.2, -0.4),
        pose(motion::outgoing(0.7), -0.1, 0.5),
        pose(
            motion::Offset::default(),
            motion::MAX_PITCH,
            motion::MAX_YAW,
        ),
    ]
}

/// 倒影实体(镜像网格 + [`mirror`] 的位姿)上的每个顶点,正好是封套对应顶点
/// 关于地面的镜像 —— 四元数那一步写错一个符号,倒影就会朝另一边转。
#[test]
fn the_reflection_is_the_slab_mirrored_in_the_floor() {
    let slab = mesh::slab();
    let mirrored = mesh::mirrored(mesh::slab());
    for pose in poses() {
        let reflected = mirror(&pose);
        for (p, q) in
            slab.positions.iter().zip(&mirrored.positions)
        {
            let world =
                pose.transform_point(Vec3::from_array(*p));
            let expected = Vec3::new(
                world.x,
                2.0 * FLOOR_Y - world.y,
                world.z,
            );
            let got = reflected
                .transform_point(Vec3::from_array(*q));
            assert!(
                (got - expected).length() < 1e-4,
                "{pose:?}:顶点 {p:?} 的倒影在 {got},该在 {expected}"
            );
        }
    }
}

/// 呼吸与拖动的整个范围里,封套都不扎进地面:扎进去的那一截在倒影那侧被剪掉,
/// 封套这侧却照画,看着就是插在地里。
#[test]
fn the_slab_stays_above_the_floor_while_tilting() {
    let slab = mesh::slab();
    for pitch in
        [-motion::MAX_PITCH, 0.0, motion::MAX_PITCH]
    {
        for yaw in [-motion::MAX_YAW, 0.0, motion::MAX_YAW]
        {
            let pose =
                pose(motion::Offset::default(), pitch, yaw);
            let lowest = slab
                .positions
                .iter()
                .map(|p| {
                    pose.transform_point(Vec3::from_array(
                        *p,
                    ))
                    .y
                })
                .fold(f32::MAX, f32::min);
            assert!(
                lowest > FLOOR_Y,
                "pitch {pitch}、yaw {yaw} 时最低点 {lowest} 低于地面 {FLOOR_Y}"
            );
        }
    }
}

/// 半透明只给倒影与地面,封套不透明;安卓走抖动。
#[test]
fn only_the_reflection_and_floor_are_translucent() {
    let solid = SleeveMaterial {
        params: SleeveParams::default(),
        cover: Handle::default(),
        translucent: false,
    };
    assert!(matches!(
        solid.alpha_mode(),
        AlphaMode::Opaque
    ));
    let glass = SleeveMaterial {
        translucent: true,
        ..solid
    };
    assert!(!matches!(
        glass.alpha_mode(),
        AlphaMode::Opaque
    ));
    assert_eq!(
        DITHER,
        u32::from(cfg!(target_os = "android"))
    );
}

// ── 台面上的实体与材质 ────────────────────────────────────────────
//
// 摆位姿、换封面、藏与露都只碰 ECS 与资产表,不画就不要显卡:一个空的 `App`
// 加三张资产表就够,连 `MinimalPlugins` 都用不着。

const FRAME: f32 = 1.0 / 60.0;

/// 一座建好的台面,界面要的封套边长是半个窗高。
struct Stand {
    app: App,
    sleeve: Sleeve,
}

impl Stand {
    fn new() -> Self {
        let mut app = App::new();
        app.init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<SleeveMaterial>>();
        let sleeve = Sleeve::spawn(&mut app);
        Self { app, sleeve }
    }

    /// 台面上正印着一张封面,显影完了、没有交接在走。
    fn showing() -> (Self, Handle<Image>) {
        let mut stand = Self::new();
        let cover = stand.cover();
        stand.sleeve.show(&mut stand.app, cover.clone());
        stand.quiet(1.0);
        (stand, cover)
    }

    fn cover(&mut self) -> Handle<Image> {
        self.app
            .world_mut()
            .resource_mut::<Assets<Image>>()
            .add(Image::default())
    }

    /// 走 `delta` 秒,低频与高频各是这么响。
    fn play(&mut self, delta: f32, bass: f32, treble: f32) {
        self.sleeve.drive(
            &mut self.app,
            &Drive {
                time: 0.0,
                delta,
                bass,
                mid: 0.0,
                treble,
                side: 0.5,
            },
        );
    }

    /// 没有声音地走 `delta` 秒。
    fn quiet(&mut self, delta: f32) {
        self.play(delta, 0.0, 0.0);
    }

    fn at(&self, entity: Entity) -> Transform {
        *self
            .app
            .world()
            .get::<Transform>(entity)
            .expect("台面上的东西都有位姿")
    }

    fn visibility(&self, entity: Entity) -> Visibility {
        *self
            .app
            .world()
            .get::<Visibility>(entity)
            .expect("台面上的东西都有可见性")
    }

    fn material(
        &self,
        handle: &Handle<SleeveMaterial>,
    ) -> &SleeveMaterial {
        self.app
            .world()
            .resource::<Assets<SleeveMaterial>>()
            .get(handle)
            .expect("材质建好就一直在")
    }

    /// 退场那张与它的倒影都藏着、都不再引用任何一首的封面。
    #[track_caller]
    fn assert_outgoing_gone(&self) {
        let outgoing = &self.sleeve.outgoing;
        for entity in [outgoing.slab, outgoing.mirror] {
            assert_eq!(
                self.visibility(entity),
                Visibility::Hidden
            );
        }
        for handle in [
            &outgoing.slab_material,
            &outgoing.mirror_material,
        ] {
            assert_eq!(
                self.material(handle).cover,
                self.sleeve.placeholder
            );
        }
    }

    /// 退场那张与它的倒影都露着,印的是 `cover`,显影到 `reveal`。
    #[track_caller]
    fn assert_outgoing_shows(
        &self,
        cover: &Handle<Image>,
        reveal: f32,
    ) {
        let outgoing = &self.sleeve.outgoing;
        for entity in [outgoing.slab, outgoing.mirror] {
            assert_eq!(
                self.visibility(entity),
                Visibility::Inherited
            );
        }
        for handle in [
            &outgoing.slab_material,
            &outgoing.mirror_material,
        ] {
            let material = self.material(handle);
            assert_eq!(&material.cover, cover);
            assert_eq!(material.params.cover, reveal);
        }
    }

    /// 在场那张与它的倒影印的是 `cover`,显影到 `reveal`。
    #[track_caller]
    fn assert_current_shows(
        &self,
        cover: &Handle<Image>,
        reveal: f32,
    ) {
        let current = &self.sleeve.current;
        for handle in [
            &current.slab_material,
            &current.mirror_material,
        ] {
            let material = self.material(handle);
            assert_eq!(&material.cover, cover);
            assert_eq!(material.params.cover, reveal);
        }
    }
}

/// 封套边长占窗口高的一半:相机在 8 远、视野 45°,那个深度上整窗高 6.6274。
#[test]
fn the_slab_is_as_big_as_the_ui_asked() {
    let mut stand = Stand::new();
    stand.quiet(FRAME);
    let stage = stand.at(stand.sleeve.stage);
    assert!((stage.scale - 3.3137).length() < 1e-3);
    let params = stand
        .material(&stand.sleeve.current.slab_material)
        .params;
    assert_eq!(params.scale, stage.scale.x);
}

/// 着色器拿到的地面就是台面上那块地面,拿到的朝向就是封套正面真的朝着的方向;
/// 倒影的朝向是它关于地面的镜像。任一个错了,倒影会画到地面上方或印错面。
#[test]
fn the_shader_is_told_where_the_floor_and_the_front_are() {
    let (mut stand, _) = Stand::showing();
    stand.sleeve.drag(120.0, 60.0, FRAME);
    stand.quiet(FRAME);

    let stage = stand.at(stand.sleeve.stage);
    let slot = &stand.sleeve.current;
    let params = stand.material(&slot.slab_material).params;
    let normal = params.plane.truncate();
    for (x, z) in [(0.0, 0.0), (2.0, -1.0), (-1.5, 3.0)] {
        let on_floor =
            stage.transform_point(Vec3::new(x, FLOOR_Y, z));
        assert!(
            (normal.dot(on_floor) - params.plane.w).abs()
                < 1e-4
        );
    }

    let slab = stand.at(slot.slab);
    let to_world = |local: Vec3| {
        stage.transform_point(slab.transform_point(local))
    };
    let front = (to_world(Vec3::Z) - to_world(Vec3::ZERO))
        .normalize();
    let facing = params.facing.truncate();
    assert!((facing - front).length() < 1e-4);

    let mirrored = stand
        .material(&slot.mirror_material)
        .params
        .facing
        .truncate();
    let reflected =
        front - 2.0 * front.dot(normal) * normal;
    assert!((mirrored - reflected).length() < 1e-4);
}

/// 倒影实体每帧都跟着封套走,两张都是。
#[test]
fn every_reflection_follows_its_slab() {
    let (mut stand, _) = Stand::showing();
    let next = stand.cover();
    stand.sleeve.show(&mut stand.app, next);
    stand.quiet(0.3);
    for slot in
        [&stand.sleeve.current, &stand.sleeve.outgoing]
    {
        let slab = stand.at(slot.slab);
        let reflection = stand.at(slot.mirror);
        assert!(
            (slab.translation.y + reflection.translation.y
                - 2.0 * FLOOR_Y)
                .abs()
                < 1e-5
        );
        assert_eq!(
            slab.translation.x,
            reflection.translation.x
        );
        assert_ne!(slab.translation, Vec3::ZERO);
    }
}

/// 空封套等来封面:原地显影,不起交接,没有东西被甩走。
#[test]
fn the_first_cover_develops_in_place() {
    let mut stand = Stand::new();
    let cover = stand.cover();
    stand.sleeve.show(&mut stand.app, cover.clone());
    stand.quiet(0.07);
    let half = stand
        .material(&stand.sleeve.current.slab_material)
        .params
        .cover;
    assert!(half > 0.0 && half < 1.0, "{half}");
    stand.assert_outgoing_gone();

    stand.quiet(1.0);
    stand.assert_current_shows(&cover, 1.0);
    stand.assert_outgoing_gone();
}

/// 印着一张时又来一张:旧的带着自己的封面退场,新的直接印满;退完藏起来,放掉旧封面。
#[test]
fn a_new_cover_sends_the_old_one_off() {
    let (mut stand, old) = Stand::showing();
    let new = stand.cover();
    stand.sleeve.show(&mut stand.app, new.clone());
    stand.quiet(0.3);
    stand.assert_current_shows(&new, 1.0);
    stand.assert_outgoing_shows(&old, 1.0);

    stand.quiet(1.0);
    stand.assert_current_shows(&new, 1.0);
    stand.assert_outgoing_gone();
}

/// 换歌而新封面还没到:旧的照样退场,落位的是一张空封套。
#[test]
fn clearing_leaves_a_blank_sleeve() {
    let (mut stand, old) = Stand::showing();
    let blank = stand.sleeve.placeholder.clone();
    stand.sleeve.clear(&mut stand.app);
    stand.quiet(0.3);
    stand.assert_current_shows(&blank, 0.0);
    stand.assert_outgoing_shows(&old, 1.0);

    // 已经是空的,再清一次不该又甩一张出去。
    stand.quiet(1.0);
    stand.sleeve.clear(&mut stand.app);
    stand.quiet(FRAME);
    stand.assert_outgoing_gone();
}

/// 不在显示时换的歌直接落到终态:切回来看不到一张早该退场的封套。
#[test]
fn settling_finishes_the_exchange_at_once() {
    let (mut stand, _) = Stand::showing();
    let new = stand.cover();
    stand.sleeve.show(&mut stand.app, new.clone());
    stand.quiet(0.1);
    stand.sleeve.settle(&mut stand.app);
    stand.assert_outgoing_gone();

    stand.quiet(FRAME);
    stand.assert_current_shows(&new, 1.0);
    stand.assert_outgoing_gone();
}

/// 一下底鼓把在场那张往前顶,一下镲片让光泽闪;退场期间不起新的鼓点。
#[test]
fn beats_push_the_sleeve_except_while_it_lands() {
    let (mut stand, _) = Stand::showing();
    let size = |stand: &Stand| {
        stand.at(stand.sleeve.current.slab).scale
    };
    assert_eq!(size(&stand), Vec3::ONE);
    stand.play(FRAME, 1.0, 1.0);
    assert!(size(&stand).x > 1.0);
    let params = stand
        .material(&stand.sleeve.current.slab_material)
        .params;
    assert!(params.spark > 0.0 && params.glow > 0.0);

    stand.quiet(2.0);
    assert_eq!(size(&stand), Vec3::ONE);
    let next = stand.cover();
    stand.sleeve.show(&mut stand.app, next);
    stand.play(FRAME, 1.0, 0.0);
    assert_eq!(size(&stand), Vec3::ONE);
}

/// 拖着就偏过去,松手弹回原位。
#[test]
fn dragging_tilts_and_releasing_returns() {
    let (mut stand, _) = Stand::showing();
    let yaw = |stand: &Stand| {
        stand
            .material(&stand.sleeve.current.slab_material)
            .params
            .tilt
            .x
    };
    let rest = yaw(&stand);
    stand.sleeve.drag(100.0, 0.0, FRAME);
    stand.quiet(FRAME);
    assert!(yaw(&stand) > rest + 0.1);

    stand.sleeve.release();
    stand.quiet(5.0);
    assert!((yaw(&stand) - rest).abs() < 1e-3);
}

/// 换到点云时整座台面藏起来,换回来又露面。
#[test]
fn the_whole_stage_hides_and_returns() {
    let mut stand = Stand::new();
    for (visible, expected) in [
        (false, Visibility::Hidden),
        (true, Visibility::Inherited),
    ] {
        stand.sleeve.set_visible(&mut stand.app, visible);
        assert_eq!(
            stand.visibility(stand.sleeve.stage),
            expected
        );
    }
}

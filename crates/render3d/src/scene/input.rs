//! 指针落到场景上。

use super::Scene;
use crate::effect::Effect;
use crate::seam::Pointer;

impl Scene {
    /// 把这一帧的指针状态变成拖动,交给当前那个效果。
    ///
    /// 指针**按住**时是拖动:点云跟着转、松手后滑行(`cloud::Spin`);封面实物跟着偏、
    /// 松手后弹回原位(`sleeve::motion::Tilt`)。没按住、或指针离开,就是松手。
    pub(crate) fn apply_pointer(
        &mut self,
        pointer: &Pointer,
        delta: f32,
    ) {
        if !pointer.active {
            self.last_pointer = None;
            self.release_pointer(delta);
            return;
        }
        let previous = self.last_pointer;
        self.last_pointer = Some((pointer.x, pointer.y));

        if !pointer.down {
            self.release_pointer(delta);
            return;
        }
        // 拖动量按**物理像素**算,不然同一段手势在不同窗口大小下转得不一样多。
        // 刚按下那一帧没有上一点可减:点云什么也不做,封面实物记一笔「按住了」,
        // 弹簧这一帧起就不再往回拉。
        let (dx, dy) =
            previous.map_or((0.0, 0.0), |(px, py)| {
                (
                    (pointer.x - px) * self.size.0 as f32,
                    (pointer.y - py) * self.size.1 as f32,
                )
            });
        match self.effect {
            Effect::Sleeve => {
                self.sleeve.drag(dx, dy, delta)
            }
            Effect::Cloud => {
                if previous.is_some() {
                    self.spin.drag(dx, dy, delta);
                }
            }
        }
    }

    /// 没在拖:点云按惯性滑,封面实物交给弹簧。
    fn release_pointer(&mut self, delta: f32) {
        match self.effect {
            Effect::Sleeve => self.sleeve.release(),
            Effect::Cloud => self.spin.coast(delta),
        }
    }
}

//! 指针落到场景上。

use super::Scene;
use crate::seam::Pointer;

impl Scene {
    /// 把这一帧的指针状态变成拖动:按住时封套跟着偏,松手后弹回原位
    /// (`sleeve::motion::Tilt`)。没按住、或指针离开,就是松手。
    pub(crate) fn apply_pointer(
        &mut self,
        pointer: &Pointer,
        delta: f32,
    ) {
        match self.drag.pull(pointer, self.size) {
            Some((dx, dy)) => {
                self.sleeve.drag(dx, dy, delta);
            }
            None => self.sleeve.release(),
        }
    }
}

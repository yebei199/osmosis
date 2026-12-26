//! 指针在画面上拖了多少。封面实物与化字都用它,拖动之后怎么动由各自定。

use crate::seam::Pointer;

/// 跟着指针走,记得它上一帧在哪。
#[derive(Default)]
pub(crate) struct Drag {
    last: Option<(f32, f32)>,
}

impl Drag {
    /// 这一帧拖了多少个物理像素;没按住、或指针不在画面里是 `None`,就是松手。
    ///
    /// 按**物理像素**算,不然同一段手势在不同窗口大小下转得不一样多。
    /// 刚按下那一帧没有上一点可减,是 `(0, 0)`:按住了,还没拖。
    pub(crate) fn pull(
        &mut self,
        pointer: &Pointer,
        (width, height): (u32, u32),
    ) -> Option<(f32, f32)> {
        let at = (pointer.x, pointer.y);
        let from = std::mem::replace(
            &mut self.last,
            pointer.active.then_some(at),
        )
        .unwrap_or(at);
        (pointer.active && pointer.down).then_some((
            (at.0 - from.0) * width as f32,
            (at.1 - from.1) * height as f32,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (u32, u32) = (1000, 500);

    fn at(x: f32, y: f32) -> Pointer {
        Pointer {
            x,
            y,
            down: true,
            active: true,
        }
    }

    fn assert_near(
        pulled: Option<(f32, f32)>,
        (x, y): (f32, f32),
    ) {
        let (dx, dy) = pulled.expect("按着就该是拖动");
        assert!(
            (dx - x).abs() < 1e-3 && (dy - y).abs() < 1e-3,
            "拖了 ({dx}, {dy}),该是 ({x}, {y})"
        );
    }

    /// 拖动按物理像素算;刚按下那一帧还没拖。
    #[test]
    fn a_pull_is_measured_in_pixels() {
        let mut drag = Drag::default();
        assert_near(
            drag.pull(&at(0.2, 0.2), SIZE),
            (0.0, 0.0),
        );
        assert_near(
            drag.pull(&at(0.3, 0.4), SIZE),
            (100.0, 100.0),
        );
    }

    /// 按下之前指针已经在画面里移动:按下那一帧接得上,不从别处跳过来。
    #[test]
    fn hovering_is_not_a_pull() {
        let mut drag = Drag::default();
        let hover = Pointer {
            down: false,
            ..at(0.5, 0.5)
        };
        assert_eq!(drag.pull(&hover, SIZE), None);
        assert_near(
            drag.pull(&at(0.51, 0.5), SIZE),
            (10.0, 0.0),
        );
    }

    /// 离开画面就是松手;从别处回来不算拖了那一大段。
    #[test]
    fn leaving_lets_go() {
        let mut drag = Drag::default();
        drag.pull(&at(0.1, 0.1), SIZE);
        let gone = Pointer {
            active: false,
            ..at(0.9, 0.9)
        };
        assert_eq!(drag.pull(&gone, SIZE), None);
        assert_near(
            drag.pull(&at(0.8, 0.8), SIZE),
            (0.0, 0.0),
        );
    }
}

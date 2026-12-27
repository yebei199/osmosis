use similar_asserts::assert_eq;

use super::*;

/// 有数的一格不动;洞里都在周围那几个数之间,靠哪边就更像哪边。
#[test]
fn holes_take_after_what_surrounds_them() {
    let side = 50;
    let cells: Vec<Option<Dab>> = (0..side * side)
        .map(|at| {
            let x = at % side;
            match x {
                0..15 => Some([0.0, 1.0, 0.2, 0.0]),
                35.. => Some([1.0, 0.0, 0.2, 0.0]),
                _ => None,
            }
        })
        .collect();
    let full = filled(side, &cells);
    for (was, now) in cells.iter().zip(&full) {
        if let Some(was) = was {
            assert_eq!(was, now);
        }
        assert!((0.0..=1.0).contains(&now[0]));
        assert!((now[2] - 0.2).abs() < 1e-5);
    }
    let red = |x: usize| full[25 * side + x][0];
    assert!(red(16) < 0.3, "{}", red(16));
    assert!(red(33) > 0.7, "{}", red(33));
}

#[test]
fn a_blank_sheet_fills_with_nothing() {
    assert_eq!(
        filled(3, &[None; 9]),
        vec![Dab::default(); 9]
    );
}

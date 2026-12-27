use super::Listens;

/// 200 秒的歌,每次给(听了多少毫秒, 几天前)。
fn listens(plays: &[(i64, f64)]) -> Listens {
    Listens {
        listened: plays.iter().map(|play| play.0).collect(),
        lengths: vec![200_000; plays.len()],
        ages: plays.iter().map(|play| play.1).collect(),
        runs: vec![1; plays.len()],
    }
}

/// 听到 45%(90 秒)以上才算听过;开头切掉的再新也不算,取听进去的里最近的一次。
#[test]
fn a_cut_play_does_not_count_as_heard() {
    assert_eq!(
        listens(&[
            (200_000, 10.0),
            (90_000, 3.0),
            (89_999, 0.0),
        ])
        .heard_days(),
        Some(3.0)
    );
    assert_eq!(
        listens(&[(2_000, 0.0), (89_999, 1.0)])
            .heard_days(),
        None
    );
    assert_eq!(listens(&[]).heard_days(), None);
}

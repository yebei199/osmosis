//! 界面上的数怎么写。海报、个人页、已下载用同一种写法。

/// 千分位:`1019` → `1,019`。
pub fn grouped(number: u64) -> String {
    if number < 1000 {
        return number.to_string();
    }
    format!(
        "{},{:03}",
        grouped(number / 1000),
        number % 1000
    )
}

#[cfg(test)]
mod tests {
    use super::grouped;

    #[test]
    fn numbers_are_grouped_by_thousands() {
        for (number, text) in [
            (0, "0"),
            (999, "999"),
            (1_000, "1,000"),
            (1_019, "1,019"),
            (1_234_567, "1,234,567"),
        ] {
            assert_eq!(grouped(number), text);
        }
    }
}

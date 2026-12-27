//! 把别人的响应体整个读进内存,有上限。

/// 没读成的两种情形:太大是对方给的东西不对,断了是这一趟没取成。
#[derive(Debug, PartialEq, Eq)]
pub enum BodyError {
    TooLarge,
    Broken(String),
}

impl std::fmt::Display for BodyError {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        match self {
            Self::TooLarge => f.write_str("响应体超过上限"),
            Self::Broken(why) => f.write_str(why),
        }
    }
}

/// 最多读 `limit` 字节,多一个字节就不要了。
///
/// 按实际收到的数,不信 Content-Length:那是对方自己说的,也可以不给。
pub async fn read_within(
    mut response: reqwest::Response,
    limit: usize,
) -> Result<Vec<u8>, BodyError> {
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|err| BodyError::Broken(err.to_string()))?
    {
        if body.len() + chunk.len() > limit {
            return Err(BodyError::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

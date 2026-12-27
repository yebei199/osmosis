//! 封面的远近图:服务端照封面算好,客户端来取(docs/adr/0047「走进封面」)。

use std::io::Write;
use std::sync::{Arc, Mutex, PoisonError};

use crate::url::encode_component;
use crate::{ApiError, base_url};

/// 服务端眼下忙(503)时给的 code。
const BUSY: &str = "depth_busy";

/// `GET /covers/depth?url=` —— 这张封面的远近图,一张 8 位灰度 PNG,255 最近。
///
/// 算不了的封面服务端答 404;眼下忙答 503,用 [`depth_is_busy`] 认,过一会儿再问。
pub async fn cover_depth(
    url: &str,
) -> Result<Vec<u8>, ApiError> {
    let sink = Sink::default();
    crate::platform::download(
        depth_url(url),
        sink.clone(),
        |_, _| {},
    )
    .await?;
    Ok(sink.take())
}

/// 不是「没有」,只是眼下忙。网关自己答的 503 没有我们的响应体,也算。
pub fn depth_is_busy(error: &ApiError) -> bool {
    match error {
        ApiError::Server { code, .. } => code == BUSY,
        ApiError::Transport(message) => {
            message.starts_with("HTTP 503")
        }
        _ => false,
    }
}

fn depth_url(cover: &str) -> String {
    format!(
        "{}/covers/depth?url={}",
        base_url(),
        encode_component(cover)
    )
}

/// 边收边攒。一张远近图不过几十 KB。
#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Sink {
    fn take(&self) -> Vec<u8> {
        std::mem::take(
            &mut *self
                .0
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        )
    }
}

impl Write for Sink {
    fn write(
        &mut self,
        bytes: &[u8],
    ) -> std::io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 封面地址自己带着查询串,整条转义之后才是一个参数。
    #[test]
    fn the_cover_address_is_one_parameter() {
        let url = depth_url(
            "https://p1.cdn/a b.jpg?param=300&x=1",
        );
        assert!(url.ends_with(
            "/covers/depth?url=https%3A%2F%2Fp1.cdn%2Fa%20b.jpg%3Fparam%3D300%26x%3D1"
        ));
    }

    /// 只有 503 值得再问;没有这张、没登录、断网都不是忙。
    #[test]
    fn only_a_503_means_busy() {
        let said = |status, body: &str| {
            depth_is_busy(&crate::server_error(
                status, body,
            ))
        };
        assert!(said(
            503,
            r#"{"code":"depth_busy","message":"忙"}"#
        ));
        assert!(said(503, "<html>busy</html>"));
        assert!(!said(
            404,
            r#"{"code":"not_found","message":"没有"}"#
        ));
        assert!(!said(502, "<html>bad gateway</html>"));
        assert!(!depth_is_busy(&ApiError::Transport(
            "connection refused".to_owned()
        )));
    }

    #[test]
    fn the_sink_keeps_every_byte_in_order() {
        let sink = Sink::default();
        let mut writer = sink.clone();
        writer.write_all(&[1, 2]).expect("写得进");
        writer.write_all(&[3]).expect("写得进");
        assert_eq!(sink.take(), [1, 2, 3]);
    }
}

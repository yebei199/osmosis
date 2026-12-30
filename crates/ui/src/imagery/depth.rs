//! 封面的远近图:先问磁盘,没有再向服务端要,后台解码。
//!
//! 与曲目缩略图放在同一个有上限的目录里,按封面 URL 存,名字带「-depth」。

use core::time::Duration;

use super::thumbnail;
use crate::viz::DepthMap;

/// 服务端忙时隔多久再问,最多再问几次。
pub const RETRY_AFTER: Duration = Duration::from_secs(4);
pub const RETRIES: u32 = 3;

/// 要一张远近图的结果。
pub enum Found {
    Map(DepthMap),
    /// 服务端眼下忙,过一会儿再问。
    Busy,
    /// 这张没有,或者取不到。
    Missing,
}

pub async fn fetch(cover: &str) -> Found {
    let name = thumbnail::cache_name(cover)
        .map(|name| format!("{name}-depth"));
    let on_disk = name.clone();
    let cached = api::off_thread(move || {
        decode(&api::load_track_artwork(&on_disk?)?)
    })
    .await
    .flatten();
    if let Some(map) = cached {
        return Found::Map(map);
    }

    let bytes = match api::cover_depth(cover).await {
        Ok(bytes) => bytes,
        Err(err) => return refused(&err),
    };
    api::off_thread(move || {
        let map = decode(&bytes)?;
        // 解得开的才存:错误页存下来,以后每次都要白解一遍。
        if let Some(name) = name {
            api::save_track_artwork(&name, &bytes);
        }
        Some(map)
    })
    .await
    .flatten()
    .map_or_else(
        || {
            log::warn!("取到的远近图解不开");
            Found::Missing
        },
        Found::Map,
    )
}

/// 没要到是哪一种:服务端忙的还值得再问。
fn refused(err: &api::ApiError) -> Found {
    log::warn!("取远近图失败: {err}");
    if api::depth_is_busy(err) {
        Found::Busy
    } else {
        Found::Missing
    }
}

fn decode(bytes: &[u8]) -> Option<DepthMap> {
    let grey =
        image::load_from_memory(bytes).ok()?.to_luma8();
    let (width, height) = grey.dimensions();
    Some(DepthMap {
        width,
        height,
        near: grey.into_raw(),
    })
}

#[cfg(test)]
mod tests {
    use similar_asserts::assert_eq;

    use super::*;

    /// 单通道、逐行紧排,数值原样。
    #[test]
    fn a_grey_png_keeps_its_values() {
        let near = vec![0, 128, 255, 7, 8, 9];
        let mut png = std::io::Cursor::new(Vec::new());
        image::GrayImage::from_raw(3, 2, near.clone())
            .expect("六个像素")
            .write_to(&mut png, image::ImageFormat::Png)
            .expect("内存里编 PNG 不该失败");

        let map = decode(png.get_ref()).expect("该解得开");
        assert_eq!((map.width, map.height), (3, 2));
        assert_eq!(map.near, near);
    }

    #[test]
    fn only_a_busy_server_is_asked_again() {
        let said = |code: &str| {
            refused(&api::ApiError::Server {
                code: code.to_owned(),
                message: String::new(),
            })
        };
        assert!(matches!(said("depth_busy"), Found::Busy));
        assert!(matches!(
            said("not_found"),
            Found::Missing
        ));
    }

    #[test]
    fn an_error_page_is_not_a_map() {
        assert!(decode(b"<html>busy</html>").is_none());
    }
}

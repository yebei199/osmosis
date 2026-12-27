//! 一张封面的身份,与怎么把它取来。
//!
//! 客户端给的地址只留下路径,主机和参数都由这里定:谁也没法拿这条路由让服务端去访问别处。

use std::time::Duration;

use reqwest::Url;
use sha2::{Digest, Sha256};

use server::bangdream::is_netease_image_host;
use server::body::{BodyError, read_within};
use server::hex::to_hex;

/// 哪个模型、多大、怎么拉伸算出来的。改了任何一样就换一个名字,旧的图不会再被认作新的。
const RECIPE: &str = "dav2-small-fp32-518";

/// 让网易云缩到 518 以内再给。`x` 是整张缩进去、不裁边,实测 640×420 的图回来是 518×340;
/// `y` 会裁,远近图就和封面对不上了。
const RESIZE: &str = "param=518x518";

/// 一张封面最多多大。518×518 不压缩的 RGBA 是 1.07 MB,给到近两倍。
const MAX_PICTURE: usize = 2 * 1024 * 1024;

/// 取一张封面从头到尾最多多久。
const FETCH_WITHIN: Duration = Duration::from_secs(5);

/// 一张网易云封面。同一张图换了分片主机、协议、尺寸参数,还是同一张。
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Cover {
    path: String,
}

impl Cover {
    /// 不是网易云图片的地址就是 `None`。
    pub(super) fn parse(raw: &str) -> Option<Self> {
        let url = Url::parse(raw).ok()?;
        let ours = matches!(url.scheme(), "http" | "https")
            && url
                .host_str()
                .is_some_and(is_netease_image_host)
            && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none();
        ours.then(|| Self {
            path: url.path().to_owned(),
        })
    }

    /// 它的远近图在对象存储里的键。
    pub(super) fn key(&self) -> String {
        let hash = Sha256::digest(self.path.as_bytes());
        format!("depth/{RECIPE}/{}.png", to_hex(&hash))
    }
}

pub(super) enum Fetched {
    Picture(Vec<u8>),
    /// 大过上限。再取一次还是这么大。
    TooLarge,
    /// 没取到,原因已进日志。下次也许就取到了。
    Failed,
}

/// 封面从哪台主机取。
pub(super) struct Source {
    origin: String,
    http: reqwest::Client,
}

impl Source {
    pub(super) fn netease() -> Self {
        Self::at("https://p1.music.126.net".to_owned())
    }

    /// 测试把它指到本机的假主机。
    pub(super) fn at(origin: String) -> Self {
        let http = reqwest::Client::builder()
            // 跟着跳转走,就又由对方决定访问哪里了
            .redirect(reqwest::redirect::Policy::none())
            .timeout(FETCH_WITHIN)
            .build()
            .expect("HTTP 客户端的参数是写死的");
        Self { origin, http }
    }

    pub(super) async fn fetch(
        &self,
        cover: &Cover,
    ) -> Fetched {
        match self.read(cover).await {
            Ok(picture) => Fetched::Picture(picture),
            Err(BodyError::TooLarge) => {
                tracing::info!(path = %cover.path, "封面太大,不算远近图");
                Fetched::TooLarge
            }
            Err(BodyError::Broken(why)) => {
                tracing::warn!(path = %cover.path, %why, "取不到封面");
                Fetched::Failed
            }
        }
    }

    async fn read(
        &self,
        cover: &Cover,
    ) -> Result<Vec<u8>, BodyError> {
        let url = format!(
            "{}{}?{RESIZE}",
            self.origin, cover.path
        );
        let response =
            self.http.get(url).send().await.map_err(
                |err| BodyError::Broken(err.to_string()),
            )?;
        // 跳转没跟,3xx 也落在这里
        if !response.status().is_success() {
            return Err(BodyError::Broken(format!(
                "上游返回 {}",
                response.status()
            )));
        }
        read_within(response, MAX_PICTURE).await
    }
}

#[cfg(test)]
mod tests {
    use similar_asserts::assert_eq;

    use super::*;

    fn key(url: &str) -> String {
        Cover::parse(url)
            .unwrap_or_else(|| panic!("{url} 该认得"))
            .key()
    }

    /// 能让服务端去访问别处的写法,一个都不认。
    #[test]
    fn only_netease_picture_hosts_are_accepted() {
        for url in [
            "http://127.0.0.1/a.jpg",
            "http://169.254.169.254/latest/meta-data",
            "http://[::1]/a.jpg",
            "http://localhost/a.jpg",
            "https://example.com/p1.music.126.net/a.jpg",
            "https://p1.music.126.net.example.com/a.jpg",
            "https://xp1.music.126.net/a.jpg",
            "https://p.music.126.net/a.jpg",
            "https://m8.music.126.net/a.mp3",
            "https://p1.music.126.net@127.0.0.1/a.jpg",
            "https://user@p1.music.126.net/a.jpg",
            "https://p1.music.126.net:8443/a.jpg",
            "ftp://p1.music.126.net/a.jpg",
            "file:///etc/passwd",
            "p1.music.126.net/a.jpg",
            "",
        ] {
            assert_eq!(Cover::parse(url), None, "{url}");
        }
    }

    #[test]
    fn one_picture_has_one_key() {
        let plain =
            key("https://p1.music.126.net/x==/109.jpg");
        for same in [
            "http://p1.music.126.net/x==/109.jpg",
            "https://p4.music.126.net/x==/109.jpg",
            "https://P2.Music.126.net:443/x==/109.jpg",
            "https://p1.music.126.net/x==/109.jpg?param=300y300",
            "https://p1.music.126.net/x==/109.jpg#top",
        ] {
            assert_eq!(key(same), plain, "{same}");
        }
        assert_ne!(
            key("https://p1.music.126.net/x==/110.jpg"),
            plain
        );
    }

    /// 键里带着模型版本;路径本身不进键,进的是它的哈希(sha256("/a.jpg"))。
    #[test]
    fn the_key_names_the_recipe() {
        assert_eq!(
            key("https://p1.music.126.net/a.jpg"),
            "depth/dav2-small-fp32-518/355f362d5cc8c3151038e56bef082d872da4b38905875fcbd9965f8cce21a37f.png"
        );
    }
}

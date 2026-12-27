//! 失败到 HTTP 响应的映射:上游 gRPC 的,以及自家账号那侧的。
//!
//! HTTP 状态码只做**粗分类**:4xx 是请求方的问题,5xx 是服务端这边的问题。
//! 精确语义交给 [`ErrorDto::code`] —— 客户端按 code 分支,不按状态码。
//! 这样以后细分错误时只需新增 code,不必重排状态码,也就不会破坏老客户端。

use axum::{Json, http::StatusCode};
use contract::ErrorDto;

/// 本服务自己这一侧的失败。
///
/// 与上游 gRPC 那侧同一个思路:类型只说**发生了什么**,状态码与错误码的映射
/// 集中在 [`map_error`] 一处。
#[derive(Debug)]
pub enum AppError {
    /// 邀请码不对。
    BadInvite,
    /// 用户名已被占用。
    UsernameTaken,
    /// 用户名或密码不对。
    ///
    /// **刻意不区分**这两种:分开回答等于把「这个用户名存在」白送给试探的人。
    BadCredentials,
    /// token 不认识,或已被登出。
    BadToken,
    /// 东西不在,或者不归这个账号 ——
    /// **两者故意用同一个变体**:回 403 等于确认了这个 id 存在。
    NotFound,
    /// 平台没有这首的音源,我们也没存到(用户 2026-12-27 定的「暂无音源」)。
    NoSource,
    /// 输入不满足最低要求。
    Invalid(&'static str),
    /// 拿一个过期的版本号去改队列。
    ///
    /// 与 [`Self::Invalid`] 分开:请求本身没毛病,只是有人抢在前面改了 ——
    /// 出路是重读一次当前版本再来,而不是改请求。客户端要按这个 code 分支。
    RevisionConflict,
    /// 一次上传的队列条目超出约定规模([`contract::MAX_QUEUE_ENTRIES`])。
    ///
    /// 明确拒绝而不是截断:截了就是悄悄改掉用户点的那一批是什么
    /// (`docs/adr/0031` 三)。
    QueueTooLarge,
    /// 这个账号的队列数到顶了。
    ///
    /// 与 [`Self::QueueTooLarge`]、与 429 都分开:那两种说的是「这一次太大」
    /// 与「这一阵太密」,等一等或换小一点就好;这一种是**存量**到顶,
    /// 等多久都不会好,客户端不该重试。混成 `rate_limited` 的话,客户端会
    /// 对着一个永久性的拒绝无限退避重试(#109 F-003)。
    QueueQuotaExceeded,
    /// 数据库出错。
    Db(sqlx::Error),
}

impl From<sqlx::Error> for AppError {
    fn from(err: sqlx::Error) -> Self {
        Self::Db(err)
    }
}

/// 失败响应:状态码 + [`ErrorDto`]。
pub type Failure = (StatusCode, Json<ErrorDto>);

/// 401,附一句给人看的说明。
pub fn unauthorized(message: &str) -> Failure {
    (
        StatusCode::UNAUTHORIZED,
        Json(ErrorDto {
            code: "unauthorized".to_owned(),
            message: message.to_owned(),
        }),
    )
}

/// 403,附一句给人看的说明。
///
/// 与 401 分开:401 是"你是谁我不知道",403 是"我知道你是谁,但这条路不通"。
pub fn forbidden(message: &str) -> Failure {
    (
        StatusCode::FORBIDDEN,
        Json(ErrorDto {
            code: "forbidden".to_owned(),
            message: message.to_owned(),
        }),
    )
}

/// 429,请求太密。
///
/// 不说清是哪一道闸、还差多久:那等于告诉打这道闸的人该怎么绕。
pub fn rate_limited() -> Failure {
    (
        StatusCode::TOO_MANY_REQUESTS,
        Json(ErrorDto {
            code: "rate_limited".to_owned(),
            message: "请求太频繁,稍后再试".to_owned(),
        }),
    )
}

/// 把自家的失败翻成一对 (HTTP 状态码, 响应体)。
///
/// 密码错与用户不存在映射到**同一个** code 和同一句话:分开会把
/// 「这个用户名存在」白送给试探的人(见 [`AppError::BadCredentials`])。
pub fn map_error(err: &AppError) -> Failure {
    let (http, code, message) = match err {
        AppError::BadInvite => (
            StatusCode::FORBIDDEN,
            "bad_invite",
            "邀请码不对".to_owned(),
        ),
        AppError::UsernameTaken => (
            StatusCode::CONFLICT,
            "username_taken",
            "用户名已被占用".to_owned(),
        ),
        AppError::BadCredentials => (
            StatusCode::UNAUTHORIZED,
            "bad_credentials",
            "用户名或密码不对".to_owned(),
        ),
        AppError::BadToken => (
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "登录状态已失效".to_owned(),
        ),
        AppError::NotFound => (
            StatusCode::NOT_FOUND,
            "not_found",
            "没有这个东西".to_owned(),
        ),
        AppError::NoSource => (
            StatusCode::NOT_FOUND,
            "no_source",
            "暂无音源".to_owned(),
        ),
        AppError::Invalid(why) => (
            StatusCode::BAD_REQUEST,
            "invalid_argument",
            (*why).to_owned(),
        ),
        AppError::RevisionConflict => (
            StatusCode::CONFLICT,
            "revision_conflict",
            "队列已被改过,请重读当前版本".to_owned(),
        ),
        AppError::QueueQuotaExceeded => (
            StatusCode::CONFLICT,
            "queue_quota_exceeded",
            format!(
                "队列数到上限了(最多 {})",
                crate::store::queue::MAX_QUEUES_PER_ACCOUNT
            ),
        ),
        AppError::QueueTooLarge => (
            StatusCode::PAYLOAD_TOO_LARGE,
            "queue_too_large",
            format!(
                "一次最多 {} 首",
                contract::MAX_QUEUE_ENTRIES
            ),
        ),
        // 数据库出错是本服务这边的问题,细节只进日志 ——
        // 原样抛出去可能带上连接串,而客户端拿它也没办法。
        AppError::Db(err) => {
            tracing::error!(%err, "数据库操作失败");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "内部错误".to_owned(),
            )
        }
    };

    (
        http,
        Json(ErrorDto {
            code: code.to_owned(),
            message,
        }),
    )
}

/// 把上游的 gRPC 失败翻成一对 (HTTP 状态码, 响应体)。
pub fn map_status(
    status: &tonic::Status,
) -> (StatusCode, ErrorDto) {
    let (http, code) = match status.code() {
        // 连不上 bang-dream:它没起来,或者地址配错了。
        tonic::Code::Unavailable => (
            StatusCode::BAD_GATEWAY,
            "upstream_unreachable",
        ),
        // 网易云那边没登录。客户端见到这个 code 应提示去扫码,
        // 而不是重试 —— 重试一万次也不会自己登上。
        tonic::Code::Unauthenticated => (
            StatusCode::SERVICE_UNAVAILABLE,
            "netease_not_logged_in",
        ),
        tonic::Code::NotFound => {
            (StatusCode::NOT_FOUND, "not_found")
        }
        tonic::Code::InvalidArgument => {
            (StatusCode::BAD_REQUEST, "invalid_argument")
        }
        // 兜底也算上游的错:本服务只是转发,自己没有失败的余地。
        _ => (StatusCode::BAD_GATEWAY, "upstream_failed"),
    };

    (
        http,
        ErrorDto {
            code: code.to_owned(),
            message: status.message().to_owned(),
        },
    )
}

#[cfg(test)]
mod tests {
    use similar_asserts::assert_eq;
    use tonic::{Code, Status};

    use super::*;

    /// bang-dream 进程没起来 → 502。故障在上游,不是本服务内部出错,
    /// 用 500 会让客户端和日志都指错方向。
    #[test]
    fn unavailable_maps_to_502() {
        let (code, body) = map_status(
            &Status::unavailable("connection refused"),
        );

        assert_eq!(code, StatusCode::BAD_GATEWAY);
        assert_eq!(body.code, "upstream_unreachable");
    }

    /// 网易云未登录 → 503:本服务暂时干不了这活。
    /// 不用 401 —— 401 会被理解成「这台设备要登录」,而设备本来就没有认证(ADR 0009)。
    #[test]
    fn unauthenticated_maps_to_503() {
        let (code, body) = map_status(
            &Status::unauthenticated("not logged in"),
        );

        assert_eq!(code, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body.code, "netease_not_logged_in");
    }

    /// 歌曲不存在 → 404,原样传递上游的判断。
    #[test]
    fn not_found_maps_to_404() {
        let (code, body) =
            map_status(&Status::not_found("no such track"));

        assert_eq!(code, StatusCode::NOT_FOUND);
        assert_eq!(body.code, "not_found");
    }

    /// 参数不合法 → 400。这是唯一由请求方负责的一类,必须落在 4xx。
    #[test]
    fn invalid_argument_maps_to_400() {
        let (code, body) = map_status(
            &Status::invalid_argument("empty keyword"),
        );

        assert_eq!(code, StatusCode::BAD_REQUEST);
        assert_eq!(body.code, "invalid_argument");
    }

    /// 没有专门映射的 gRPC 码走兜底 502,不静默吞掉也不猜语义。
    #[test]
    fn unmapped_status_falls_back_to_502() {
        let (code, body) = map_status(&Status::new(
            Code::ResourceExhausted,
            "rate limited",
        ));

        assert_eq!(code, StatusCode::BAD_GATEWAY);
        assert_eq!(body.code, "upstream_failed");
    }

    /// 上游给的说明要带到响应体里 —— 但只给人看。
    /// 客户端做分支判断只许用 `code`,`message` 的措辞不属于契约。
    #[test]
    fn error_body_carries_stable_code() {
        let (_, body) = map_status(&Status::unavailable(
            "connection refused",
        ));

        assert_eq!(body.code, "upstream_unreachable");
        assert!(
            body.message.contains("connection refused")
        );
    }
}

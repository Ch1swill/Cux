//! HTTP surface of the Cux executable. Keep the upstream router usable by library consumers.
use axum::{Extension, Router, extract::Request, http::StatusCode, middleware, response::Response};

#[derive(Clone, Copy)]
pub(crate) struct Cux;

pub fn cux_app_with_state(state: super::AppState) -> Router {
    super::app_with_state(state.with_cux_tasks())
        .layer(Extension(Cux))
        .layer(middleware::from_fn(filter_routes))
}

fn under(path: &str, prefix: &str) -> bool {
    path == prefix
        || path
            .strip_prefix(prefix)
            .is_some_and(|tail| tail.starts_with('/'))
}

fn enabled(path: &str) -> bool {
    if under(path, "/api/v1/admin/notification-destinations")
        && path.split('/').any(|part| part == "wecom-callback")
    {
        return false;
    }
    if under(path, "/api/v1/items")
        && (path.ends_with("/download") || path.split('/').nth(5) == Some("danmaku"))
    {
        return false;
    }
    if under(path, "/api/v1/admin/items") || under(path, "/api/v1/admin/libraries") {
        let action = path.split('/').nth(6);
        if matches!(action, Some("danmaku" | "chapter-detection")) {
            return false;
        }
    }
    if let Some(rest) = path.strip_prefix("/api/hex/users/emby/") {
        return matches!(
            rest.split('/').collect::<Vec<_>>().as_slice(),
            ["groups"]
                | ["groups", _]
                | ["groups", _, "members"]
                | ["groups", _, "members", _]
                | [_, "ip-threshold"]
        );
    }
    // Only expose the embedded services used by playback, user groups and diagnostics.
    if under(path, "/api/hex") {
        return [
            "/api/hex/users/emby",
            "/api/hex/playback/direct-cache",
            "/api/hex/emby/playback-sessions",
            "/api/hex/emby/event",
            "/api/hex/emby/monitor/status",
            "/api/hex/emby/client-candidates",
            "/api/hex/logs",
            "/api/hex/events",
        ]
        .iter()
        .any(|allowed| under(path, allowed));
    }
    ![
        "/api/v1/admin/danmaku",
        "/api/v1/admin/users/batch/status",
        "/api/v1/admin/chapter-detection-jobs",
        "/api/v1/admin/chapter-sources",
        "/api/v1/auth/invitations",
        "/api/v1/auth/registrations",
        "/api/v1/auth/profile/email-verification",
        "/api/v1/admin/user-invitations",
        "/api/v1/admin/user-registrations",
        "/api/v1/admin/settings/registration",
        "/api/v1/admin/settings/mail",
        "/api/v1/admin/settings/transcoding",
        "/api/v1/admin/transcoding",
    ]
    .iter()
    .any(|removed| under(path, removed))
}

async fn filter_routes(request: Request, next: middleware::Next) -> Result<Response, StatusCode> {
    // Axum strips prefixes before entering nested routers.
    let path = request
        .extensions()
        .get::<axum::extract::OriginalUri>()
        .map_or(request.uri().path(), |original| original.0.path());
    if !enabled(path) {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(next.run(request).await)
}

#[cfg(test)]
mod tests {
    use super::enabled;

    #[test]
    fn cux_limits_extensions_without_blocking_library_clients() {
        for path in [
            "/api/hex/emby/segments",
            "/api/hex/users/emby/groups/1/disabled",
            "/api/hex/users/emby/1/expiry",
            "/api/hex/users/emby/batch-expiry",
            "/api/v1/admin/users/batch/status",
            "/api/v1/admin/libraries/abc/chapter-detection",
            "/api/v1/admin/items/abc/danmaku/search",
            "/api/v1/admin/danmaku/match-jobs",
            "/api/v1/items/abc/danmaku/raw",
            "/api/v1/items/abc/download",
            "/api/hex/subscriptions/prepare",
            "/api/hex/subscription-rules",
            "/api/v1/admin/notification-destinations/1/wecom-callback/sync-menu",
            "/api/hex/config",
            "/api/hex/115",
            "/api/hex/share-transfer",
            "/api/hex/emby/invites",
            "/api/hex/media-requests",
            "/api/hex/plugins/packages",
            "/api/v1/auth/invitations/accept",
            "/api/v1/auth/registrations",
            "/api/v1/auth/registrations/verify-email",
            "/api/v1/admin/user-invitations",
            "/api/v1/admin/user-registrations/1/approve",
            "/api/v1/admin/settings/registration",
            "/api/v1/admin/settings/mail/credentials",
            "/api/v1/admin/settings/transcoding/probe",
        ] {
            assert!(!enabled(path), "{path}");
        }
        for path in [
            "/api/hex/users/emby/groups/1/members",
            "/api/v1/admin/items/abc/subtitles/download",
            "/api/v1/items/abc/stream",
            "/api/v1/auth/login",
            "/api/v1/admin/users",
            "/api/v1/admin/api-tokens",
            "/api/hex/users/emby/groups",
            "/api/hex/playback/direct-cache",
            "/Items/Counts",
            "/emby/Library/Refresh",
            "/emby/Items/1/PlaybackInfo",
        ] {
            assert!(enabled(path), "{path}");
        }
    }
}

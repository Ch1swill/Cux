//! HTTP surface of the Cux executable. Keep the upstream router usable by library consumers.
use axum::{Extension, Router, extract::Request, http::StatusCode, middleware, response::Response};

#[derive(Clone, Copy)]
pub(crate) struct Cux;

pub fn cux_app_with_state(state: super::AppState) -> Router {
    super::app_with_state(state)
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
    // Only expose the embedded services used by playback, user groups and diagnostics.
    if under(path, "/api/hex") {
        return [
            "/api/hex/users/emby",
            "/api/hex/playback/direct-cache",
            "/api/hex/emby/playback-sessions",
            "/api/hex/emby/event",
            "/api/hex/emby/monitor/status",
            "/api/hex/emby/client-candidates",
            "/api/hex/emby/segments",
            "/api/hex/logs",
            "/api/hex/events",
        ]
        .iter()
        .any(|allowed| under(path, allowed));
    }
    ![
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

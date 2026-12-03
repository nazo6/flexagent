//! Web UI session cookie (`fxg_session_hub`).
//!
//! Design: `docs/03-protocol-and-api.md` §3.0.
//!
//! The cookie carries the hub's Web access token, which has no expiry of its
//! own, so the cookie is persisted (`Max-Age`) instead of being a browser
//! session cookie.

/// Session cookie lifetime (30 days).
pub const SESSION_MAX_AGE_SECS: u64 = 30 * 24 * 60 * 60;

/// Session cookie name for the hub Web UI.
pub const SESSION_COOKIE_NAME: &str = "fxg_session_hub";

/// `Set-Cookie` value that persists the Web access token.
pub(crate) fn set_cookie(token: &str) -> String {
    format!(
        "{SESSION_COOKIE_NAME}={token}; HttpOnly; SameSite=Strict; Path=/; Max-Age={SESSION_MAX_AGE_SECS}"
    )
}

/// `Set-Cookie` value that expires the session cookie (`Max-Age=0`).
pub(crate) fn clear_cookie() -> String {
    format!("{SESSION_COOKIE_NAME}=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_cookie_persists_the_token_in_a_restricted_cookie() {
        let cookie = set_cookie("abc");
        assert!(cookie.starts_with("fxg_session_hub=abc;"), "{cookie}");
        assert!(cookie.contains("HttpOnly"), "{cookie}");
        assert!(cookie.contains("SameSite=Strict"), "{cookie}");
        assert!(cookie.contains("Path=/"), "{cookie}");
        assert!(
            cookie.contains(&format!("Max-Age={SESSION_MAX_AGE_SECS}")),
            "{cookie}"
        );
    }

    #[test]
    fn clear_cookie_expires_the_session_cookie() {
        let cookie = clear_cookie();
        assert!(cookie.starts_with("fxg_session_hub=;"), "{cookie}");
        assert!(cookie.contains("Max-Age=0"), "{cookie}");
    }
}

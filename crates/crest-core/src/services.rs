//! Streaming-platform presets and the public OAuth app registrations of
//! Crest Studios.
//!
//! Client IDs of *public* OAuth clients are not secrets (they ship inside
//! every desktop app). Client secrets never belong in this repository.

/// How Crest signs in to a platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OAuthFlow {
    /// Device code grant: the app shows a short code, the user enters it on
    /// the platform's website. No redirect server needed.
    DeviceCode {
        device_url: &'static str,
        token_url: &'static str,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OAuthApp {
    pub client_id: &'static str,
    pub flow: OAuthFlow,
    /// Registered loopback redirect, for a future browser-redirect flow.
    pub redirect_uri: &'static str,
    /// Permissions requested at sign-in.
    pub scopes: &'static [&'static str],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServicePreset {
    pub name: &'static str,
    /// Default ingest server (RTMP).
    pub default_server: &'static str,
    pub oauth: Option<OAuthApp>,
}

/// Twitch, registered in the Twitch developer console as a public client
/// ("Crest Studios", category Broadcaster Suite).
pub const TWITCH: ServicePreset = ServicePreset {
    name: "Twitch",
    default_server: "rtmp://live.twitch.tv/app",
    oauth: Some(OAuthApp {
        client_id: "m98x9ahb866vr1y2hhzju523y3cuat",
        flow: OAuthFlow::DeviceCode {
            device_url: "https://id.twitch.tv/oauth2/device",
            token_url: "https://id.twitch.tv/oauth2/token",
        },
        redirect_uri: "http://localhost:47821/callback",
        // Read the stream key, so the user never has to copy it by hand.
        scopes: &["channel:read:stream_key"],
    }),
};

/// Every preset the stream settings offer, plus "Custom" (no preset).
pub const ALL: &[ServicePreset] = &[TWITCH];

pub fn by_name(name: &str) -> Option<&'static ServicePreset> {
    ALL.iter()
        .find(|s| s.name.eq_ignore_ascii_case(name.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn twitch_preset_is_consistent() {
        let t = by_name("twitch").unwrap();
        let app = t.oauth.unwrap();
        assert_eq!(app.client_id.len(), 30);
        assert!(app.client_id.chars().all(|c| c.is_ascii_alphanumeric()));
        assert!(t.default_server.starts_with("rtmp://"));
        assert!(app.redirect_uri.starts_with("http://localhost:"));
    }
}

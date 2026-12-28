//! Where the app finds the API and the video server.
use url::{Host, Url};

pub const API: &str = "http://localhost:8080";
pub const LIVEKIT: &str = "ws://localhost:7880";

#[derive(Clone, Debug, PartialEq)]
pub struct Addresses {
    pub api: Url,
    pub livekit: Url,
}

impl Addresses {
    /// This PC's services, unless `setting` (the environment, by name) gives others.
    pub fn from_settings(setting: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let read = |name: &str, otherwise: &str, schemes: [&str; 2]| {
            let given = setting(name)
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| otherwise.into());
            Url::parse(given.trim())
                .ok()
                .filter(|url| schemes.contains(&url.scheme()) && url.has_host())
                .ok_or_else(|| format!("{name} must start with {}:// or {}://", schemes[0], schemes[1]))
        };
        Ok(Self {
            api: read("XOVE_API_URL", API, ["http", "https"])?,
            livekit: read("XOVE_LIVEKIT_URL", LIVEKIT, ["ws", "wss"])?,
        })
    }
}

/// The name of the links that open the app of this API, as in `xove://`. The API is told the same one.
pub fn link_of(api: &Url) -> &'static str {
    if is_this_pc(api) {
        "xove-dev"
    } else if api.host_str().is_some_and(|host| host.starts_with("stage.")) {
        "xove-stage"
    } else {
        "xove"
    }
}

/// Whether an address is this PC itself, so nothing sent to it crosses a network.
pub fn is_this_pc(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(name)) => name.eq_ignore_ascii_case("localhost"),
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_settings_it_is_this_pc() {
        let a = Addresses::from_settings(|_| None).unwrap();
        assert_eq!(
            (a.api.as_str(), a.livekit.as_str()),
            ("http://localhost:8080/", "ws://localhost:7880/")
        );
    }

    #[test]
    fn an_empty_setting_counts_as_none() {
        assert_eq!(
            Addresses::from_settings(|_| Some(" ".into())),
            Addresses::from_settings(|_| None)
        );
    }

    #[test]
    fn each_setting_changes_its_own_address() {
        let a = Addresses::from_settings(|n| (n == "XOVE_API_URL").then(|| "https://api.example".into()))
            .unwrap();
        assert_eq!(
            (a.api.as_str(), a.livekit.as_str()),
            ("https://api.example/", "ws://localhost:7880/")
        );
    }

    #[test]
    fn a_wrong_address_names_its_setting() {
        for bad in ["localhost:7880", "http://localhost:7880", "nonsense"] {
            let e = Addresses::from_settings(|n| (n == "XOVE_LIVEKIT_URL").then(|| bad.into())).unwrap_err();
            assert!(
                e.starts_with("XOVE_LIVEKIT_URL must start with ws://"),
                "{bad}: {e}"
            );
        }
    }

    #[test]
    fn each_api_has_its_own_link() {
        for (api, link) in [
            ("http://localhost:8080", "xove-dev"),
            ("https://stage.example", "xove-stage"),
            ("https://example", "xove"),
            ("https://example/stage.", "xove"),
            ("https://backstage.example", "xove"),
        ] {
            assert_eq!(link_of(&Url::parse(api).unwrap()), link, "{api}");
        }
    }

    #[test]
    fn only_loopback_is_this_pc() {
        let this_pc = |u: &str| is_this_pc(&Url::parse(u).unwrap());
        for u in [
            "http://localhost:8080",
            "http://127.0.0.1",
            "http://127.9.9.9",
            "http://[::1]:8080",
        ] {
            assert!(this_pc(u), "{u}");
        }
        for u in [
            "http://192.168.0.4",
            "http://localhost.example",
            "http://127.0.0.1.example",
            "http://[::2]",
        ] {
            assert!(!this_pc(u), "{u}");
        }
    }
}

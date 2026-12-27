//! Where "Find me on" can say a person is. Nothing connects to them: a name there, and maybe a link.
use serde::{Deserialize, Serialize};

/// How many accounts a profile holds, one for each network.
pub const MOST: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Network {
    X,
    Instagram,
    TikTok,
    YouTube,
    Twitch,
    Discord,
    Steam,
    Xbox,
    PlayStation,
    GitHub,
    Reddit,
    Bluesky,
}

impl Network {
    /// In the web app's order.
    pub const ALL: [Self; 12] = [
        Self::X,
        Self::Instagram,
        Self::TikTok,
        Self::YouTube,
        Self::Twitch,
        Self::Discord,
        Self::Steam,
        Self::Xbox,
        Self::PlayStation,
        Self::GitHub,
        Self::Reddit,
        Self::Bluesky,
    ];

    /// As the network writes it.
    pub fn title(self) -> &'static str {
        match self {
            Self::X => "X",
            Self::Instagram => "Instagram",
            Self::TikTok => "TikTok",
            Self::YouTube => "YouTube",
            Self::Twitch => "Twitch",
            Self::Discord => "Discord",
            Self::Steam => "Steam",
            Self::Xbox => "Xbox",
            Self::PlayStation => "PlayStation",
            Self::GitHub => "GitHub",
            Self::Reddit => "Reddit",
            Self::Bluesky => "Bluesky",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub network: Network,
    /// The person's name there.
    pub handle: String,
    pub url: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_goes_to_the_api_by_its_name_in_capitals() {
        for network in Network::ALL {
            let sent = serde_json::to_value(network).unwrap();
            assert_eq!(sent, network.title().to_uppercase());
            assert_eq!(serde_json::from_value::<Network>(sent).unwrap(), network);
        }
    }
}

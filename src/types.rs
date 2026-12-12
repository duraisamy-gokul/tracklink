use std::borrow::Cow;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::constants::{CUSTOM_EVENT_NAME_MAX_BYTES, CUSTOM_EVENT_PREFIX};
use crate::error::{Result, TrackError};

pub type Meta = serde_json::Map<String, serde_json::Value>;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Utm {
    pub source: Option<String>,
    pub medium: Option<String>,
    pub campaign: Option<String>,
    pub content: Option<String>,
    pub term: Option<String>,
}

impl Utm {
    pub fn to_query_pairs(&self) -> Vec<(&'static str, &str)> {
        [
            ("utm_source", &self.source),
            ("utm_medium", &self.medium),
            ("utm_campaign", &self.campaign),
            ("utm_content", &self.content),
            ("utm_term", &self.term),
        ]
        .into_iter()
        .filter_map(|(key, value)| value.as_deref().map(|value| (key, value)))
        .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewLink {
    pub product: String,
    pub generator_id: String,
    pub utm: Utm,
    pub meta: Meta,
}

impl NewLink {
    pub fn new(product: impl Into<String>, generator_id: impl Into<String>) -> Self {
        Self {
            product: product.into(),
            generator_id: generator_id.into(),
            utm: Utm::default(),
            meta: Meta::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Link {
    pub code: String,
    pub product: String,
    pub generator_id: String,
    pub utm: Utm,
    pub meta: Meta,
    pub created_at: SystemTime,
    pub disabled: bool,
}

impl Link {
    pub fn target(&self) -> Target {
        Target {
            code: self.code.clone(),
            product: self.product.clone(),
            utm: self.utm.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
    pub code: String,
    pub product: String,
    pub utm: Utm,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EventKind {
    Created,
    Clicked,
    Downloaded,
    DemoInstalled,
    LiveActivated,
    Custom(String),
}

impl EventKind {
    pub fn custom(name: impl Into<String>) -> Result<Self> {
        let name = name.into();
        if is_valid_custom_name(&name) {
            Ok(Self::Custom(name))
        } else {
            Err(TrackError::InvalidInput("event_kind"))
        }
    }

    pub fn wire_name(&self) -> Cow<'static, str> {
        match self {
            Self::Created => Cow::Borrowed("created"),
            Self::Clicked => Cow::Borrowed("clicked"),
            Self::Downloaded => Cow::Borrowed("downloaded"),
            Self::DemoInstalled => Cow::Borrowed("demo_installed"),
            Self::LiveActivated => Cow::Borrowed("live_activated"),
            Self::Custom(name) => Cow::Owned(format!("{CUSTOM_EVENT_PREFIX}{name}")),
        }
    }

    pub fn from_wire(wire: &str) -> Option<Self> {
        match wire {
            "created" => Some(Self::Created),
            "clicked" => Some(Self::Clicked),
            "downloaded" => Some(Self::Downloaded),
            "demo_installed" => Some(Self::DemoInstalled),
            "live_activated" => Some(Self::LiveActivated),
            other => other
                .strip_prefix(CUSTOM_EVENT_PREFIX)
                .filter(|name| is_valid_custom_name(name))
                .map(|name| Self::Custom(name.to_owned())),
        }
    }
}

fn is_valid_custom_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= CUSTOM_EVENT_NAME_MAX_BYTES
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_pairs_skip_missing_values_in_canonical_order() {
        let utm = Utm {
            source: Some("chat".into()),
            campaign: Some("launch".into()),
            term: Some("t".into()),
            ..Utm::default()
        };
        assert_eq!(
            utm.to_query_pairs(),
            vec![
                ("utm_source", "chat"),
                ("utm_campaign", "launch"),
                ("utm_term", "t")
            ]
        );
        assert!(Utm::default().to_query_pairs().is_empty());
    }

    #[test]
    fn new_link_starts_with_empty_utm_and_meta() {
        let link = NewLink::new("product-a", "gen-1");
        assert_eq!(link.product, "product-a");
        assert_eq!(link.generator_id, "gen-1");
        assert_eq!(link.utm, Utm::default());
        assert!(link.meta.is_empty());
    }

    #[test]
    fn link_target_copies_routing_fields() {
        let link = Link {
            code: "abc1234".into(),
            product: "product-a".into(),
            generator_id: "gen-1".into(),
            utm: Utm {
                source: Some("chat".into()),
                ..Utm::default()
            },
            meta: Meta::new(),
            created_at: SystemTime::UNIX_EPOCH,
            disabled: false,
        };
        assert_eq!(
            link.target(),
            Target {
                code: "abc1234".into(),
                product: "product-a".into(),
                utm: link.utm.clone(),
            }
        );
    }

    #[test]
    fn built_in_kinds_round_trip_through_wire_names() {
        let kinds = [
            EventKind::Created,
            EventKind::Clicked,
            EventKind::Downloaded,
            EventKind::DemoInstalled,
            EventKind::LiveActivated,
            EventKind::custom("shared_link").unwrap(),
        ];
        for kind in kinds {
            assert_eq!(EventKind::from_wire(&kind.wire_name()), Some(kind));
        }
    }

    #[test]
    fn custom_names_are_prefixed_and_cannot_collide_with_built_ins() {
        let kind = EventKind::custom("clicked").unwrap();
        assert_eq!(kind.wire_name(), "custom:clicked");
        assert_ne!(
            EventKind::from_wire("custom:clicked"),
            Some(EventKind::Clicked)
        );
    }

    #[test]
    fn custom_rejects_invalid_names() {
        for name in ["", "Upper", "has space", "dash-ed", &"a".repeat(65)] {
            assert!(matches!(
                EventKind::custom(name),
                Err(TrackError::InvalidInput("event_kind"))
            ));
        }
        assert!(EventKind::custom("a".repeat(64)).is_ok());
    }

    #[test]
    fn from_wire_rejects_unknown_values() {
        assert_eq!(EventKind::from_wire("unknown"), None);
        assert_eq!(EventKind::from_wire("custom:"), None);
        assert_eq!(EventKind::from_wire("custom:Bad"), None);
    }
}

use sqlx::AnyPool;

use crate::codec;
use crate::config::Config;
use crate::constants::{EMPTY_META, MAX_FIELD_BYTES, MAX_META_BYTES};
use crate::db::{self, EventRecord};
use crate::error::{Result, TrackError};
use crate::helpers::clock;
use crate::types::{EventKind, Link, Meta, NewLink, Target, Utm};

#[derive(Debug, Clone)]
pub struct TrackService {
    pool: AnyPool,
    config: Config,
}

impl TrackService {
    pub async fn connect(config: Config) -> Result<Self> {
        config.validate()?;
        let pool = db::connect(&config).await?;
        Ok(Self { pool, config })
    }

    pub async fn connect_dev(database_url: impl Into<String>) -> Result<Self> {
        Self::connect(Config::new(database_url)).await
    }

    pub async fn create_link(&self, new: NewLink) -> Result<Link> {
        validate_new_link(&new)?;
        let meta_json = serialize_meta(&new.meta)?;
        let created_at = clock::from_millis(clock::now_millis());

        for _ in 0..self.config.code_insert_attempts {
            let link = Link {
                code: codec::short_code(self.config.code_length)?,
                product: new.product.clone(),
                generator_id: new.generator_id.clone(),
                utm: new.utm.clone(),
                meta: new.meta.clone(),
                created_at,
                disabled: false,
            };

            let mut tx = self.pool.begin().await?;
            match db::insert_link(&mut tx, &link, &meta_json).await {
                Ok(()) => {}
                Err(error) if db::is_unique_violation(&error) => continue,
                Err(error) => return Err(error.into()),
            }
            let event_id = codec::event_id()?;
            db::insert_event(
                &mut tx,
                &EventRecord {
                    id: &event_id,
                    link_code: &link.code,
                    token_hash: None,
                    kind: &EventKind::Created.wire_name(),
                    meta_json: EMPTY_META,
                    created_at: clock::to_millis(created_at),
                },
            )
            .await?;
            tx.commit().await?;
            return Ok(link);
        }

        Err(TrackError::CodeSpaceExhausted)
    }

    pub async fn link(&self, code: &str) -> Result<Link> {
        let mut conn = self.pool.acquire().await?;
        db::find_link(&mut conn, code)
            .await?
            .ok_or(TrackError::LinkNotFound)
    }

    pub async fn resolve(&self, code: &str) -> Result<Target> {
        let mut conn = self.pool.acquire().await?;
        let link = db::find_link(&mut conn, code)
            .await?
            .ok_or(TrackError::LinkNotFound)?;
        if link.disabled {
            return Err(TrackError::LinkDisabled);
        }
        let event_id = codec::event_id()?;
        db::insert_event(
            &mut conn,
            &EventRecord {
                id: &event_id,
                link_code: &link.code,
                token_hash: None,
                kind: &EventKind::Clicked.wire_name(),
                meta_json: EMPTY_META,
                created_at: clock::now_millis(),
            },
        )
        .await?;
        Ok(link.target())
    }

    pub async fn set_link_disabled(&self, code: &str, disabled: bool) -> Result<()> {
        let mut conn = self.pool.acquire().await?;
        if db::set_link_disabled(&mut conn, code, disabled).await? {
            Ok(())
        } else {
            Err(TrackError::LinkNotFound)
        }
    }
}

fn validate_new_link(new: &NewLink) -> Result<()> {
    require_text(&new.product, "product")?;
    require_text(&new.generator_id, "generator_id")?;
    validate_utm(&new.utm)
}

fn validate_utm(utm: &Utm) -> Result<()> {
    let fields = [
        (&utm.source, "utm_source"),
        (&utm.medium, "utm_medium"),
        (&utm.campaign, "utm_campaign"),
        (&utm.content, "utm_content"),
        (&utm.term, "utm_term"),
    ];
    for (value, field) in fields {
        if let Some(value) = value {
            require_text(value, field)?;
        }
    }
    Ok(())
}

fn require_text(value: &str, field: &'static str) -> Result<()> {
    if value.trim().is_empty() || value.len() > MAX_FIELD_BYTES {
        Err(TrackError::InvalidInput(field))
    } else {
        Ok(())
    }
}

fn serialize_meta(meta: &Meta) -> Result<String> {
    let json = serde_json::to_string(meta)?;
    if json.len() > MAX_META_BYTES {
        Err(TrackError::InvalidInput("meta"))
    } else {
        Ok(json)
    }
}

#[cfg(test)]
mod tests {
    use sqlx::Row;

    use super::*;

    async fn service() -> TrackService {
        TrackService::connect_dev("sqlite::memory:").await.unwrap()
    }

    async fn event_kinds(service: &TrackService, code: &str) -> Vec<String> {
        let mut kinds: Vec<String> =
            sqlx::query("SELECT kind FROM tracklink_events WHERE link_code = $1")
                .bind(code)
                .fetch_all(&service.pool)
                .await
                .unwrap()
                .iter()
                .map(|row| row.try_get::<String, _>("kind").unwrap())
                .collect();
        kinds.sort();
        kinds
    }

    fn campaign_link() -> NewLink {
        let mut new = NewLink::new("product-a", "gen-1");
        new.utm = Utm {
            source: Some("chat".into()),
            campaign: Some("launch".into()),
            ..Utm::default()
        };
        new.meta.insert("channel".into(), "partner".into());
        new
    }

    #[tokio::test]
    async fn connect_rejects_invalid_config() {
        let mut config = Config::new("sqlite::memory:");
        config.code_length = 1;
        assert!(matches!(
            TrackService::connect(config).await,
            Err(TrackError::InvalidInput("code_length"))
        ));
    }

    #[tokio::test]
    async fn schema_creation_is_idempotent_and_keeps_data() {
        let service = service().await;
        let link = service.create_link(campaign_link()).await.unwrap();
        db::create_schema(&service.pool).await.unwrap();
        assert_eq!(service.link(&link.code).await.unwrap(), link);
    }

    #[tokio::test]
    async fn create_link_stores_and_returns_the_link() {
        let service = service().await;
        let link = service.create_link(campaign_link()).await.unwrap();

        assert_eq!(link.code.len(), 7);
        assert_eq!(link.product, "product-a");
        assert_eq!(link.generator_id, "gen-1");
        assert_eq!(link.utm.campaign.as_deref(), Some("launch"));
        assert!(!link.disabled);
        assert_eq!(service.link(&link.code).await.unwrap(), link);
    }

    #[tokio::test]
    async fn create_link_records_a_created_event() {
        let service = service().await;
        let link = service.create_link(campaign_link()).await.unwrap();
        assert_eq!(event_kinds(&service, &link.code).await, vec!["created"]);
    }

    #[tokio::test]
    async fn create_link_uses_configured_code_length() {
        let mut config = Config::new("sqlite::memory:");
        config.code_length = 12;
        let service = TrackService::connect(config).await.unwrap();
        let link = service.create_link(campaign_link()).await.unwrap();
        assert_eq!(link.code.len(), 12);
    }

    type Mutation = fn(&mut NewLink, &str);

    #[tokio::test]
    async fn create_link_rejects_invalid_input() {
        let service = service().await;
        let too_long = "x".repeat(MAX_FIELD_BYTES + 1);
        let cases: [(Mutation, &str); 4] = [
            (|n, _| n.product = " ".into(), "product"),
            (|n, _| n.generator_id = String::new(), "generator_id"),
            (|n, long| n.utm.term = Some(long.into()), "utm_term"),
            (
                |n, long| {
                    n.meta.insert("blob".into(), long.repeat(20).into());
                },
                "meta",
            ),
        ];
        for (mutate, field) in cases {
            let mut new = campaign_link();
            mutate(&mut new, &too_long);
            assert!(matches!(
                service.create_link(new).await,
                Err(TrackError::InvalidInput(f)) if f == field
            ));
        }
    }

    #[tokio::test]
    async fn duplicate_code_is_reported_as_unique_violation() {
        let service = service().await;
        let link = service.create_link(campaign_link()).await.unwrap();
        let mut conn = service.pool.acquire().await.unwrap();
        let error = db::insert_link(&mut conn, &link, EMPTY_META)
            .await
            .unwrap_err();
        assert!(db::is_unique_violation(&error));
    }

    #[tokio::test]
    async fn resolve_returns_target_and_records_each_click() {
        let service = service().await;
        let link = service.create_link(campaign_link()).await.unwrap();

        let target = service.resolve(&link.code).await.unwrap();
        service.resolve(&link.code).await.unwrap();

        assert_eq!(target, link.target());
        assert_eq!(
            event_kinds(&service, &link.code).await,
            vec!["clicked", "clicked", "created"]
        );
    }

    #[tokio::test]
    async fn resolve_unknown_code_is_not_found() {
        let service = service().await;
        assert!(matches!(
            service.resolve("missing").await,
            Err(TrackError::LinkNotFound)
        ));
    }

    #[tokio::test]
    async fn disabled_link_does_not_resolve_or_record_a_click() {
        let service = service().await;
        let link = service.create_link(campaign_link()).await.unwrap();

        service.set_link_disabled(&link.code, true).await.unwrap();
        assert!(service.link(&link.code).await.unwrap().disabled);
        assert!(matches!(
            service.resolve(&link.code).await,
            Err(TrackError::LinkDisabled)
        ));
        assert_eq!(event_kinds(&service, &link.code).await, vec!["created"]);

        service.set_link_disabled(&link.code, false).await.unwrap();
        assert!(service.resolve(&link.code).await.is_ok());
    }

    #[tokio::test]
    async fn link_and_set_link_disabled_report_unknown_codes() {
        let service = service().await;
        assert!(matches!(
            service.link("missing").await,
            Err(TrackError::LinkNotFound)
        ));
        assert!(matches!(
            service.set_link_disabled("missing", true).await,
            Err(TrackError::LinkNotFound)
        ));
    }
}

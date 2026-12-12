use sqlx::any::{install_default_drivers, AnyPoolOptions, AnyRow};
use sqlx::{AnyConnection, AnyPool, Row};

use crate::config::Config;
use crate::error::Result;
use crate::helpers::clock;
use crate::types::{Link, Meta, Utm};

const SCHEMA: [&str; 6] = [
    "CREATE TABLE IF NOT EXISTS tracklink_links (
        code          TEXT    PRIMARY KEY,
        product       TEXT    NOT NULL,
        generator_id  TEXT    NOT NULL,
        utm_source    TEXT,
        utm_medium    TEXT,
        utm_campaign  TEXT,
        utm_content   TEXT,
        utm_term      TEXT,
        meta          TEXT    NOT NULL DEFAULT '{}',
        created_at    BIGINT  NOT NULL,
        disabled      BIGINT  NOT NULL DEFAULT 0
    )",
    "CREATE INDEX IF NOT EXISTS tracklink_links_generator
        ON tracklink_links (generator_id, created_at)",
    "CREATE TABLE IF NOT EXISTS tracklink_tokens (
        token_hash    TEXT    PRIMARY KEY,
        link_code     TEXT    NOT NULL REFERENCES tracklink_links (code),
        issued_at     BIGINT  NOT NULL,
        consumed_at   BIGINT
    )",
    "CREATE INDEX IF NOT EXISTS tracklink_tokens_link
        ON tracklink_tokens (link_code)",
    "CREATE TABLE IF NOT EXISTS tracklink_events (
        id            TEXT    PRIMARY KEY,
        link_code     TEXT    NOT NULL REFERENCES tracklink_links (code),
        token_hash    TEXT,
        kind          TEXT    NOT NULL,
        meta          TEXT    NOT NULL DEFAULT '{}',
        created_at    BIGINT  NOT NULL
    )",
    "CREATE INDEX IF NOT EXISTS tracklink_events_funnel
        ON tracklink_events (link_code, kind, created_at)",
];

macro_rules! link_columns {
    () => {
        "code, product, generator_id, utm_source, utm_medium, utm_campaign, \
         utm_content, utm_term, meta, created_at, disabled"
    };
}

const INSERT_LINK: &str = concat!(
    "INSERT INTO tracklink_links (",
    link_columns!(),
    ") VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)"
);

const SELECT_LINK: &str = concat!(
    "SELECT ",
    link_columns!(),
    " FROM tracklink_links WHERE code = $1"
);

pub(crate) struct EventRecord<'a> {
    pub id: &'a str,
    pub link_code: &'a str,
    pub token_hash: Option<&'a str>,
    pub kind: &'a str,
    pub meta_json: &'a str,
    pub created_at: i64,
}

pub(crate) async fn connect(config: &Config) -> Result<AnyPool> {
    install_default_drivers();
    let options = if config.is_in_memory() {
        AnyPoolOptions::new()
            .min_connections(1)
            .max_connections(1)
            .idle_timeout(None)
            .max_lifetime(None)
    } else {
        AnyPoolOptions::new().max_connections(config.max_connections)
    };
    let pool = options.connect(&config.database_url).await?;
    create_schema(&pool).await?;
    Ok(pool)
}

pub(crate) async fn create_schema(pool: &AnyPool) -> Result<()> {
    for statement in SCHEMA {
        sqlx::query(statement).execute(pool).await?;
    }
    Ok(())
}

pub(crate) async fn insert_link(
    conn: &mut AnyConnection,
    link: &Link,
    meta_json: &str,
) -> sqlx::Result<()> {
    sqlx::query(INSERT_LINK)
        .bind(&link.code)
        .bind(&link.product)
        .bind(&link.generator_id)
        .bind(&link.utm.source)
        .bind(&link.utm.medium)
        .bind(&link.utm.campaign)
        .bind(&link.utm.content)
        .bind(&link.utm.term)
        .bind(meta_json)
        .bind(clock::to_millis(link.created_at))
        .bind(i64::from(link.disabled))
        .execute(conn)
        .await?;
    Ok(())
}

pub(crate) async fn find_link(conn: &mut AnyConnection, code: &str) -> Result<Option<Link>> {
    let row = sqlx::query(SELECT_LINK)
        .bind(code)
        .fetch_optional(conn)
        .await?;
    row.as_ref().map(link_from_row).transpose()
}

pub(crate) async fn set_link_disabled(
    conn: &mut AnyConnection,
    code: &str,
    disabled: bool,
) -> sqlx::Result<bool> {
    let result = sqlx::query("UPDATE tracklink_links SET disabled = $1 WHERE code = $2")
        .bind(i64::from(disabled))
        .bind(code)
        .execute(conn)
        .await?;
    Ok(result.rows_affected() > 0)
}

pub(crate) async fn insert_event(
    conn: &mut AnyConnection,
    event: &EventRecord<'_>,
) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO tracklink_events (id, link_code, token_hash, kind, meta, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(event.id)
    .bind(event.link_code)
    .bind(event.token_hash)
    .bind(event.kind)
    .bind(event.meta_json)
    .bind(event.created_at)
    .execute(conn)
    .await?;
    Ok(())
}

fn link_from_row(row: &AnyRow) -> Result<Link> {
    let meta: Meta = serde_json::from_str(&row.try_get::<String, _>("meta")?)?;
    Ok(Link {
        code: row.try_get("code")?,
        product: row.try_get("product")?,
        generator_id: row.try_get("generator_id")?,
        utm: Utm {
            source: row.try_get("utm_source")?,
            medium: row.try_get("utm_medium")?,
            campaign: row.try_get("utm_campaign")?,
            content: row.try_get("utm_content")?,
            term: row.try_get("utm_term")?,
        },
        meta,
        created_at: clock::from_millis(row.try_get("created_at")?),
        disabled: row.try_get::<i64, _>("disabled")? != 0,
    })
}

pub(crate) fn is_unique_violation(error: &sqlx::Error) -> bool {
    matches!(error, sqlx::Error::Database(db) if db.is_unique_violation())
}

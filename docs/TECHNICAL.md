# tracklink — technical design

**Status:** draft · **Tracks:** [PLAN.md](PLAN.md) · **Last updated:** 2026-12-12

PLAN.md says *what* tracklink is and in what order it gets built. This document says *how*:
module layout, types, schema, the exact semantics of every operation, the attribution
state machine, analytics queries, error model, privacy mechanics and test strategy. Where
this doc pins down something PLAN.md left open, it is called out in
[§13 Decisions and deltas](#13-decisions-and-deltas-from-planmd) so the two can be
reconciled.

---

## 1. Scope

tracklink is a **library**, not a server. It never opens a socket, never issues an HTTP
redirect, and never decides what a "product" or an "install" means. The consuming app:

- owns HTTP (routes `/l/{code}`, performs the redirect, serves the download),
- owns identity (passes an authgate user id as `generator_id`),
- owns licensing (forwards keygate activations in as `live_activated`),
- decides what metadata, if any, to attach to events.

tracklink owns the `tracklink_*` tables, short-code and token generation, the attribution
rules, and the analytics queries.

---

## 2. Crate layout

```
src/
├── lib.rs          re-exports the public surface
├── service.rs      TrackService: connect, create_link, resolve, issue_download_token, record_event
├── analytics.rs    funnel, links_by_generator
├── config.rs       Config and its defaults
├── types.rs        NewLink, Link, Utm, Target, RefToken, EventRef, EventKind, Meta, Filter, stats
├── error.rs        TrackError, Result
├── codec.rs        short-code and ref-token generation, token hashing
├── privacy.rs      coarse_ip and other metadata reducers
└── db.rs           pool setup, schema creation, row mapping
```

Only `lib.rs` re-exports are public. `codec`, `db` and `privacy` internals stay
`pub(crate)` except the explicit helpers listed in §5.

### 2.1 Dependencies

| crate | purpose |
|---|---|
| `sqlx` (`any`, `postgres`, `sqlite`, `runtime-tokio`, `tls-rustls`) | storage, same driver setup as keygate |
| `tokio` | async runtime (dev-dependency for tests; the library itself is runtime-agnostic beyond sqlx) |
| `rand` (`OsRng` / `ThreadRng` backed by OS entropy) | short codes and ref tokens |
| `sha2` | hashing ref tokens at rest |
| `serde`, `serde_json` | `Meta` and serialisable public types |
| `thiserror` | `TrackError` |

MSRV is currently declared as 1.75 in `Cargo.toml`. Recent `sqlx` releases require a newer
toolchain; M0 must either pin a compatible `sqlx` or bump `rust-version`.

---

## 3. Configuration

```rust
pub struct Config {
    pub database_url: String,
    pub max_connections: u32,
    pub code_length: usize,
    pub code_insert_attempts: u32,
    pub token_ttl: Option<Duration>,
}
```

| field | default | notes |
|---|---|---|
| `database_url` | — | `postgres://…`, `sqlite://…`, or `sqlite::memory:` |
| `max_connections` | 10 | forced to 1 for `:memory:` so every query sees the same database |
| `code_length` | 7 | base62; 62⁷ ≈ 3.5 × 10¹² codes |
| `code_insert_attempts` | 5 | retries on short-code collision before `CodeSpaceExhausted` |
| `token_ttl` | 30 days | an unconsumed token older than this is rejected; `None` disables expiry |

`connect_dev(url)` builds a `Config` with defaults and the given URL.

---

## 4. Data model

### 4.1 Portability rules

The sqlx `Any` driver supports only a narrow set of types across Postgres and SQLite, so
the schema sticks to `TEXT`, `BIGINT` and `INTEGER`:

- **Timestamps** are `BIGINT` Unix epoch milliseconds (UTC). Converted to
  `std::time::SystemTime` at the API boundary.
- **Booleans** are `INTEGER` 0/1.
- **JSON** (`meta`) is `TEXT` holding serialised JSON. Never queried inside SQL.
- **Ids** are generated in Rust, not by the database, to avoid `SERIAL` vs `AUTOINCREMENT`.
- **Placeholders** are `$1, $2, …` (accepted by both backends through `Any`).

Schema is created with `CREATE TABLE IF NOT EXISTS` on connect, mirroring keygate's
`db.rs` (`install_default_drivers()` first).

### 4.2 Tables

```sql
CREATE TABLE IF NOT EXISTS tracklink_links (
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
    disabled      INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS tracklink_links_generator
    ON tracklink_links (generator_id, created_at);

CREATE TABLE IF NOT EXISTS tracklink_tokens (
    token_hash    TEXT    PRIMARY KEY,
    link_code     TEXT    NOT NULL REFERENCES tracklink_links (code),
    issued_at     BIGINT  NOT NULL,
    consumed_at   BIGINT
);

CREATE INDEX IF NOT EXISTS tracklink_tokens_link
    ON tracklink_tokens (link_code);

CREATE TABLE IF NOT EXISTS tracklink_events (
    id            TEXT    PRIMARY KEY,
    link_code     TEXT    NOT NULL REFERENCES tracklink_links (code),
    token_hash    TEXT,
    kind          TEXT    NOT NULL,
    meta          TEXT    NOT NULL DEFAULT '{}',
    created_at    BIGINT  NOT NULL
);

CREATE INDEX IF NOT EXISTS tracklink_events_funnel
    ON tracklink_events (link_code, kind, created_at);
```

- `tracklink_events.id` is 16 random bytes, hex encoded.
- `kind` stores the wire name from §5.4 (`clicked`, `demo_installed`, `custom:<name>`, …).
- Events are **append-only**. Nothing in the crate updates or deletes an event row.

---

## 5. Public types

```rust
pub struct Utm {
    pub source: Option<String>,
    pub medium: Option<String>,
    pub campaign: Option<String>,
    pub content: Option<String>,
    pub term: Option<String>,
}

pub struct NewLink {
    pub product: String,
    pub generator_id: String,
    pub utm: Utm,
    pub meta: Meta,
}

pub struct Link {
    pub code: String,
    pub product: String,
    pub generator_id: String,
    pub utm: Utm,
    pub meta: Meta,
    pub created_at: SystemTime,
    pub disabled: bool,
}

pub struct Target {
    pub code: String,
    pub product: String,
    pub utm: Utm,
}

pub struct RefToken(String);

pub enum EventRef {
    Code(String),
    Token(RefToken),
}

pub type Meta = serde_json::Map<String, serde_json::Value>;
```

### 5.1 `Target`

`resolve` returns what the link *points at* in the app's vocabulary — the product and UTM
set — not a URL. The app maps `product` to a landing page or download URL and appends the
UTM query string. This keeps URLs, domains and routing out of the crate. `Utm` provides
`to_query_pairs()` so the app doesn't hand-roll encoding.

### 5.2 `RefToken`

- 32 bytes from the OS CSPRNG, base64url without padding (43 characters).
- `Display` and `as_str()` expose it to the app exactly once, at issue time, for stamping
  into the download.
- `Debug` prints `RefToken(…)` redacted, so it never leaks through logs.
- Only `sha256(token)` is stored (see §8).

### 5.3 Short codes

- `code_length` characters from `[0-9A-Za-z]`, drawn uniformly with rejection sampling (no
  modulo bias).
- Uniqueness is enforced by the primary key: insert, and on a unique-violation retry with a
  fresh code up to `code_insert_attempts` times.
- Codes are opaque. They encode nothing; all link data lives in the row.

### 5.4 `EventKind`

```rust
pub enum EventKind {
    Created,
    Clicked,
    Downloaded,
    DemoInstalled,
    LiveActivated,
    Custom(String),
}
```

| kind | wire name | recorded by | reference |
|---|---|---|---|
| `Created` | `created` | `create_link` | code |
| `Clicked` | `clicked` | `resolve` | code |
| `Downloaded` | `downloaded` | `issue_download_token` | token |
| `DemoInstalled` | `demo_installed` | `record_event` | token (required) |
| `LiveActivated` | `live_activated` | `record_event` | token (required) |
| `Custom(name)` | `custom:<name>` | `record_event` | code or token |

The first five are ordered funnel stages. Custom names are `[a-z0-9_]{1,64}`; anything else
is `InvalidInput`. The `custom:` prefix guarantees a custom event can never collide with a
built-in.

### 5.5 Privacy helper

```rust
pub fn coarse_ip(ip: IpAddr) -> String;
```

Truncates IPv4 to `/24` and IPv6 to `/48` (`203.0.113.0/24`). Offered for apps that want a
rough network signal in `meta` without storing a full address.

---

## 6. Operations

All operations take `&self`, are `async`, and return `Result<_, TrackError>`.

### 6.1 `create_link(NewLink) -> Link`

1. Validate: `product` and `generator_id` non-empty and ≤ 256 bytes; each UTM value ≤ 256
   bytes; serialised `meta` ≤ 4 KiB.
2. Generate a code, `INSERT` into `tracklink_links`; retry on collision (§5.3).
3. Insert a `created` event in the same transaction.
4. Return the stored `Link`.

### 6.2 `resolve(code) -> Target`

1. Look up the link. Missing → `LinkNotFound`. `disabled = 1` → `LinkDisabled`.
2. Append a `clicked` event.
3. Return the `Target`.

Every call records a click. Refreshes and repeat visits are deduped in analytics, not
here (PLAN §7).

### 6.3 `issue_download_token(code) -> RefToken`

1. Look up the link; same not-found / disabled rules as `resolve`.
2. Generate a token, insert `(sha256(token), code, now, NULL)` into `tracklink_tokens`.
3. Append a `downloaded` event carrying `token_hash`.
4. Return the plaintext token. It is not retrievable again.

### 6.4 `record_event(EventRef, EventKind, Meta)`

Rules by kind:

- **`DemoInstalled`** — requires `EventRef::Token`. Consumes the token (§7). Appends the
  event with the token's `link_code` and `token_hash`.
- **`LiveActivated`** — requires `EventRef::Token` whose token is already consumed.
  Appends the event. Not single-use: a re-activation is recorded and deduped in analytics.
- **`Custom`** — accepts either reference. With a token, the token must exist (consumed or
  not) and is not consumed by this call.
- **`Created`, `Clicked`, `Downloaded`** — rejected with `InvalidInput`; these are only
  ever written by their owning operation, so counts can't be inflated from outside.

---

## 7. Attribution state machine

A ref token moves through three states. "Single-use" means one token binds to exactly one
install.

```
            issue_download_token
                    │
                    ▼
               ┌─────────┐   token_ttl elapsed    ┌─────────┐
               │ issued  │ ─────────────────────▶ │ expired │
               └─────────┘                        └─────────┘
                    │ demo_installed
                    ▼
               ┌──────────┐
               │ consumed │ ◀── live_activated (repeatable)
               └──────────┘
```

| state | `demo_installed` | `live_activated` | custom |
|---|---|---|---|
| issued | ✅ → consumed | ❌ `TokenNotConsumed` | ✅ |
| consumed | ❌ `TokenAlreadyConsumed` | ✅ | ✅ |
| expired | ❌ `TokenExpired` | ❌ `TokenExpired` | ✅ |
| unknown | ❌ `TokenNotFound` | ❌ `TokenNotFound` | ❌ `TokenNotFound` |

Expiry only applies to *issued* tokens; a consumed token never expires, so activation can
happen long after install.

Consumption must be race-free when two first-runs report the same token concurrently. It
is a single conditional update, valid on both backends:

```sql
UPDATE tracklink_tokens
   SET consumed_at = $1
 WHERE token_hash = $2
   AND consumed_at IS NULL
   AND ($3 IS NULL OR issued_at >= $3)
```

`rows_affected = 1` → this caller won; insert the event in the same transaction.
`rows_affected = 0` → re-read the row to report the precise error (not found, consumed, or
expired).

### 7.1 App-side contract

The token has to travel from the download to the installed app's first run. tracklink
doesn't prescribe the carrier (PLAN §7 leaves it to M1), but every carrier must meet these
rules:

1. Fresh token per download request — never cache or reuse a stamped artifact across
   users.
2. The app reads the token on first run, calls `record_event(Token, DemoInstalled, …)`,
   and persists the token locally for the later `LiveActivated` call.
3. If the token is missing or rejected, the install is simply unattributed; the app must
   not fail to start.
4. The token is never logged by the app or sent anywhere except the backend that calls
   tracklink.

---

## 8. Security and privacy mechanics

| concern | mechanism |
|---|---|
| Token theft from the database | Only `sha256(token)` stored. 256-bit random input makes a plain hash sufficient; no salt or slow KDF needed. |
| Token leakage via logs | `RefToken`'s `Debug` is redacted; tokens never appear in `TrackError` messages. |
| Token guessing | 256 bits of entropy; lookups are by hash on an indexed PK. |
| Double attribution | Conditional `UPDATE` consumption (§7). |
| Inflated funnels | Built-in kinds are only writable by their owning operation (§6.4). |
| PII creep | tracklink stores only what the app passes. `meta` is size-capped; `coarse_ip` provided; docs tell apps not to pass raw IPs, phone numbers or device ids. |
| Link shutdown | `disabled` flag rejects `resolve` and new tokens; existing tokens still attribute installs that already happened. |
| Rate limiting / bots | M4. Planned shape in §11. |

---

## 9. Analytics

### 9.1 Types

```rust
pub struct Filter {
    pub code: Option<String>,
    pub product: Option<String>,
    pub generator_id: Option<String>,
    pub utm_source: Option<String>,
    pub utm_campaign: Option<String>,
    pub from: Option<SystemTime>,
    pub to: Option<SystemTime>,
}

pub struct FunnelStats {
    pub links: u64,
    pub clicks: u64,
    pub downloads: u64,
    pub demo_installs: u64,
    pub live_activations: u64,
}

pub struct LinkStats {
    pub link: Link,
    pub funnel: FunnelStats,
}
```

`FunnelStats` exposes conversion helpers computed in Rust, never stored:
`click_to_download()`, `download_to_install()`, `install_to_activation()`,
`click_to_activation()`. Each returns `Option<f64>` — `None` when the denominator is 0.

### 9.2 Counting rules

| stage | counted as |
|---|---|
| links | links matching the filter |
| clicks | raw `clicked` rows — no device identity exists at click time to dedupe on |
| downloads | distinct `token_hash` among `downloaded` |
| demo_installs | distinct `token_hash` among `demo_installed` |
| live_activations | distinct `token_hash` among `live_activated` |

Distinct-by-token is what makes repeat activations and retries harmless: one install
counts once no matter how many rows it produced.

### 9.3 Query shape

One aggregate per call, joined to links so link-level filters apply:

```sql
SELECT
  COUNT(*)                         FILTER (WHERE e.kind = 'clicked')        AS clicks,
  COUNT(DISTINCT e.token_hash)     FILTER (WHERE e.kind = 'downloaded')     AS downloads,
  ...
FROM tracklink_events e
JOIN tracklink_links  l ON l.code = e.link_code
WHERE ($1 IS NULL OR l.product = $1)
  AND ...
  AND ($6 IS NULL OR e.created_at >= $6)
  AND ($7 IS NULL OR e.created_at <  $7)
```

`FILTER` works on Postgres and SQLite ≥ 3.30. If older SQLite must be supported, the
fallback is `COUNT(DISTINCT CASE WHEN e.kind = '…' THEN e.token_hash END)`, which is
portable everywhere; M3 should pick one and test both backends.

The time range filters **events**, not link creation, so "activations last week" includes
activations on links created months ago.

`links_by_generator` groups the same aggregate by `l.code`, ordered by `created_at DESC`.
Links with no events still appear (left join, zero counts).

---

## 10. Errors

```rust
#[derive(Debug, thiserror::Error)]
pub enum TrackError {
    LinkNotFound,
    LinkDisabled,
    TokenNotFound,
    TokenAlreadyConsumed,
    TokenNotConsumed,
    TokenExpired,
    InvalidInput(String),
    CodeSpaceExhausted,
    Database(#[from] sqlx::Error),
    Meta(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, TrackError>;
```

- Attribution errors (`Token*`) are **expected** in normal operation — a reinstall, an
  expired download. Apps should treat them as "unattributed", not as failures.
- `InvalidInput` carries the field name, never the offending value, so user-supplied data
  doesn't land in logs.
- `CodeSpaceExhausted` after `code_insert_attempts` collisions signals `code_length` is too
  small for the link volume.

---

## 11. Hardening (M4)

Kept out of M0–M3 so the core stays simple; specified here so earlier milestones don't
paint it into a corner.

- **Click context.** Add `resolve_with(code, ClickContext)` where
  `ClickContext { user_agent: Option<String>, network: Option<String> }`. `resolve(code)`
  stays as the no-context shorthand.
- **Bot filtering.** Known crawler user-agents (link-preview bots from chat apps, search
  crawlers) still get a `Target` — previews must work — but the click is recorded with
  `meta.bot = true` and excluded from `clicks` in analytics. Append-only rule holds.
- **Rate limiting.** In-process token bucket keyed by `(code, network)`; over-limit clicks
  are recorded as bots rather than dropped. Apps running multiple instances should rate
  limit at their edge; tracklink's limiter is a backstop.

---

## 12. Integration with sibling crates

### 12.1 authgate → `generator_id`

```rust
let user = authgate.authenticate(&session).await?;
let link = tracklink.create_link(NewLink {
    product: "starter".into(),
    generator_id: user.id.to_string(),
    utm: Utm { source: Some("whatsapp".into()), ..Default::default() },
    meta: Meta::new(),
}).await?;
```

tracklink never calls authgate. `generator_id` is a free-form string, so tracklink works
standalone; authgate is simply the expected source.

### 12.2 keygate activation → `live_activated`

```rust
let activation = keygate.activate(&license_key, &device).await?;
if let Some(token) = installed_app_ref_token {
    match tracklink.record_event(EventRef::Token(token), EventKind::LiveActivated, Meta::new()).await {
        Ok(()) | Err(TrackError::TokenNotFound | TrackError::TokenNotConsumed | TrackError::TokenExpired) => {}
        Err(other) => return Err(other.into()),
    }
}
```

Attribution failure must never block activation. The app forwards the event *after*
keygate succeeds and swallows attribution errors.

### 12.3 End-to-end flow

```
generator (authgate user)          app backend                  tracklink
        │ create link ───────────────▶ create_link ──────────────▶ created
visitor │ GET /l/{code} ─────────────▶ resolve ──────────────────▶ clicked
        │ GET /download ─────────────▶ issue_download_token ─────▶ downloaded  (token stamped into artifact)
device  │ first run (token) ─────────▶ record_event(DemoInstalled) ▶ token consumed
device  │ activate licence ──────────▶ keygate.activate
        │                              record_event(LiveActivated) ▶ live_activated
```

---

## 13. Decisions and deltas from PLAN.md

These refine the original PLAN.md and have been agreed; PLAN.md is updated to match.

| topic | PLAN.md | this doc | why |
|---|---|---|---|
| Token storage | `ref_token` as PK | `token_hash = sha256(token)` as PK | a database leak shouldn't allow forging installs |
| Token lifetime | single-use | single-use **plus** optional `token_ttl` (default 30 days) for unconsumed tokens | stale stamped artifacts shouldn't attribute forever |
| When a token is consumed | unspecified | on `demo_installed`; `live_activated` requires a consumed token | defines "single-use" precisely |
| `Target` contents | "redirect target" | product + UTM + code; app builds the URL | keeps URLs and routing out of the crate |
| Timestamps | unspecified | `BIGINT` epoch ms | sqlx `Any` portability |
| Event ids | `id` | app-generated 16-byte hex | no `SERIAL`/`AUTOINCREMENT` split |
| Custom events | "custom named events" | `custom:<name>`, `[a-z0-9_]{1,64}` | can't collide with built-ins |
| Built-in kinds via `record_event` | unspecified | only `demo_installed`, `live_activated` | prevents inflating clicks/downloads |

---

## 14. Testing strategy

- **Unit tests** per module: code alphabet and length, rejection sampling bounds, token
  length and redacted `Debug`, `coarse_ip` for v4/v6, `EventKind` wire round-trip, custom
  name validation, conversion helpers with zero denominators.
- **Service tests** on `sqlite::memory:` for every public operation and every cell of the
  §7 state table.
- **Concurrency test:** N tasks consume one token simultaneously → exactly one `Ok`.
- **Analytics tests:** seeded fixtures with repeat clicks, repeat activations, and events
  outside the time window, asserting each counting rule in §9.2.
- **Postgres:** the same service and analytics suites run against Postgres in CI when
  `TRACKLINK_TEST_POSTGRES_URL` is set.
- **Fixtures** use obviously synthetic values (`gen-1`, `product-a`, `198.51.100.0/24`) —
  no real identifiers, per CLAUDE.md.
- Every public item has at least one test; `cargo fmt --check` and
  `cargo clippy -- -D warnings` gate CI.

---

## 15. Open questions still to settle

- **Download carrier** (PLAN §7) — sidecar JSON, filename, or baked install config. Must
  be pinned in M1; §7.1 lists the rules any choice must meet.
- **SQLite floor** — require ≥ 3.30 and use `FILTER`, or use the portable `CASE` form.
- **Link editing** — should UTM/meta be editable after creation, or are links immutable
  (with `disabled` + new link as the only change)? This doc assumes immutable.
- **`links_by_generator` paging** — fine unpaged for v1; add `limit`/`cursor` if generators
  accumulate thousands of links.
- **Retention** — raw events kept indefinitely for v1 (PLAN §7).

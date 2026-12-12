# tracklink — design & build plan

**Status:** planning · **Repo:** `github.com/duraisamy-gokul/tracklink` (public, MIT) ·
**Last updated:** 2026-12-12

tracklink is a reusable Rust library: **trackable links + install attribution + funnel
analytics**. It generates a short link carrying UTM params, a product, and the id of
whoever created it; records the events that follow (click → download → demo install → live
activation); and answers funnel questions over them. It composes with
[authgate](https://github.com/duraisamy-gokul/authgate) (identity of the generator) and
[keygate](https://github.com/duraisamy-gokul/key-gate) (activation = the live-install
event). This doc is the design a fresh session should build against; the detailed
technical design (schema, semantics, state machine, queries) is in
[TECHNICAL.md](TECHNICAL.md).

---

## 1. Goals

- **Generate trackable links** — short code → product + UTM params + generator id + meta.
- **Record a funnel of events** against a link: click, download, demo install, live
  activation, plus app-defined custom events.
- **Deterministic attribution** of installs to links, using single-use download tokens
  (viable because the app is distributed from our own site, not a store).
- **Analytics** — funnel counts and conversion per link, generator, campaign, product.
- **Reusable and generic** — no app/business specifics. The app defines what a "product"
  and an "install" mean; tracklink stores and reports. (Same spirit as keygate/authgate.)
- **Composes, doesn't duplicate** — authgate says who generated a link; keygate activation
  is forwarded in as a live-install event.

Non-goals (for v1): a dashboard/UI, Play Store Install Referrer (a later attribution
source), email/SMS delivery, sophisticated bot/fraud scoring, multi-tenant org modelling.

---

## 2. Architecture

Mirrors the shape of keygate/authgate:

```
TrackService  ── the engine: create_link, resolve, issue_download_token, record_event, analytics
   ├── codec:  short-code generation + encoding
   └── db:     sqlx (Postgres | SQLite), owns the tracklink_* tables
```

- **`TrackService`** is constructed with a database URL (`connect(config)`), or
  `connect_dev(url)` for local use — same pattern as the sibling crates.

### 2.1 Link model

- A link is a short **code** mapping to `{ product, generator_id, utm_*, meta, created_at }`.
- `resolve(code)` returns the redirect **target** — the product and UTM set, not a URL —
  and records a `clicked` event; the consuming app maps the product to a URL and performs
  the actual HTTP redirect (tracklink is a library, not a server).

### 2.2 Attribution — the core idea

The hard part of any UTM system is tying a web click to a specific device's install.
Because the APK is served from **our own site** (not the Play Store), we can make this
**deterministic** instead of probabilistic:

1. App calls `issue_download_token(code)` → a **single-use random token** bound to the link.
2. The downloaded artifact carries that token (stamped into a sidecar config, the filename,
   or a baked install config — see open questions).
3. On **first run**, the app reports `demo_installed` with the token → attributed to the link
   and the token is **consumed** (one token binds to exactly one install).
4. On **activation** (via keygate), the app reports `live_activated` with the same,
   already-consumed token → attributed to the link. Repeat activations are recorded and
   deduped at query time.
5. An unconsumed token expires after an optional `token_ttl` (default 30 days).

A **fingerprint-matching fallback** (click fingerprint ≈ first-run fingerprint) is possible
but discouraged: lossy and privacy-heavy. If/when distribution moves to the Play Store, the
token step is replaced by Google's **Play Install Referrer API** as the attribution source.

### 2.3 Events / funnel

- Ordered built-in event kinds: `created`, `clicked`, `downloaded`, `demo_installed`,
  `live_activated`. The app may also record custom named events (`custom:<name>`).
- Only `demo_installed`, `live_activated` and custom events can be recorded through
  `record_event`; the rest are written by their owning operation.
- Each event row: `link_code`, `kind`, `token_hash` (nullable), coarse `meta`, `created_at`.

---

## 3. Data model (tracklink_* tables)

- **tracklink_links** — code (PK), product, generator_id, utm_source, utm_medium,
  utm_campaign, utm_content, utm_term, meta, created_at, disabled.
- **tracklink_tokens** — token_hash (PK, `sha256(ref_token)`), link_code, issued_at,
  consumed_at (single-use download binding; the plaintext token is never stored).
- **tracklink_events** — id, link_code, token_hash (nullable), kind, meta, created_at.

Timestamps are `BIGINT` epoch milliseconds and ids are generated in Rust, for portability
across the sqlx `Any` backends.

sqlx `Any` driver with `$1` placeholders and a schema created on connect (mirror keygate's
`db.rs`: `install_default_drivers()`, `:memory:` → `max_connections(1)`). Index
tracklink_events on `(link_code, kind, created_at)`.

---

## 4. Public API (target surface)

```rust
pub struct TrackService { /* db, codec, config */ }

impl TrackService {
    pub async fn connect(config: Config) -> Result<Self>;
    pub async fn connect_dev(database_url: impl Into<String>) -> Result<Self>;

    pub async fn create_link(&self, new: NewLink) -> Result<Link>;
    pub async fn resolve(&self, code: &str) -> Result<Target>;
    pub async fn issue_download_token(&self, code: &str) -> Result<RefToken>;

    pub async fn record_event(&self, by: EventRef, kind: EventKind, meta) -> Result<()>;

    pub async fn funnel(&self, filter: Filter) -> Result<FunnelStats>;
    pub async fn links_by_generator(&self, generator_id: &str) -> Result<Vec<LinkStats>>;
}
```

`EventRef` is either a `RefToken` (install/activation events) or a link `code` (click).
Also exported: `NewLink`, `Link`, `Utm`, `Target`, `RefToken`, `EventKind`, `Filter`,
`FunnelStats`, `LinkStats`, `Config`, `TrackError`.

---

## 5. Security & privacy

- No PII beyond what the app explicitly passes; store coarse `meta`, never raw IPs
  (hash/truncate if a signal is needed).
- `ref_token` is high-entropy random (256-bit) and **single-use** for download binding;
  only its SHA-256 hash is stored, so a database leak can't be used to forge installs.
- Rate-limit click and event ingestion; basic bot filtering (ignore obvious crawlers).
- Attribution events are append-only; dedupe at query time, not by dropping data.
- See [CLAUDE.md](../CLAUDE.md) — no secrets, no real customer data in the repo.

---

## 6. Build phases

1. **M0 — links + resolve.** types, error, `codec` (short code), `db` schema, `create_link`,
   `resolve` (records `clicked`). Tests: create → resolve → click recorded.
2. **M1 — download tokens.** `issue_download_token`, single-use consumption, the
   stamped-download attribution contract documented for the app side.
3. **M2 — install/activation events + integration.** `record_event` for `demo_installed`
   and `live_activated`; document how authgate supplies `generator_id` and how a keygate
   activation is forwarded in.
4. **M3 — analytics.** `funnel` and `links_by_generator` queries with conversion rates.
5. **M4 — hardening.** rate-limit, bot filtering, clippy/fmt clean, docs, consider crates.io.

---

## 7. Open questions

- **Short code scheme:** random base62 (e.g. 7 chars) vs encoded payload. Plan: random
  base62, collision-checked on insert.
- **Generator identity:** is `generator_id` always an authgate user id? Plan assumes yes,
  but kept as a free-form string so tracklink stays standalone.
- **Download stamping:** how does the `ref_token` ride along with the APK — sidecar `.json`
  next to the download, token in the filename, or baked into an install config? App-side
  decision; M1 must pin it.
- **Click dedupe:** same device refreshing the link. Plan: record all, dedupe in queries.
- **Event retention:** how long are raw event rows kept before rollup? Plan: keep raw for
  v1, revisit rollups if volume grows.

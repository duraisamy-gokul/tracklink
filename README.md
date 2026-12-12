# tracklink

Trackable links and install attribution for Rust.

tracklink lets an app hand out short, trackable links and then follow what happens to each
one — all the way from a click to a paid activation:

- **Generate trackable links** — a short code carrying UTM parameters
  (`source/medium/campaign/content/term`), a product, and *who* created the link (a
  partner or distributor). Resolving the code records a click and hands your app the
  redirect target.
- **Deterministic install attribution** — because the app is distributed from your own
  site, tracklink issues a **single-use download token** bound to the link. The installed
  app reports its first run and its activation back with that token, so a demo install and
  a live activation are credited to the exact link (and person) that caused them — no fuzzy
  fingerprint guessing.
- **Funnel analytics** — click → download → demo install → live activation, counted per
  link, per generator, per campaign, and per product, with conversion rates.
- **Bring your own database** — storage is sqlx (Postgres or SQLite); tracklink creates and
  manages its own `tracklink_*` tables.

It composes with [authgate](https://github.com/duraisamy-gokul/authgate) (who generated the
link) and [keygate](https://github.com/duraisamy-gokul/key-gate) (activation becomes the
live-install event).

## Status

**M0 — links and resolve.** `create_link`, `link`, `resolve` (records a click) and
`set_link_disabled` are implemented on Postgres and SQLite. Download tokens, install and
activation events, and analytics follow in later milestones. Design is in
[docs/PLAN.md](docs/PLAN.md); rules are in [CLAUDE.md](CLAUDE.md).

## Intended use (sketch — not yet implemented)

```rust
use tracklink::{TrackService, NewLink};

let track = TrackService::connect_dev("sqlite::memory:").await?;

let link = track.create_link(NewLink {
    product: "altec-pro",
    generator_id: "partner-42",
    utm: Utm { source: "whatsapp", campaign: "diwali", ..Default::default() },
    meta,
}).await?;

let target = track.resolve(&link.code).await?;
let token = track.issue_download_token(&link.code).await?;

track.record_event(&token, EventKind::DemoInstalled, meta).await?;
track.record_event(&token, EventKind::LiveActivated, meta).await?;

let funnel = track.funnel(Filter::generator("partner-42")).await?;
```

## Add it to a project

```toml
tracklink = { git = "https://github.com/duraisamy-gokul/tracklink", branch = "release" }
```

MIT licensed.

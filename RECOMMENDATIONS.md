# Local recommendation ranking

NotMusic does not claim to reproduce Bitchord's internal recommendation algorithm or a provider's ranking model. This module is a deterministic local similarity heuristic for ranking candidate tracks that a provider has already returned.

## Inputs and score

`recommendation::analyze_listening(data, metadata, now_unix)` builds a provider-scoped profile from local favorite references and valid listen events. Favorites contribute 100 points to the track and its known artists. Recent events contribute 10 points (within 7 days), 6 (within 30 days), 3 (within 90 days), or 1 (older); only the five newest events per track are included. Invalid zero-duration, negative-time, and future events are ignored. Artist weights can only be derived when the history track appears in the supplied metadata.

`recommendation::rank_personalized(profile, candidates, limit)` (and `rank_personalized_with_signals`) ranks those candidates by direct track weight, known artist weights, plus optional real genre overlap (+15 per matching normalized genre) and real related-artist overlap (+35) when authoritative artist metadata is available (from Spotify `/v1/artists`, iTunes Search API `primaryGenreName`, or Deezer Public API `/artist/{id}/related`). It preserves source order for ties, excludes duplicates, and emits no zero-score items. Callers supply explicit `ProviderTrack { provider, track }` values to `analyze_listening`, `rank_personalized`, and `rank_similar` so provider identity is never guessed from track ID shape. Genres and similarity are never fabricated from track titles.

The lower-level `recommendation::rank_similar(seeds, candidates, limit)` ranks explicit positive seed tracks: shared artist ID (100), shared normalized artist name when IDs are missing (100), and shared album ID (10). It excludes seeds and duplicates and returns matched-signal counts. These are explicit deterministic heuristics, not learned weights or provider signals.

## Data availability and limits

The shared track model exposes artist links, optional album links, and optional YouTube Music play counts. It does not carry genre tags, skip/dislike signals, or acoustic attributes. YouTube Music's account history is provider-owned and deduplicated; Spotify top tracks are an aggregate rather than raw events. The local JSON store supports up to 10,000 listen records and provider-scoped favorite references. Active playback populates listen records via `ListenTracker` (30s active listening threshold, or 50% with a 10s floor for tracks under 60s), and likes update provider-scoped favorites. `analyze_listening` uses those local events and explicitly tagged metadata passed by the caller. No provider API calls, syncing, or inference from missing data occur here.

No UI was changed. `App` refreshes personalization on `Page::New` (`Explore` / `preferred_artist_ids` and `Resp::Explore` top tracks) by running `analyze_listening` and `rank_personalized`, invalidating the cached `Explore` page when local listens or likes change.

## Verification

`cargo test --lib recommendation::tests` covers artist-ID relevance, conservative name fallback, album boost, seed/duplicate filtering, deterministic ties, empty/zero-limit inputs, and a 10,000-candidate ranking time guard. The performance bound is an environment-sensitive smoke check, not a production latency claim.

## Algorithm tradeoff

This intentionally favors explainability and local deterministic behavior over opaque recommendation services. Similar artists/genre discovery requires provider-returned data and a future caller; missing metadata yields no inferred similarity.

Rollback: remove `src/recommendation.rs`, remove its module export in `src/lib.rs`, and remove this document. The function is pure and creates no persisted data.
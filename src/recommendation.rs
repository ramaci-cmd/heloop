//! Deterministic local ranking based on explicit positive seed tracks.
//!
//! This is an app-owned heuristic, not a reconstruction of any provider's algorithm.

use std::collections::{HashMap, HashSet};

use crate::local_data::LocalMusicData;
use crate::model::Track;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProviderTrack<'a> {
    pub provider: &'a str,
    pub track: &'a Track,
}

impl<'a> ProviderTrack<'a> {
    pub fn new(provider: &'a str, track: &'a Track) -> Self {
        Self { provider, track }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RankSignals {
    pub shared_artist_ids: usize,
    pub shared_artist_names: usize,
    pub shared_album: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListeningProfile {
    /// Per-track preference weights (direct favorite adds 100; each valid play adds 10, capped at 5).
    pub track_weights: HashMap<(String, String), u32>,
    /// Weights mapped through explicitly supplied provider-qualified track metadata.
    pub artist_weights: HashMap<(String, String), u32>,
    /// Normalized genre weights derived strictly from real provider/public artist genre metadata.
    pub genre_weights: HashMap<String, u32>,
    /// Normalized related-artist weights derived strictly from real related-artist metadata.
    pub related_artist_weights: HashMap<String, u32>,
    /// Counts are retained for transparent analysis, but the model never infers genres from titles.
    pub valid_events: usize,
}

/// Aggregates provider-qualified likes and listen events against explicitly provider-tagged metadata.
/// `now_unix` is injected so future timestamps and tests are deterministic.
pub fn analyze_listening(
    data: &LocalMusicData,
    metadata: &[ProviderTrack<'_>],
    now_unix: i64,
) -> ListeningProfile {
    let empty: HashMap<String, Vec<String>> = HashMap::new();
    analyze_listening_with_signals(data, metadata, &empty, &empty, now_unix)
}

/// Same as `analyze_listening`, additionally aggregating real genre and related-artist signals
/// keyed by normalized artist name (never fabricated from track titles).
pub fn analyze_listening_with_signals(
    data: &LocalMusicData,
    metadata: &[ProviderTrack<'_>],
    artist_genres: &HashMap<String, Vec<String>>,
    related_artists: &HashMap<String, Vec<String>>,
    now_unix: i64,
) -> ListeningProfile {
    let mut profile = ListeningProfile::default();
    let mut track_artists: HashMap<(String, String), Vec<(String, String)>> = HashMap::new();
    let mut track_artist_names: HashMap<(String, String), Vec<String>> = HashMap::new();
    for item in metadata {
        let provider = item.provider;
        let track = item.track;
        let artists = track
            .artists
            .iter()
            .filter_map(|artist| {
                artist
                    .id
                    .as_ref()
                    .map(|id| (provider.to_owned(), id.clone()))
                    .or_else(|| {
                        (!artist.name.trim().is_empty()).then(|| {
                            (
                                provider.to_owned(),
                                format!("name:{}", normalize(&artist.name)),
                            )
                        })
                    })
            })
            .collect();
        let names = track
            .artists
            .iter()
            .map(|a| normalize(&a.name))
            .filter(|n| !n.is_empty())
            .collect();
        track_artists.insert((provider.to_owned(), track.id.clone()), artists);
        track_artist_names.insert((provider.to_owned(), track.id.clone()), names);
    }

    let mut artist_name_weights: HashMap<String, u32> = HashMap::new();

    for favorite in &data.favorites {
        let Some((provider, track_id)) = favorite.split_once(':') else {
            continue;
        };
        if provider.is_empty() || track_id.is_empty() {
            continue;
        }
        let key = (provider.to_owned(), track_id.to_owned());
        *profile.track_weights.entry(key.clone()).or_default() += 100;
        if let Some(artists) = track_artists.get(&key) {
            for artist in artists {
                *profile.artist_weights.entry(artist.clone()).or_default() += 100;
            }
        }
        if let Some(names) = track_artist_names.get(&key) {
            for name in names {
                *artist_name_weights.entry(name.clone()).or_default() += 100;
            }
        }
    }

    let mut per_track: HashMap<(String, String), Vec<i64>> = HashMap::new();
    for event in &data.history {
        if event.listened_seconds == 0
            || event.played_at_unix < 0
            || event.played_at_unix > now_unix
        {
            continue;
        }
        per_track
            .entry((event.provider.clone(), event.track_id.clone()))
            .or_default()
            .push(event.played_at_unix);
    }
    for (key, mut times) in per_track {
        times.sort_unstable();
        // Bound repeated-session domination, then apply deterministic recency bands (7/30/90 days).
        for timestamp in times.into_iter().rev().take(5) {
            let age = now_unix.saturating_sub(timestamp);
            let weight = if age <= 7 * 86_400 {
                10
            } else if age <= 30 * 86_400 {
                6
            } else if age <= 90 * 86_400 {
                3
            } else {
                1
            };
            *profile.track_weights.entry(key.clone()).or_default() += weight;
            if let Some(artists) = track_artists.get(&key) {
                for artist in artists {
                    *profile.artist_weights.entry(artist.clone()).or_default() += weight;
                }
            }
            if let Some(names) = track_artist_names.get(&key) {
                for name in names {
                    *artist_name_weights.entry(name.clone()).or_default() += weight;
                }
            }
            profile.valid_events += 1;
        }
    }

    for (artist_name, weight) in artist_name_weights {
        if let Some(genres) = artist_genres.get(&artist_name) {
            for g in genres {
                let g = normalize(g);
                if !g.is_empty() {
                    let entry = profile.genre_weights.entry(g).or_default();
                    *entry = entry.saturating_add(weight);
                }
            }
        }
        if let Some(related) = related_artists.get(&artist_name) {
            for rel in related {
                let rel = normalize(rel);
                if !rel.is_empty() && rel != artist_name {
                    let entry = profile.related_artist_weights.entry(rel).or_default();
                    *entry = entry.saturating_add(weight);
                }
            }
        }
    }

    profile
}

/// Ranks provider-qualified candidates using a profile built from local data and metadata.
pub fn rank_personalized<'a>(
    profile: &ListeningProfile,
    candidates: &[ProviderTrack<'a>],
    limit: usize,
) -> Vec<(ProviderTrack<'a>, u32)> {
    let empty: HashMap<String, Vec<String>> = HashMap::new();
    rank_personalized_with_signals(profile, candidates, &empty, limit)
}

/// Ranks provider-qualified candidates using direct track/artist weights plus real genre (+15)
/// and real related-artist (+35) overlap when supplied.
pub fn rank_personalized_with_signals<'a>(
    profile: &ListeningProfile,
    candidates: &[ProviderTrack<'a>],
    artist_genres: &HashMap<String, Vec<String>>,
    limit: usize,
) -> Vec<(ProviderTrack<'a>, u32)> {
    if limit == 0 {
        return Vec::new();
    }
    let mut scored = Vec::new();
    let mut seen = HashSet::new();
    for (position, candidate) in candidates.iter().enumerate() {
        let provider = candidate.provider;
        let track = candidate.track;
        if !seen.insert((provider, track.id.as_str())) {
            continue;
        }
        let mut score = profile
            .track_weights
            .get(&(provider.to_owned(), track.id.clone()))
            .copied()
            .unwrap_or_default();
        let mut matched_genres = HashSet::new();
        for artist in &track.artists {
            let norm_name = normalize(&artist.name);
            let id_or_name = artist
                .id
                .clone()
                .unwrap_or_else(|| format!("name:{norm_name}"));
            score = score.saturating_add(
                profile
                    .artist_weights
                    .get(&(provider.to_owned(), id_or_name))
                    .copied()
                    .unwrap_or_default(),
            );
            if !norm_name.is_empty() {
                if profile.related_artist_weights.contains_key(&norm_name) {
                    score = score.saturating_add(35);
                }
                if let Some(genres) = artist_genres.get(&norm_name) {
                    for g in genres {
                        let g = normalize(g);
                        if profile.genre_weights.contains_key(&g) && matched_genres.insert(g) {
                            score = score.saturating_add(15);
                        }
                    }
                }
            }
        }
        if score > 0 {
            scored.push((*candidate, score, position));
        }
    }
    scored.sort_by(|a, b| b.1.cmp(&a.1).then(a.2.cmp(&b.2)));
    scored
        .into_iter()
        .take(limit)
        .map(|(item, score, _)| (item, score))
        .collect()
}

/// Ranks provider-returned candidates by overlap with positive seed tracks within the same provider.
/// Provider order is preserved for equal scores; seed IDs and duplicate candidates are omitted.
pub fn rank_similar<'a>(
    seeds: &[ProviderTrack<'_>],
    candidates: &[ProviderTrack<'a>],
    limit: usize,
) -> Vec<(ProviderTrack<'a>, RankSignals)> {
    if seeds.is_empty() || limit == 0 {
        return Vec::new();
    }

    let mut artist_ids = HashSet::new();
    let mut artist_names = HashSet::new();
    let mut album_ids = HashSet::new();
    let mut seen = HashSet::new();
    for seed in seeds {
        let provider = seed.provider;
        let track = seed.track;
        seen.insert((provider, track.id.as_str()));
        for artist in &track.artists {
            match artist.id.as_deref().filter(|id| !id.is_empty()) {
                Some(id) => {
                    artist_ids.insert((provider, id));
                }
                None => {
                    let norm = normalize(&artist.name);
                    if !norm.is_empty() {
                        artist_names.insert((provider, norm));
                    }
                }
            }
        }
        if let Some(id) = track.album.as_ref().and_then(|album| album.id.as_deref()) {
            album_ids.insert((provider, id));
        }
    }

    let mut ranked = Vec::new();
    for (position, candidate) in candidates.iter().enumerate() {
        let provider = candidate.provider;
        let track = candidate.track;
        if !seen.insert((provider, track.id.as_str())) {
            continue;
        }
        let mut candidate_ids = HashSet::new();
        let mut candidate_names = HashSet::new();
        for artist in &track.artists {
            match artist.id.as_deref().filter(|id| !id.is_empty()) {
                Some(id) => {
                    candidate_ids.insert((provider, id));
                }
                None => {
                    let norm = normalize(&artist.name);
                    if !norm.is_empty() {
                        candidate_names.insert((provider, norm));
                    }
                }
            }
        }
        let signals = RankSignals {
            shared_artist_ids: candidate_ids.intersection(&artist_ids).count(),
            shared_artist_names: candidate_names.intersection(&artist_names).count(),
            shared_album: track
                .album
                .as_ref()
                .and_then(|album| album.id.as_deref())
                .is_some_and(|id| album_ids.contains(&(provider, id))),
        };
        let score = signals.shared_artist_ids as u32 * 100
            + signals.shared_artist_names as u32 * 100
            + u32::from(signals.shared_album) * 10;
        if score > 0 {
            ranked.push((*candidate, signals, score, position));
        }
    }
    ranked.sort_by(|a, b| b.2.cmp(&a.2).then(a.3.cmp(&b.3)));
    ranked
        .into_iter()
        .take(limit)
        .map(|(item, signals, _, _)| (item, signals))
        .collect()
}

pub fn normalize(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local_data::{ListeningRecord, LocalMusicData};
    use crate::model::{Link, Thumb};
    use std::time::Instant;

    fn track(id: &str, artists: &[(&str, Option<&str>)], album: Option<&str>) -> Track {
        Track {
            id: id.into(),
            title: id.into(),
            artists: artists
                .iter()
                .map(|(name, id)| Link {
                    name: (*name).into(),
                    id: id.map(str::to_owned),
                })
                .collect(),
            album: album.map(|id| Link {
                name: id.into(),
                id: Some(id.into()),
            }),
            duration: None,
            thumbs: Vec::<Thumb>::new(),
            track_nr: None,
            plays: None,
            music_video: false,
        }
    }

    #[test]
    fn ranks_artist_overlap_then_album_and_preserves_ties() {
        let seed_t = track("seed", &[("Artist", Some("a"))], Some("album"));
        let cand_tracks = [
            track("album", &[], Some("album")),
            track("other-artist", &[("Other", Some("b"))], None),
            track("same-artist-1", &[("Artist", Some("a"))], None),
            track("same-artist-2", &[("Artist", Some("a"))], None),
            track("seed", &[("Artist", Some("a"))], None),
        ];
        let seeds = [ProviderTrack::new("ytmusic", &seed_t)];
        let candidates: Vec<_> = cand_tracks
            .iter()
            .map(|t| ProviderTrack::new("ytmusic", t))
            .collect();
        let ranked = rank_similar(&seeds, &candidates, 10);
        assert_eq!(
            ranked
                .iter()
                .map(|(item, _)| item.track.id.as_str())
                .collect::<Vec<_>>(),
            ["same-artist-1", "same-artist-2", "album"]
        );
        assert_eq!(ranked[0].1.shared_artist_ids, 1);
        assert!(ranked[2].1.shared_album);
    }

    #[test]
    fn falls_back_to_normalized_names_only_when_ids_are_missing() {
        let seed_t = track("seed", &[("  The   Artist ", None)], None);
        let cand_tracks = [
            track("match", &[("the artist", None)], None),
            track("unrelated", &[("The Artist", Some("id"))], None),
        ];
        let seeds = [ProviderTrack::new("ytmusic", &seed_t)];
        let candidates: Vec<_> = cand_tracks
            .iter()
            .map(|t| ProviderTrack::new("ytmusic", t))
            .collect();
        let ranked = rank_similar(&seeds, &candidates, 10);
        assert_eq!(ranked.len(), 1);
        assert_eq!(ranked[0].1.shared_artist_names, 1);
    }

    #[test]
    fn empty_inputs_and_zero_limit_return_empty() {
        let candidate = track("c", &[("A", Some("a"))], None);
        let pt = ProviderTrack::new("ytmusic", &candidate);
        assert!(rank_similar(&[], &[pt], 10).is_empty());
        assert!(rank_similar(&[pt], &[pt], 0).is_empty());
    }

    #[test]
    fn same_id_across_providers_never_mixes() {
        let mut data = LocalMusicData::default();
        data.favorites.insert("spotify:shared-id".into());
        data.favorites.insert("malformed-key".into());
        let sp_track = track("shared-id", &[("Artist", Some("shared-artist"))], Some("shared-album"));
        let ytm_track = track("shared-id", &[("Artist", Some("shared-artist"))], Some("shared-album"));
        let ytm_other = track("other-id", &[("Artist", Some("shared-artist"))], Some("shared-album"));

        let profile = analyze_listening(
            &data,
            &[
                ProviderTrack::new("spotify", &sp_track),
                ProviderTrack::new("ytmusic", &ytm_track),
            ],
            1_000_000,
        );
        assert_eq!(
            profile.artist_weights.get(&("spotify".into(), "shared-artist".into())),
            Some(&100)
        );
        assert_eq!(
            profile.artist_weights.get(&("ytmusic".into(), "shared-artist".into())),
            None
        );

        let ranked = rank_personalized(
            &profile,
            &[
                ProviderTrack::new("ytmusic", &ytm_track),
                ProviderTrack::new("spotify", &sp_track),
            ],
            10,
        );
        assert_eq!(ranked.len(), 1);
        assert_eq!(ranked[0].0.provider, "spotify");

        let similar = rank_similar(
            &[ProviderTrack::new("spotify", &sp_track)],
            &[
                ProviderTrack::new("ytmusic", &ytm_track),
                ProviderTrack::new("ytmusic", &ytm_other),
            ],
            10,
        );
        assert!(similar.is_empty());
    }

    #[test]
    fn local_events_and_favorites_build_provider_scoped_recency_profile() {
        let mut data = LocalMusicData::default();
        data.favorites.insert("ytmusic:favorite".into());
        data.history = vec![
            ListeningRecord {
                provider: "ytmusic".into(),
                track_id: "old".into(),
                played_at_unix: 1_000,
                listened_seconds: 30,
            },
            ListeningRecord {
                provider: "ytmusic".into(),
                track_id: "recent".into(),
                played_at_unix: 900_000,
                listened_seconds: 30,
            },
            ListeningRecord {
                provider: "ytmusic".into(),
                track_id: "future".into(),
                played_at_unix: 2_000_000,
                listened_seconds: 30,
            },
            ListeningRecord {
                provider: "spotify".into(),
                track_id: "recent".into(),
                played_at_unix: 900_000,
                listened_seconds: 30,
            },
        ];
        let raw_tracks = [
            track("favorite", &[("Artist A", Some("artist-a"))], None),
            track("old", &[("Artist B", Some("artist-b"))], None),
            track("recent", &[("Artist C", Some("artist-c"))], None),
            track("future", &[("Artist D", Some("artist-d"))], None),
        ];
        let metadata: Vec<_> = raw_tracks
            .iter()
            .map(|t| ProviderTrack::new("ytmusic", t))
            .collect();
        let profile = analyze_listening(&data, &metadata, 1_000_000);
        assert_eq!(profile.valid_events, 3);
        assert_eq!(
            profile
                .artist_weights
                .get(&("ytmusic".into(), "artist-a".into())),
            Some(&100)
        );
        assert!(
            profile
                .track_weights
                .get(&("ytmusic".into(), "recent".into()))
                .unwrap()
                > profile
                    .track_weights
                    .get(&("ytmusic".into(), "old".into()))
                    .unwrap()
        );
        assert!(
            !profile
                .track_weights
                .contains_key(&("ytmusic".into(), "future".into()))
        );
        assert!(
            profile
                .track_weights
                .contains_key(&("spotify".into(), "recent".into()))
        );

        let recommendations = rank_personalized(&profile, &metadata, 10);
        assert_eq!(recommendations.first().unwrap().0.track.id, "favorite");
    }

    #[test]
    fn ranking_scales_to_ten_thousand_candidates() {
        let seed = track("seed", &[("Artist", Some("a"))], None);
        let raw: Vec<Track> = (0..10_000)
            .map(|i| track(&format!("c{i}"), &[("Artist", Some("a"))], None))
            .collect();
        let candidates: Vec<_> = raw
            .iter()
            .map(|t| ProviderTrack::new("ytmusic", t))
            .collect();
        let start = Instant::now();
        let ranked = rank_similar(&[ProviderTrack::new("ytmusic", &seed)], &candidates, 50);
        assert_eq!(ranked.len(), 50);
        assert!(start.elapsed().as_secs_f32() < 5.0, "ranking took too long");
    }

    #[test]
    fn real_genre_and_related_artist_signals_rank_candidates_without_fabrication() {
        let mut data = LocalMusicData::default();
        data.favorites.insert("ytmusic:seed".into());
        let seed = track("seed", &[("Daft Punk", Some("a1"))], None);
        let rel_cand = track("rel", &[("Justice", Some("a2"))], None);
        let genre_cand = track("gen", &[("Kavinsky", Some("a3"))], None);
        let unrelated = track("other", &[("Mozart", Some("a4"))], None);

        let mut genres = HashMap::new();
        genres.insert("daft punk".into(), vec!["Electronic".into(), "French House".into()]);
        genres.insert("kavinsky".into(), vec!["electronic".into()]);
        genres.insert("mozart".into(), vec!["Classical".into()]);

        let mut related = HashMap::new();
        related.insert("daft punk".into(), vec!["Justice".into()]);

        let meta = [ProviderTrack::new("ytmusic", &seed)];
        let profile = analyze_listening_with_signals(&data, &meta, &genres, &related, 1_000_000);
        assert!(profile.genre_weights.contains_key("electronic"));
        assert!(profile.related_artist_weights.contains_key("justice"));

        let candidates = [
            ProviderTrack::new("ytmusic", &unrelated),
            ProviderTrack::new("ytmusic", &genre_cand),
            ProviderTrack::new("ytmusic", &rel_cand),
        ];
        let ranked = rank_personalized_with_signals(&profile, &candidates, &genres, 10);
        assert_eq!(
            ranked.iter().map(|(c, _)| c.track.id.as_str()).collect::<Vec<_>>(),
            ["rel", "gen"]
        );
        assert_eq!(ranked[0].1, 35);
        assert_eq!(ranked[1].1, 15);
    }
}

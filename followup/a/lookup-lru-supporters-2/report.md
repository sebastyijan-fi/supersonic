# Simulation report

1000 listeners, 5000 artists, 90 days of which the first 30 are warm-up, seed 1.

These numbers come from a model. What the model assumes is in
`docs/decisions/0016-simulator-model.md`; the scenario is in `scenario.txt`
next to this file, and running it again gives the same numbers.

## Headlines

- **Traffic served by peers:** 76.3% of fetched audio bytes (76.3% in the last 30 days). Artist origins 23.7%, fallback origin 0.0%.
- **Plays:** 1876938, of which 71.9% were already on the device and 1733 (0.1%) found no source.
- **Time to first audio** (plays that needed the network): p50 378 ms, p95 1076 ms, p99 1556 ms.
- **Gini of artist earnings:** 0.798 (it would be 0.783 if subscriptions were pooled).
- **Gini of serving load across listener devices:** 0.722. Phones uploaded 17.2%, laptops 34.0%, supporters 48.9%.
- **Hash failures:** 279.
- **Origin bandwidth:** 482193 MB in total; busiest hour of any origin 0.1 Mbit/s. Fallback origin 0 MB.
- **Bottom tenth of artists:** 47 MB per origin, 67.1% of their audio came from an origin or the fallback.
- **Top tenth of artists:** 205 MB per origin, 8.6% of their audio came from an origin or the fallback.

## All numbers

| Metric | Value |
|---|---:|
| days_measured | 60 |
| events | 4450035 |
| plays | 1876938 |
| plays_already_on_device_percent | 71.9 |
| plays_needing_network | 525365 |
| plays_failed | 1733 |
| plays_failed_percent | 0.1 |
| peer_served_percent | 76.3 |
| peer_served_percent_last_30_days | 76.3 |
| origin_served_percent | 23.7 |
| fallback_served_percent | 0.0 |
| share_of_bytes_at_64k_percent | 17.4 |
| peer_served_percent_at_64k | 47.1 |
| peer_served_percent_at_128k | 82.5 |
| relayed_share_of_peer_traffic_percent | 5.2 |
| first_audio_from_a_peer_percent | 36.7 |
| plays_with_start_fetched_ahead_percent | 0.0 |
| ttfa_ms_p50 | 378 |
| ttfa_ms_p95 | 1076 |
| ttfa_ms_p99 | 1556 |
| ttfa_all_plays_ms_p50 | 0 |
| ttfa_all_plays_ms_p95 | 786 |
| ttfa_all_plays_ms_p99 | 1186 |
| gini_artist_earnings | 0.798 |
| gini_artist_earnings_if_pooled | 0.783 |
| gini_serving_load | 0.722 |
| upload_by_phones_percent | 17.2 |
| upload_by_laptops_percent | 34.0 |
| upload_by_supporters_percent | 48.9 |
| hash_failures | 279 |
| wasted_mb | 4 |
| fetched_gb | 2035.9 |
| origin_gb | 482.1 |
| mobile_data_gb | 356.5 |
| origin_mb | 482193 |
| fallback_mb | 0 |
| origin_peak_hour_mbit | 0.1 |
| top_tenth_share_of_plays_percent | 74.4 |
| top_tenth_origin_mb_per_artist | 205 |
| top_tenth_fallback_mb_per_artist | 0 |
| top_tenth_origin_and_fallback_share_percent | 8.6 |
| top_tenth_origin_peak_hour_mbit | 0.1 |
| bottom_tenth_share_of_plays_percent | 0.9 |
| bottom_tenth_origin_mb_per_artist | 47 |
| bottom_tenth_fallback_mb_per_artist | 0 |
| bottom_tenth_origin_and_fallback_share_percent | 67.1 |
| bottom_tenth_origin_peak_hour_mbit | 0.1 |
| peer_served_percent_artists_decile_1 | 91.4 |
| peer_served_percent_artists_decile_2 | 70.8 |
| peer_served_percent_artists_decile_3 | 61.0 |
| peer_served_percent_artists_decile_4 | 51.7 |
| peer_served_percent_artists_decile_5 | 48.9 |
| peer_served_percent_artists_decile_6 | 43.7 |
| peer_served_percent_artists_decile_7 | 39.9 |
| peer_served_percent_artists_decile_8 | 38.2 |
| peer_served_percent_artists_decile_9 | 36.2 |
| peer_served_percent_artists_decile_10 | 32.9 |
| no_online_holder_percent_artists_decile_1 | 9.8 |
| no_online_holder_percent_artists_decile_2 | 32.3 |
| no_online_holder_percent_artists_decile_3 | 41.3 |
| no_online_holder_percent_artists_decile_4 | 49.7 |
| no_online_holder_percent_artists_decile_5 | 52.7 |
| no_online_holder_percent_artists_decile_6 | 57.2 |
| no_online_holder_percent_artists_decile_7 | 60.9 |
| no_online_holder_percent_artists_decile_8 | 61.9 |
| no_online_holder_percent_artists_decile_9 | 64.2 |
| no_online_holder_percent_artists_decile_10 | 67.3 |
| no_online_holder_percent | 25.5 |
| gini_artist_plays | 0.782 |
| gini_origin_bytes_per_play | 0.360 |
| active_releases | 13004 |
| availability_percent | 74.6 |
| availability_if_independent_percent | 77.6 |
| active_catalogue_99_percent_available_percent | 17.7 |
| active_catalogue_99_percent_available_if_independent_percent | 20.8 |
| availability_64k_percent | 24.4 |
| availability_64k_if_independent_percent | 25.8 |
| active_catalogue_99_percent_available_64k_percent | 0.8 |
| active_catalogue_99_percent_available_64k_if_independent_percent | 1.3 |
| replication_exponent | 0.73 |
| peak_hour_of_day | 11 |
| peak_hour_demand_mbit | 5.4 |
| peak_hour_peer_upload_capacity_mbit | 1118.8 |
| peak_hour_capacity_over_demand | 205.8 |
| peak_hour_peer_served_percent | 76.3 |
| sketch_overlap_error_rms | 0.000 |
| sketch_true_overlap_mean | 0.000 |
| mobile_data_plays_needing_network | 155415 |
| mobile_data_radio_wakeups_per_play | 1.0 |
| mobile_data_mb | 356545 |
| mobile_data_radio_joules_per_play | 12.2 |
| second_requests_sent_by_hedging | 0 |
| holder_lookups | 424998 |
| origin_mb_for_starts_during_lookups | 6506 |
| hours_a_revoked_release_can_still_be_served | 24 |
| status_requests_per_origin_per_day | 120 |
| status_requests_to_fallback | 0 |
| evictions | 437433 |
| refused_requests | 19192 |
| attempts_on_sources_that_had_gone | 1714 |
| transfers_cut_by_source_leaving | 302 |
| times_neighbours_were_asked_for_a_track | 667168 |
| neighbours_told_each_time | 9.9 |
| peers_that_saw_a_listeners_whole_library | 0 |
| cohorts | 0 |
| smallest_cohort | n/a |
| takedowns | 6 |
| takedown_copies_on_listener_devices | 517 |
| takedown_online_holders_minutes_p50 | 370 |
| takedown_online_holders_minutes_p90 | 1255 |
| takedown_online_holders_minutes_max | 1882 |
| takedown_all_holders_hours_p90 | 13 |
| takedown_holders_never_told | 0 |
| unallocated_subscription_cents | 0 |

Per day: `daily.csv`. Per artist: `artists.csv`.

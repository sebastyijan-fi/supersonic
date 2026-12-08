# Simulation report

1000 listeners, 5000 artists, 90 days of which the first 30 are warm-up, seed 1.

These numbers come from a model. What the model assumes is in
`docs/decisions/0016-simulator-model.md`; the scenario is in `scenario.txt`
next to this file, and running it again gives the same numbers.

## Headlines

- **Traffic served by peers:** 80.7% of fetched audio bytes (80.5% in the last 30 days). Artist origins 19.3%, fallback origin 0.0%.
- **Plays:** 1937590, of which 72.2% were already on the device and 34513 (1.8%) found no source.
- **Time to first audio** (plays that needed the network): p50 348 ms, p95 866 ms, p99 1252 ms.
- **Gini of artist earnings:** 0.797 (it would be 0.783 if subscriptions were pooled).
- **Gini of serving load across listener devices:** 0.738. Phones uploaded 12.4%, laptops 19.1%, supporters 68.5%.
- **Hash failures:** 370.
- **Origin bandwidth:** 385397 MB in total; busiest hour of any origin 0.1 Mbit/s. Fallback origin 0 MB.
- **Bottom tenth of artists:** 39 MB per origin, 58.4% of their audio came from an origin or the fallback.
- **Top tenth of artists:** 162 MB per origin, 6.9% of their audio came from an origin or the fallback.

## All numbers

| Metric | Value |
|---|---:|
| days_measured | 60 |
| events | 4745928 |
| plays | 1937590 |
| plays_already_on_device_percent | 72.2 |
| plays_needing_network | 504222 |
| plays_failed | 34513 |
| plays_failed_percent | 1.8 |
| peer_served_percent | 80.7 |
| peer_served_percent_last_30_days | 80.5 |
| origin_served_percent | 19.3 |
| fallback_served_percent | 0.0 |
| share_of_bytes_at_64k_percent | 14.9 |
| peer_served_percent_at_64k | 45.3 |
| peer_served_percent_at_128k | 86.9 |
| relayed_share_of_peer_traffic_percent | 4.2 |
| first_audio_from_a_peer_percent | 38.4 |
| plays_with_start_fetched_ahead_percent | 0.0 |
| ttfa_ms_p50 | 348 |
| ttfa_ms_p95 | 866 |
| ttfa_ms_p99 | 1252 |
| ttfa_all_plays_ms_p50 | 0 |
| ttfa_all_plays_ms_p95 | 742 |
| ttfa_all_plays_ms_p99 | 990 |
| gini_artist_earnings | 0.797 |
| gini_artist_earnings_if_pooled | 0.783 |
| gini_serving_load | 0.738 |
| upload_by_phones_percent | 12.4 |
| upload_by_laptops_percent | 19.1 |
| upload_by_supporters_percent | 68.5 |
| hash_failures | 370 |
| wasted_mb | 6 |
| fetched_gb | 1994.0 |
| origin_gb | 385.3 |
| mobile_data_gb | 300.7 |
| origin_mb | 385397 |
| fallback_mb | 0 |
| origin_peak_hour_mbit | 0.1 |
| top_tenth_share_of_plays_percent | 74.5 |
| top_tenth_origin_mb_per_artist | 162 |
| top_tenth_fallback_mb_per_artist | 0 |
| top_tenth_origin_and_fallback_share_percent | 6.9 |
| top_tenth_origin_peak_hour_mbit | 0.1 |
| bottom_tenth_share_of_plays_percent | 0.9 |
| bottom_tenth_origin_mb_per_artist | 39 |
| bottom_tenth_fallback_mb_per_artist | 0 |
| bottom_tenth_origin_and_fallback_share_percent | 58.4 |
| bottom_tenth_origin_peak_hour_mbit | 0.1 |
| peer_served_percent_artists_decile_1 | 93.1 |
| peer_served_percent_artists_decile_2 | 77.6 |
| peer_served_percent_artists_decile_3 | 69.2 |
| peer_served_percent_artists_decile_4 | 61.1 |
| peer_served_percent_artists_decile_5 | 56.1 |
| peer_served_percent_artists_decile_6 | 54.1 |
| peer_served_percent_artists_decile_7 | 48.7 |
| peer_served_percent_artists_decile_8 | 47.3 |
| peer_served_percent_artists_decile_9 | 43.2 |
| peer_served_percent_artists_decile_10 | 41.6 |
| no_online_holder_percent_artists_decile_1 | 9.5 |
| no_online_holder_percent_artists_decile_2 | 27.2 |
| no_online_holder_percent_artists_decile_3 | 34.8 |
| no_online_holder_percent_artists_decile_4 | 41.9 |
| no_online_holder_percent_artists_decile_5 | 46.1 |
| no_online_holder_percent_artists_decile_6 | 47.9 |
| no_online_holder_percent_artists_decile_7 | 53.2 |
| no_online_holder_percent_artists_decile_8 | 53.7 |
| no_online_holder_percent_artists_decile_9 | 57.4 |
| no_online_holder_percent_artists_decile_10 | 58.9 |
| no_online_holder_percent | 22.8 |
| gini_artist_plays | 0.782 |
| gini_origin_bytes_per_play | 0.388 |
| active_releases | 13015 |
| availability_percent | 86.1 |
| availability_if_independent_percent | 86.9 |
| active_catalogue_99_percent_available_percent | 37.6 |
| active_catalogue_99_percent_available_if_independent_percent | 38.1 |
| availability_64k_percent | 22.9 |
| availability_64k_if_independent_percent | 24.1 |
| active_catalogue_99_percent_available_64k_percent | 0.7 |
| active_catalogue_99_percent_available_64k_if_independent_percent | 1.2 |
| replication_exponent | 0.75 |
| peak_hour_of_day | 12 |
| peak_hour_demand_mbit | 5.2 |
| peak_hour_peer_upload_capacity_mbit | 2401.3 |
| peak_hour_capacity_over_demand | 458.7 |
| peak_hour_peer_served_percent | 81.6 |
| sketch_overlap_error_rms | 0.000 |
| sketch_true_overlap_mean | 0.000 |
| mobile_data_plays_needing_network | 130586 |
| mobile_data_radio_wakeups_per_play | 1.0 |
| mobile_data_mb | 300715 |
| mobile_data_radio_joules_per_play | 12.2 |
| second_requests_sent_by_hedging | 0 |
| holder_lookups | 396288 |
| lookups_answered_by_a_mirror | 0 |
| lookups_unanswered_remembered_holders_tried | 0 |
| lookups_unanswered_nothing_to_try | 45488 |
| origin_mb_for_starts_during_lookups | 6557 |
| hours_a_revoked_release_can_still_be_served | 24 |
| status_requests_per_origin_per_day | 134 |
| status_requests_to_fallback | 0 |
| evictions | 390956 |
| refused_requests | 15412 |
| attempts_on_sources_that_had_gone | 34210 |
| transfers_cut_by_source_leaving | 219 |
| times_neighbours_were_asked_for_a_track | 683181 |
| neighbours_told_each_time | 9.9 |
| peers_that_saw_a_listeners_whole_library | 0 |
| cohorts | 0 |
| smallest_cohort | n/a |
| takedowns | 6 |
| takedown_copies_on_listener_devices | 525 |
| takedown_online_holders_minutes_p50 | 313 |
| takedown_online_holders_minutes_p90 | 1049 |
| takedown_online_holders_minutes_max | 2117 |
| takedown_all_holders_hours_p90 | 18 |
| takedown_holders_never_told | 0 |
| unallocated_subscription_cents | 0 |

Per day: `daily.csv`. Per artist: `artists.csv`.

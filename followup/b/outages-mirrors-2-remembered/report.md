# Simulation report

1000 listeners, 5000 artists, 90 days of which the first 30 are warm-up, seed 1.

These numbers come from a model. What the model assumes is in
`docs/decisions/0016-simulator-model.md`; the scenario is in `scenario.txt`
next to this file, and running it again gives the same numbers.

## Headlines

- **Traffic served by peers:** 81.4% of fetched audio bytes (81.2% in the last 30 days). Artist origins 18.6%, fallback origin 0.0%.
- **Plays:** 1937590, of which 72.5% were already on the device and 13644 (0.7%) found no source.
- **Time to first audio** (plays that needed the network): p50 362 ms, p95 1216 ms, p99 2142 ms.
- **Gini of artist earnings:** 0.797 (it would be 0.783 if subscriptions were pooled).
- **Gini of serving load across listener devices:** 0.733. Phones uploaded 12.9%, laptops 19.4%, supporters 67.8%.
- **Hash failures:** 368.
- **Origin bandwidth:** 381954 MB in total; busiest hour of any origin 0.1 Mbit/s. Fallback origin 0 MB.
- **Bottom tenth of artists:** 39 MB per origin, 56.3% of their audio came from an origin or the fallback.
- **Top tenth of artists:** 159 MB per origin, 6.6% of their audio came from an origin or the fallback.

## All numbers

| Metric | Value |
|---|---:|
| days_measured | 60 |
| events | 4773550 |
| plays | 1937590 |
| plays_already_on_device_percent | 72.5 |
| plays_needing_network | 519791 |
| plays_failed | 13644 |
| plays_failed_percent | 0.7 |
| peer_served_percent | 81.4 |
| peer_served_percent_last_30_days | 81.2 |
| origin_served_percent | 18.6 |
| fallback_served_percent | 0.0 |
| share_of_bytes_at_64k_percent | 15.1 |
| peer_served_percent_at_64k | 47.6 |
| peer_served_percent_at_128k | 87.4 |
| relayed_share_of_peer_traffic_percent | 4.2 |
| first_audio_from_a_peer_percent | 41.3 |
| plays_with_start_fetched_ahead_percent | 0.0 |
| ttfa_ms_p50 | 362 |
| ttfa_ms_p95 | 1216 |
| ttfa_ms_p99 | 2142 |
| ttfa_all_plays_ms_p50 | 0 |
| ttfa_all_plays_ms_p95 | 772 |
| ttfa_all_plays_ms_p99 | 1346 |
| gini_artist_earnings | 0.797 |
| gini_artist_earnings_if_pooled | 0.783 |
| gini_serving_load | 0.733 |
| upload_by_phones_percent | 12.9 |
| upload_by_laptops_percent | 19.4 |
| upload_by_supporters_percent | 67.8 |
| hash_failures | 368 |
| wasted_mb | 6 |
| fetched_gb | 2053.1 |
| origin_gb | 381.9 |
| mobile_data_gb | 312.3 |
| origin_mb | 381954 |
| fallback_mb | 0 |
| origin_peak_hour_mbit | 0.1 |
| top_tenth_share_of_plays_percent | 74.5 |
| top_tenth_origin_mb_per_artist | 159 |
| top_tenth_fallback_mb_per_artist | 0 |
| top_tenth_origin_and_fallback_share_percent | 6.6 |
| top_tenth_origin_peak_hour_mbit | 0.1 |
| bottom_tenth_share_of_plays_percent | 0.9 |
| bottom_tenth_origin_mb_per_artist | 39 |
| bottom_tenth_fallback_mb_per_artist | 0 |
| bottom_tenth_origin_and_fallback_share_percent | 56.3 |
| bottom_tenth_origin_peak_hour_mbit | 0.1 |
| peer_served_percent_artists_decile_1 | 93.4 |
| peer_served_percent_artists_decile_2 | 78.6 |
| peer_served_percent_artists_decile_3 | 70.7 |
| peer_served_percent_artists_decile_4 | 62.7 |
| peer_served_percent_artists_decile_5 | 57.9 |
| peer_served_percent_artists_decile_6 | 56.1 |
| peer_served_percent_artists_decile_7 | 50.6 |
| peer_served_percent_artists_decile_8 | 49.1 |
| peer_served_percent_artists_decile_9 | 45.2 |
| peer_served_percent_artists_decile_10 | 43.7 |
| no_online_holder_percent_artists_decile_1 | 9.4 |
| no_online_holder_percent_artists_decile_2 | 27.4 |
| no_online_holder_percent_artists_decile_3 | 35.0 |
| no_online_holder_percent_artists_decile_4 | 42.1 |
| no_online_holder_percent_artists_decile_5 | 46.4 |
| no_online_holder_percent_artists_decile_6 | 48.3 |
| no_online_holder_percent_artists_decile_7 | 53.5 |
| no_online_holder_percent_artists_decile_8 | 54.2 |
| no_online_holder_percent_artists_decile_9 | 57.4 |
| no_online_holder_percent_artists_decile_10 | 59.1 |
| no_online_holder_percent | 22.8 |
| gini_artist_plays | 0.782 |
| gini_origin_bytes_per_play | 0.389 |
| active_releases | 13015 |
| availability_percent | 86.3 |
| availability_if_independent_percent | 87.1 |
| active_catalogue_99_percent_available_percent | 38.3 |
| active_catalogue_99_percent_available_if_independent_percent | 38.8 |
| availability_64k_percent | 22.4 |
| availability_64k_if_independent_percent | 23.6 |
| active_catalogue_99_percent_available_64k_percent | 0.7 |
| active_catalogue_99_percent_available_64k_if_independent_percent | 1.2 |
| replication_exponent | 0.75 |
| peak_hour_of_day | 12 |
| peak_hour_demand_mbit | 5.3 |
| peak_hour_peer_upload_capacity_mbit | 2401.3 |
| peak_hour_capacity_over_demand | 446.0 |
| peak_hour_peer_served_percent | 82.2 |
| sketch_overlap_error_rms | 0.000 |
| sketch_true_overlap_mean | 0.000 |
| mobile_data_plays_needing_network | 136204 |
| mobile_data_radio_wakeups_per_play | 1.0 |
| mobile_data_mb | 312315 |
| mobile_data_radio_joules_per_play | 12.2 |
| second_requests_sent_by_hedging | 0 |
| holder_lookups | 432287 |
| lookups_answered_by_a_mirror | 42100 |
| lookups_unanswered_remembered_holders_tried | 27 |
| lookups_unanswered_nothing_to_try | 318 |
| origin_mb_for_starts_during_lookups | 6399 |
| hours_a_revoked_release_can_still_be_served | 24 |
| status_requests_per_origin_per_day | 132 |
| status_requests_to_fallback | 0 |
| evictions | 397903 |
| refused_requests | 20791 |
| attempts_on_sources_that_had_gone | 32783 |
| transfers_cut_by_source_leaving | 234 |
| times_neighbours_were_asked_for_a_track | 676029 |
| neighbours_told_each_time | 9.9 |
| peers_that_saw_a_listeners_whole_library | 0 |
| cohorts | 0 |
| smallest_cohort | n/a |
| takedowns | 6 |
| takedown_copies_on_listener_devices | 524 |
| takedown_online_holders_minutes_p50 | 305 |
| takedown_online_holders_minutes_p90 | 923 |
| takedown_online_holders_minutes_max | 2117 |
| takedown_all_holders_hours_p90 | 18 |
| takedown_holders_never_told | 0 |
| unallocated_subscription_cents | 0 |

Per day: `daily.csv`. Per artist: `artists.csv`.

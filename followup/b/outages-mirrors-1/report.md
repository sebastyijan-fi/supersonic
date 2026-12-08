# Simulation report

1000 listeners, 5000 artists, 90 days of which the first 30 are warm-up, seed 1.

These numbers come from a model. What the model assumes is in
`docs/decisions/0016-simulator-model.md`; the scenario is in `scenario.txt`
next to this file, and running it again gives the same numbers.

## Headlines

- **Traffic served by peers:** 81.3% of fetched audio bytes (81.2% in the last 30 days). Artist origins 18.7%, fallback origin 0.0%.
- **Plays:** 1937590, of which 72.4% were already on the device and 15367 (0.8%) found no source.
- **Time to first audio** (plays that needed the network): p50 362 ms, p95 1186 ms, p99 1843 ms.
- **Gini of artist earnings:** 0.797 (it would be 0.783 if subscriptions were pooled).
- **Gini of serving load across listener devices:** 0.733. Phones uploaded 12.8%, laptops 19.3%, supporters 67.9%.
- **Hash failures:** 338.
- **Origin bandwidth:** 382354 MB in total; busiest hour of any origin 0.1 Mbit/s. Fallback origin 0 MB.
- **Bottom tenth of artists:** 39 MB per origin, 56.4% of their audio came from an origin or the fallback.
- **Top tenth of artists:** 160 MB per origin, 6.7% of their audio came from an origin or the fallback.

## All numbers

| Metric | Value |
|---|---:|
| days_measured | 60 |
| events | 4771452 |
| plays | 1937590 |
| plays_already_on_device_percent | 72.4 |
| plays_needing_network | 518612 |
| plays_failed | 15367 |
| plays_failed_percent | 0.8 |
| peer_served_percent | 81.3 |
| peer_served_percent_last_30_days | 81.2 |
| origin_served_percent | 18.7 |
| fallback_served_percent | 0.0 |
| share_of_bytes_at_64k_percent | 15.0 |
| peer_served_percent_at_64k | 47.4 |
| peer_served_percent_at_128k | 87.3 |
| relayed_share_of_peer_traffic_percent | 4.3 |
| first_audio_from_a_peer_percent | 41.2 |
| plays_with_start_fetched_ahead_percent | 0.0 |
| ttfa_ms_p50 | 362 |
| ttfa_ms_p95 | 1186 |
| ttfa_ms_p99 | 1843 |
| ttfa_all_plays_ms_p50 | 0 |
| ttfa_all_plays_ms_p95 | 772 |
| ttfa_all_plays_ms_p99 | 1302 |
| gini_artist_earnings | 0.797 |
| gini_artist_earnings_if_pooled | 0.783 |
| gini_serving_load | 0.733 |
| upload_by_phones_percent | 12.8 |
| upload_by_laptops_percent | 19.3 |
| upload_by_supporters_percent | 67.9 |
| hash_failures | 338 |
| wasted_mb | 5 |
| fetched_gb | 2048.8 |
| origin_gb | 382.3 |
| mobile_data_gb | 311.3 |
| origin_mb | 382354 |
| fallback_mb | 0 |
| origin_peak_hour_mbit | 0.1 |
| top_tenth_share_of_plays_percent | 74.5 |
| top_tenth_origin_mb_per_artist | 160 |
| top_tenth_fallback_mb_per_artist | 0 |
| top_tenth_origin_and_fallback_share_percent | 6.7 |
| top_tenth_origin_peak_hour_mbit | 0.1 |
| bottom_tenth_share_of_plays_percent | 0.9 |
| bottom_tenth_origin_mb_per_artist | 39 |
| bottom_tenth_fallback_mb_per_artist | 0 |
| bottom_tenth_origin_and_fallback_share_percent | 56.4 |
| bottom_tenth_origin_peak_hour_mbit | 0.1 |
| peer_served_percent_artists_decile_1 | 93.3 |
| peer_served_percent_artists_decile_2 | 78.5 |
| peer_served_percent_artists_decile_3 | 70.6 |
| peer_served_percent_artists_decile_4 | 62.6 |
| peer_served_percent_artists_decile_5 | 57.8 |
| peer_served_percent_artists_decile_6 | 56.0 |
| peer_served_percent_artists_decile_7 | 50.4 |
| peer_served_percent_artists_decile_8 | 48.9 |
| peer_served_percent_artists_decile_9 | 45.1 |
| peer_served_percent_artists_decile_10 | 43.6 |
| no_online_holder_percent_artists_decile_1 | 9.4 |
| no_online_holder_percent_artists_decile_2 | 27.4 |
| no_online_holder_percent_artists_decile_3 | 35.0 |
| no_online_holder_percent_artists_decile_4 | 42.1 |
| no_online_holder_percent_artists_decile_5 | 46.4 |
| no_online_holder_percent_artists_decile_6 | 48.3 |
| no_online_holder_percent_artists_decile_7 | 53.5 |
| no_online_holder_percent_artists_decile_8 | 54.1 |
| no_online_holder_percent_artists_decile_9 | 57.4 |
| no_online_holder_percent_artists_decile_10 | 59.1 |
| no_online_holder_percent | 22.8 |
| gini_artist_plays | 0.782 |
| gini_origin_bytes_per_play | 0.389 |
| active_releases | 13015 |
| availability_percent | 86.3 |
| availability_if_independent_percent | 87.1 |
| active_catalogue_99_percent_available_percent | 38.2 |
| active_catalogue_99_percent_available_if_independent_percent | 38.7 |
| availability_64k_percent | 22.5 |
| availability_64k_if_independent_percent | 23.6 |
| active_catalogue_99_percent_available_64k_percent | 0.7 |
| active_catalogue_99_percent_available_64k_if_independent_percent | 1.2 |
| replication_exponent | 0.75 |
| peak_hour_of_day | 12 |
| peak_hour_demand_mbit | 5.3 |
| peak_hour_peer_upload_capacity_mbit | 2401.3 |
| peak_hour_capacity_over_demand | 447.0 |
| peak_hour_peer_served_percent | 82.2 |
| sketch_overlap_error_rms | 0.000 |
| sketch_true_overlap_mean | 0.000 |
| mobile_data_plays_needing_network | 135720 |
| mobile_data_radio_wakeups_per_play | 1.0 |
| mobile_data_mb | 311370 |
| mobile_data_radio_joules_per_play | 12.2 |
| second_requests_sent_by_hedging | 0 |
| holder_lookups | 429241 |
| lookups_answered_by_a_mirror | 38790 |
| lookups_unanswered_remembered_holders_tried | 0 |
| lookups_unanswered_nothing_to_try | 3927 |
| origin_mb_for_starts_during_lookups | 6402 |
| hours_a_revoked_release_can_still_be_served | 24 |
| status_requests_per_origin_per_day | 132 |
| status_requests_to_fallback | 0 |
| evictions | 397409 |
| refused_requests | 19949 |
| attempts_on_sources_that_had_gone | 32777 |
| transfers_cut_by_source_leaving | 226 |
| times_neighbours_were_asked_for_a_track | 676712 |
| neighbours_told_each_time | 9.9 |
| peers_that_saw_a_listeners_whole_library | 0 |
| cohorts | 0 |
| smallest_cohort | n/a |
| takedowns | 6 |
| takedown_copies_on_listener_devices | 524 |
| takedown_online_holders_minutes_p50 | 284 |
| takedown_online_holders_minutes_p90 | 831 |
| takedown_online_holders_minutes_max | 2117 |
| takedown_all_holders_hours_p90 | 18 |
| takedown_holders_never_told | 0 |
| unallocated_subscription_cents | 0 |

Per day: `daily.csv`. Per artist: `artists.csv`.

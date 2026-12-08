# Simulation report

1000 listeners, 5000 artists, 90 days of which the first 30 are warm-up, seed 1.

These numbers come from a model. What the model assumes is in
`docs/decisions/0016-simulator-model.md`; the scenario is in `scenario.txt`
next to this file, and running it again gives the same numbers.

## Headlines

- **Traffic served by peers:** 81.5% of fetched audio bytes (81.9% in the last 30 days). Artist origins 18.5%, fallback origin 0.0%.
- **Plays:** 1937590, of which 71.7% were already on the device and 1754 (0.1%) found no source.
- **Time to first audio** (plays that needed the network): p50 348 ms, p95 866 ms, p99 1252 ms.
- **Gini of artist earnings:** 0.797 (it would be 0.783 if subscriptions were pooled).
- **Gini of serving load across listener devices:** 0.727. Phones uploaded 13.5%, laptops 18.8%, supporters 67.7%.
- **Hash failures:** 383.
- **Origin bandwidth:** 393585 MB in total; busiest hour of any origin 0.1 Mbit/s. Fallback origin 0 MB.
- **Bottom tenth of artists:** 41 MB per origin, 56.9% of their audio came from an origin or the fallback.
- **Top tenth of artists:** 170 MB per origin, 6.7% of their audio came from an origin or the fallback.

## All numbers

| Metric | Value |
|---|---:|
| days_measured | 60 |
| events | 4568455 |
| plays | 1937590 |
| plays_already_on_device_percent | 71.7 |
| plays_needing_network | 545918 |
| plays_failed | 1754 |
| plays_failed_percent | 0.1 |
| peer_served_percent | 81.5 |
| peer_served_percent_last_30_days | 81.9 |
| origin_served_percent | 18.5 |
| fallback_served_percent | 0.0 |
| share_of_bytes_at_64k_percent | 15.8 |
| peer_served_percent_at_64k | 49.6 |
| peer_served_percent_at_128k | 87.5 |
| relayed_share_of_peer_traffic_percent | 4.4 |
| first_audio_from_a_peer_percent | 38.5 |
| plays_with_start_fetched_ahead_percent | 0.0 |
| ttfa_ms_p50 | 348 |
| ttfa_ms_p95 | 866 |
| ttfa_ms_p99 | 1252 |
| ttfa_all_plays_ms_p50 | 0 |
| ttfa_all_plays_ms_p95 | 742 |
| ttfa_all_plays_ms_p99 | 1062 |
| gini_artist_earnings | 0.797 |
| gini_artist_earnings_if_pooled | 0.783 |
| gini_serving_load | 0.727 |
| upload_by_phones_percent | 13.5 |
| upload_by_laptops_percent | 18.8 |
| upload_by_supporters_percent | 67.7 |
| hash_failures | 383 |
| wasted_mb | 6 |
| fetched_gb | 2132.9 |
| origin_gb | 393.5 |
| mobile_data_gb | 338.8 |
| origin_mb | 393585 |
| fallback_mb | 0 |
| origin_peak_hour_mbit | 0.1 |
| top_tenth_share_of_plays_percent | 74.5 |
| top_tenth_origin_mb_per_artist | 170 |
| top_tenth_fallback_mb_per_artist | 0 |
| top_tenth_origin_and_fallback_share_percent | 6.7 |
| top_tenth_origin_peak_hour_mbit | 0.1 |
| bottom_tenth_share_of_plays_percent | 0.9 |
| bottom_tenth_origin_mb_per_artist | 41 |
| bottom_tenth_fallback_mb_per_artist | 0 |
| bottom_tenth_origin_and_fallback_share_percent | 56.9 |
| bottom_tenth_origin_peak_hour_mbit | 0.1 |
| peer_served_percent_artists_decile_1 | 93.3 |
| peer_served_percent_artists_decile_2 | 78.3 |
| peer_served_percent_artists_decile_3 | 70.4 |
| peer_served_percent_artists_decile_4 | 62.4 |
| peer_served_percent_artists_decile_5 | 57.5 |
| peer_served_percent_artists_decile_6 | 55.5 |
| peer_served_percent_artists_decile_7 | 50.4 |
| peer_served_percent_artists_decile_8 | 48.6 |
| peer_served_percent_artists_decile_9 | 45.1 |
| peer_served_percent_artists_decile_10 | 43.1 |
| no_online_holder_percent_artists_decile_1 | 8.2 |
| no_online_holder_percent_artists_decile_2 | 25.7 |
| no_online_holder_percent_artists_decile_3 | 33.0 |
| no_online_holder_percent_artists_decile_4 | 39.9 |
| no_online_holder_percent_artists_decile_5 | 44.2 |
| no_online_holder_percent_artists_decile_6 | 46.1 |
| no_online_holder_percent_artists_decile_7 | 51.1 |
| no_online_holder_percent_artists_decile_8 | 52.2 |
| no_online_holder_percent_artists_decile_9 | 54.9 |
| no_online_holder_percent_artists_decile_10 | 57.1 |
| no_online_holder_percent | 20.5 |
| gini_artist_plays | 0.782 |
| gini_origin_bytes_per_play | 0.394 |
| active_releases | 13015 |
| availability_percent | 87.5 |
| availability_if_independent_percent | 88.2 |
| active_catalogue_99_percent_available_percent | 39.5 |
| active_catalogue_99_percent_available_if_independent_percent | 40.0 |
| availability_64k_percent | 27.4 |
| availability_64k_if_independent_percent | 28.9 |
| active_catalogue_99_percent_available_64k_percent | 0.7 |
| active_catalogue_99_percent_available_64k_if_independent_percent | 1.3 |
| replication_exponent | 0.72 |
| peak_hour_of_day | 12 |
| peak_hour_demand_mbit | 5.5 |
| peak_hour_peer_upload_capacity_mbit | 2401.3 |
| peak_hour_capacity_over_demand | 430.5 |
| peak_hour_peer_served_percent | 82.3 |
| sketch_overlap_error_rms | 0.000 |
| sketch_true_overlap_mean | 0.000 |
| mobile_data_plays_needing_network | 149246 |
| mobile_data_radio_wakeups_per_play | 1.0 |
| mobile_data_mb | 338821 |
| mobile_data_radio_joules_per_play | 12.2 |
| second_requests_sent_by_hedging | 0 |
| holder_lookups | 429200 |
| origin_mb_for_starts_during_lookups | 7341 |
| hours_a_revoked_release_can_still_be_served | 24 |
| status_requests_per_origin_per_day | 146 |
| status_requests_to_fallback | 0 |
| evictions | 414615 |
| refused_requests | 16600 |
| attempts_on_sources_that_had_gone | 1728 |
| transfers_cut_by_source_leaving | 247 |
| times_neighbours_were_asked_for_a_track | 689919 |
| neighbours_told_each_time | 9.9 |
| peers_that_saw_a_listeners_whole_library | 0 |
| cohorts | 0 |
| smallest_cohort | n/a |
| takedowns | 6 |
| takedown_copies_on_listener_devices | 528 |
| takedown_online_holders_minutes_p50 | 277 |
| takedown_online_holders_minutes_p90 | 831 |
| takedown_online_holders_minutes_max | 1882 |
| takedown_all_holders_hours_p90 | 12 |
| takedown_holders_never_told | 0 |
| unallocated_subscription_cents | 0 |

Per day: `daily.csv`. Per artist: `artists.csv`.

# Simulation report

1000 listeners, 5000 artists, 90 days of which the first 30 are warm-up, seed 1.

These numbers come from a model. What the model assumes is in
`docs/decisions/0016-simulator-model.md`; the scenario is in `scenario.txt`
next to this file, and running it again gives the same numbers.

## Headlines

- **Traffic served by peers:** 83.5% of fetched audio bytes (83.6% in the last 30 days). Artist origins 16.5%, fallback origin 0.0%.
- **Plays:** 1937590, of which 68.0% were already on the device and 1930 (0.1%) found no source.
- **Time to first audio** (plays that needed the network): p50 362 ms, p95 866 ms, p99 1252 ms.
- **Gini of artist earnings:** 0.797 (it would be 0.783 if subscriptions were pooled).
- **Gini of serving load across listener devices:** 0.713. Phones uploaded 15.0%, laptops 17.5%, supporters 67.5%.
- **Hash failures:** 422.
- **Origin bandwidth:** 386563 MB in total; busiest hour of any origin 0.1 Mbit/s. Fallback origin 0 MB.
- **Bottom tenth of artists:** 41 MB per origin, 56.1% of their audio came from an origin or the fallback.
- **Top tenth of artists:** 154 MB per origin, 5.3% of their audio came from an origin or the fallback.

## All numbers

| Metric | Value |
|---|---:|
| days_measured | 60 |
| events | 4641652 |
| plays | 1937590 |
| plays_already_on_device_percent | 68.0 |
| plays_needing_network | 617544 |
| plays_failed | 1930 |
| plays_failed_percent | 0.1 |
| peer_served_percent | 83.5 |
| peer_served_percent_last_30_days | 83.6 |
| origin_served_percent | 16.5 |
| fallback_served_percent | 0.0 |
| share_of_bytes_at_64k_percent | 16.5 |
| peer_served_percent_at_64k | 58.3 |
| peer_served_percent_at_128k | 88.5 |
| relayed_share_of_peer_traffic_percent | 4.7 |
| first_audio_from_a_peer_percent | 40.6 |
| plays_with_start_fetched_ahead_percent | 0.0 |
| ttfa_ms_p50 | 362 |
| ttfa_ms_p95 | 866 |
| ttfa_ms_p99 | 1252 |
| ttfa_all_plays_ms_p50 | 0 |
| ttfa_all_plays_ms_p95 | 756 |
| ttfa_all_plays_ms_p99 | 1076 |
| gini_artist_earnings | 0.797 |
| gini_artist_earnings_if_pooled | 0.783 |
| gini_serving_load | 0.713 |
| upload_by_phones_percent | 15.0 |
| upload_by_laptops_percent | 17.5 |
| upload_by_supporters_percent | 67.5 |
| hash_failures | 422 |
| wasted_mb | 6 |
| fetched_gb | 2340.8 |
| origin_gb | 386.5 |
| mobile_data_gb | 382.5 |
| origin_mb | 386563 |
| fallback_mb | 0 |
| origin_peak_hour_mbit | 0.1 |
| top_tenth_share_of_plays_percent | 74.5 |
| top_tenth_origin_mb_per_artist | 154 |
| top_tenth_fallback_mb_per_artist | 0 |
| top_tenth_origin_and_fallback_share_percent | 5.3 |
| top_tenth_origin_peak_hour_mbit | 0.1 |
| bottom_tenth_share_of_plays_percent | 0.9 |
| bottom_tenth_origin_mb_per_artist | 41 |
| bottom_tenth_fallback_mb_per_artist | 0 |
| bottom_tenth_origin_and_fallback_share_percent | 56.1 |
| bottom_tenth_origin_peak_hour_mbit | 0.1 |
| peer_served_percent_artists_decile_1 | 94.7 |
| peer_served_percent_artists_decile_2 | 79.8 |
| peer_served_percent_artists_decile_3 | 71.4 |
| peer_served_percent_artists_decile_4 | 63.4 |
| peer_served_percent_artists_decile_5 | 58.5 |
| peer_served_percent_artists_decile_6 | 56.5 |
| peer_served_percent_artists_decile_7 | 51.4 |
| peer_served_percent_artists_decile_8 | 49.4 |
| peer_served_percent_artists_decile_9 | 45.8 |
| peer_served_percent_artists_decile_10 | 43.9 |
| no_online_holder_percent_artists_decile_1 | 6.1 |
| no_online_holder_percent_artists_decile_2 | 23.3 |
| no_online_holder_percent_artists_decile_3 | 31.5 |
| no_online_holder_percent_artists_decile_4 | 38.5 |
| no_online_holder_percent_artists_decile_5 | 43.0 |
| no_online_holder_percent_artists_decile_6 | 44.8 |
| no_online_holder_percent_artists_decile_7 | 49.9 |
| no_online_holder_percent_artists_decile_8 | 51.2 |
| no_online_holder_percent_artists_decile_9 | 54.2 |
| no_online_holder_percent_artists_decile_10 | 56.2 |
| no_online_holder_percent | 17.7 |
| gini_artist_plays | 0.782 |
| gini_origin_bytes_per_play | 0.398 |
| active_releases | 13015 |
| availability_percent | 88.2 |
| availability_if_independent_percent | 88.7 |
| active_catalogue_99_percent_available_percent | 40.3 |
| active_catalogue_99_percent_available_if_independent_percent | 40.6 |
| availability_64k_percent | 35.2 |
| availability_64k_if_independent_percent | 37.2 |
| active_catalogue_99_percent_available_64k_percent | 1.5 |
| active_catalogue_99_percent_available_64k_if_independent_percent | 2.7 |
| replication_exponent | 0.70 |
| peak_hour_of_day | 12 |
| peak_hour_demand_mbit | 6.0 |
| peak_hour_peer_upload_capacity_mbit | 2401.3 |
| peak_hour_capacity_over_demand | 394.7 |
| peak_hour_peer_served_percent | 83.9 |
| sketch_overlap_error_rms | 0.000 |
| sketch_true_overlap_mean | 0.000 |
| mobile_data_plays_needing_network | 175609 |
| mobile_data_radio_wakeups_per_play | 1.0 |
| mobile_data_mb | 382575 |
| mobile_data_radio_joules_per_play | 12.1 |
| second_requests_sent_by_hedging | 0 |
| holder_lookups | 461309 |
| origin_mb_for_starts_during_lookups | 8449 |
| hours_a_revoked_release_can_still_be_served | 24 |
| status_requests_per_origin_per_day | 158 |
| status_requests_to_fallback | 0 |
| evictions | 468054 |
| refused_requests | 14589 |
| attempts_on_sources_that_had_gone | 1899 |
| transfers_cut_by_source_leaving | 312 |
| times_neighbours_were_asked_for_a_track | 762643 |
| neighbours_told_each_time | 9.9 |
| peers_that_saw_a_listeners_whole_library | 0 |
| cohorts | 0 |
| smallest_cohort | n/a |
| takedowns | 6 |
| takedown_copies_on_listener_devices | 543 |
| takedown_online_holders_minutes_p50 | 263 |
| takedown_online_holders_minutes_p90 | 831 |
| takedown_online_holders_minutes_max | 1882 |
| takedown_all_holders_hours_p90 | 12 |
| takedown_holders_never_told | 0 |
| unallocated_subscription_cents | 0 |

Per day: `daily.csv`. Per artist: `artists.csv`.

# Simulation report

1000 listeners, 5000 artists, 90 days of which the first 30 are warm-up, seed 1.

These numbers come from a model. What the model assumes is in
`docs/decisions/0016-simulator-model.md`; the scenario is in `scenario.txt`
next to this file, and running it again gives the same numbers.

## Headlines

- **Traffic served by peers:** 42.5% of fetched audio bytes (43.2% in the last 30 days). Artist origins 57.5%, fallback origin 0.0%.
- **Plays:** 1937590, of which 72.5% were already on the device and 1716 (0.1%) found no source.
- **Time to first audio** (plays that needed the network): p50 312 ms, p95 816 ms, p99 1216 ms.
- **Gini of artist earnings:** 0.797 (it would be 0.783 if subscriptions were pooled).
- **Gini of serving load across listener devices:** 0.901. Phones uploaded 1.4%, laptops 6.2%, supporters 92.4%.
- **Hash failures:** 53.
- **Origin bandwidth:** 1203472 MB in total; busiest hour of any origin 0.3 Mbit/s. Fallback origin 0 MB.
- **Bottom tenth of artists:** 68 MB per origin, 93.3% of their audio came from an origin or the fallback.
- **Top tenth of artists:** 943 MB per origin, 38.7% of their audio came from an origin or the fallback.

## All numbers

| Metric | Value |
|---|---:|
| days_measured | 60 |
| events | 4553154 |
| plays | 1937590 |
| plays_already_on_device_percent | 72.5 |
| plays_needing_network | 531574 |
| plays_failed | 1716 |
| plays_failed_percent | 0.1 |
| peer_served_percent | 42.5 |
| peer_served_percent_last_30_days | 43.2 |
| origin_served_percent | 57.5 |
| fallback_served_percent | 0.0 |
| share_of_bytes_at_64k_percent | 15.6 |
| peer_served_percent_at_64k | 2.0 |
| peer_served_percent_at_128k | 50.0 |
| relayed_share_of_peer_traffic_percent | 3.3 |
| first_audio_from_a_peer_percent | 37.9 |
| plays_with_start_fetched_ahead_percent | 0.0 |
| ttfa_ms_p50 | 312 |
| ttfa_ms_p95 | 816 |
| ttfa_ms_p99 | 1216 |
| ttfa_all_plays_ms_p50 | 0 |
| ttfa_all_plays_ms_p95 | 676 |
| ttfa_all_plays_ms_p99 | 1062 |
| gini_artist_earnings | 0.797 |
| gini_artist_earnings_if_pooled | 0.783 |
| gini_serving_load | 0.901 |
| upload_by_phones_percent | 1.4 |
| upload_by_laptops_percent | 6.2 |
| upload_by_supporters_percent | 92.4 |
| hash_failures | 53 |
| wasted_mb | 0 |
| fetched_gb | 2092.5 |
| origin_gb | 1203.4 |
| mobile_data_gb | 329.4 |
| origin_mb | 1203472 |
| fallback_mb | 0 |
| origin_peak_hour_mbit | 0.3 |
| top_tenth_share_of_plays_percent | 74.5 |
| top_tenth_origin_mb_per_artist | 943 |
| top_tenth_fallback_mb_per_artist | 0 |
| top_tenth_origin_and_fallback_share_percent | 38.7 |
| top_tenth_origin_peak_hour_mbit | 0.3 |
| bottom_tenth_share_of_plays_percent | 0.9 |
| bottom_tenth_origin_mb_per_artist | 68 |
| bottom_tenth_fallback_mb_per_artist | 0 |
| bottom_tenth_origin_and_fallback_share_percent | 93.3 |
| bottom_tenth_origin_peak_hour_mbit | 0.1 |
| peer_served_percent_artists_decile_1 | 61.3 |
| peer_served_percent_artists_decile_2 | 26.9 |
| peer_served_percent_artists_decile_3 | 17.4 |
| peer_served_percent_artists_decile_4 | 12.9 |
| peer_served_percent_artists_decile_5 | 11.2 |
| peer_served_percent_artists_decile_6 | 10.5 |
| peer_served_percent_artists_decile_7 | 8.4 |
| peer_served_percent_artists_decile_8 | 7.2 |
| peer_served_percent_artists_decile_9 | 6.1 |
| peer_served_percent_artists_decile_10 | 6.7 |
| no_online_holder_percent_artists_decile_1 | 8.9 |
| no_online_holder_percent_artists_decile_2 | 26.7 |
| no_online_holder_percent_artists_decile_3 | 34.0 |
| no_online_holder_percent_artists_decile_4 | 40.9 |
| no_online_holder_percent_artists_decile_5 | 45.1 |
| no_online_holder_percent_artists_decile_6 | 46.9 |
| no_online_holder_percent_artists_decile_7 | 52.0 |
| no_online_holder_percent_artists_decile_8 | 52.9 |
| no_online_holder_percent_artists_decile_9 | 55.8 |
| no_online_holder_percent_artists_decile_10 | 57.9 |
| no_online_holder_percent | 21.9 |
| gini_artist_plays | 0.782 |
| gini_origin_bytes_per_play | 0.226 |
| active_releases | 13015 |
| availability_percent | 86.9 |
| availability_if_independent_percent | 87.7 |
| active_catalogue_99_percent_available_percent | 39.2 |
| active_catalogue_99_percent_available_if_independent_percent | 39.8 |
| availability_64k_percent | 22.9 |
| availability_64k_if_independent_percent | 24.0 |
| active_catalogue_99_percent_available_64k_percent | 0.7 |
| active_catalogue_99_percent_available_64k_if_independent_percent | 1.2 |
| replication_exponent | 0.74 |
| peak_hour_of_day | 12 |
| peak_hour_demand_mbit | 5.4 |
| peak_hour_peer_upload_capacity_mbit | 2401.3 |
| peak_hour_capacity_over_demand | 438.7 |
| peak_hour_peer_served_percent | 42.4 |
| sketch_overlap_error_rms | 0.000 |
| sketch_true_overlap_mean | 0.000 |
| mobile_data_plays_needing_network | 143509 |
| mobile_data_radio_wakeups_per_play | 1.0 |
| mobile_data_mb | 329423 |
| mobile_data_radio_joules_per_play | 12.2 |
| second_requests_sent_by_hedging | 0 |
| holder_lookups | 0 |
| lookups_answered_by_a_mirror | 0 |
| lookups_unanswered_remembered_holders_tried | 0 |
| lookups_unanswered_nothing_to_try | 0 |
| origin_mb_for_starts_during_lookups | 0 |
| hours_a_revoked_release_can_still_be_served | 24 |
| status_requests_per_origin_per_day | 143 |
| status_requests_to_fallback | 0 |
| evictions | 404363 |
| refused_requests | 1084 |
| attempts_on_sources_that_had_gone | 1692 |
| transfers_cut_by_source_leaving | 27 |
| times_neighbours_were_asked_for_a_track | 674745 |
| neighbours_told_each_time | 9.9 |
| peers_that_saw_a_listeners_whole_library | 0 |
| cohorts | 5 |
| smallest_cohort | 43 |
| takedowns | 6 |
| takedown_copies_on_listener_devices | 523 |
| takedown_online_holders_minutes_p50 | 267 |
| takedown_online_holders_minutes_p90 | 831 |
| takedown_online_holders_minutes_max | 1882 |
| takedown_all_holders_hours_p90 | 12 |
| takedown_holders_never_told | 0 |
| unallocated_subscription_cents | 0 |

Per day: `daily.csv`. Per artist: `artists.csv`.

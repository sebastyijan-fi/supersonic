# Simulation report

1000 listeners, 5000 artists, 90 days of which the first 30 are warm-up, seed 1.

These numbers come from a model. What the model assumes is in
`docs/decisions/0016-simulator-model.md`; the scenario is in `scenario.txt`
next to this file, and running it again gives the same numbers.

## Headlines

- **Traffic served by peers:** 83.4% of fetched audio bytes (83.8% in the last 30 days). Artist origins 16.6%, fallback origin 0.0%.
- **Plays:** 1937590, of which 72.5% were already on the device and 1497 (0.1%) found no source.
- **Time to first audio** (plays that needed the network): p50 348 ms, p95 866 ms, p99 1252 ms.
- **Gini of artist earnings:** 0.797 (it would be 0.783 if subscriptions were pooled).
- **Gini of serving load across listener devices:** 0.807. Phones uploaded 6.4%, laptops 18.6%, supporters 75.0%.
- **Hash failures:** 298.
- **Origin bandwidth:** 352946 MB in total; busiest hour of any origin 0.1 Mbit/s. Fallback origin 0 MB.
- **Bottom tenth of artists:** 42 MB per origin, 57.0% of their audio came from an origin or the fallback.
- **Top tenth of artists:** 93 MB per origin, 3.8% of their audio came from an origin or the fallback.

## All numbers

| Metric | Value |
|---|---:|
| days_measured | 60 |
| events | 4586476 |
| plays | 1937590 |
| plays_already_on_device_percent | 72.5 |
| plays_needing_network | 531724 |
| plays_failed | 1497 |
| plays_failed_percent | 0.1 |
| peer_served_percent | 83.4 |
| peer_served_percent_last_30_days | 83.8 |
| origin_served_percent | 16.6 |
| fallback_served_percent | 0.0 |
| share_of_bytes_at_64k_percent | 17.1 |
| peer_served_percent_at_64k | 65.8 |
| peer_served_percent_at_128k | 87.1 |
| relayed_share_of_peer_traffic_percent | 3.5 |
| first_audio_from_a_peer_percent | 44.5 |
| plays_with_start_fetched_ahead_percent | 0.0 |
| ttfa_ms_p50 | 348 |
| ttfa_ms_p95 | 866 |
| ttfa_ms_p99 | 1252 |
| ttfa_all_plays_ms_p50 | 0 |
| ttfa_all_plays_ms_p95 | 712 |
| ttfa_all_plays_ms_p99 | 936 |
| gini_artist_earnings | 0.797 |
| gini_artist_earnings_if_pooled | 0.783 |
| gini_serving_load | 0.807 |
| upload_by_phones_percent | 6.4 |
| upload_by_laptops_percent | 18.6 |
| upload_by_supporters_percent | 75.0 |
| hash_failures | 298 |
| wasted_mb | 4 |
| fetched_gb | 2129.7 |
| origin_gb | 352.9 |
| mobile_data_gb | 329.7 |
| origin_mb | 352946 |
| fallback_mb | 0 |
| origin_peak_hour_mbit | 0.1 |
| top_tenth_share_of_plays_percent | 74.5 |
| top_tenth_origin_mb_per_artist | 93 |
| top_tenth_fallback_mb_per_artist | 0 |
| top_tenth_origin_and_fallback_share_percent | 3.8 |
| top_tenth_origin_peak_hour_mbit | 0.1 |
| bottom_tenth_share_of_plays_percent | 0.9 |
| bottom_tenth_origin_mb_per_artist | 42 |
| bottom_tenth_fallback_mb_per_artist | 0 |
| bottom_tenth_origin_and_fallback_share_percent | 57.0 |
| bottom_tenth_origin_peak_hour_mbit | 0.1 |
| peer_served_percent_artists_decile_1 | 96.2 |
| peer_served_percent_artists_decile_2 | 81.3 |
| peer_served_percent_artists_decile_3 | 72.1 |
| peer_served_percent_artists_decile_4 | 63.3 |
| peer_served_percent_artists_decile_5 | 58.5 |
| peer_served_percent_artists_decile_6 | 55.9 |
| peer_served_percent_artists_decile_7 | 50.6 |
| peer_served_percent_artists_decile_8 | 48.9 |
| peer_served_percent_artists_decile_9 | 44.9 |
| peer_served_percent_artists_decile_10 | 43.0 |
| no_online_holder_percent_artists_decile_1 | 4.1 |
| no_online_holder_percent_artists_decile_2 | 19.9 |
| no_online_holder_percent_artists_decile_3 | 28.8 |
| no_online_holder_percent_artists_decile_4 | 37.2 |
| no_online_holder_percent_artists_decile_5 | 41.6 |
| no_online_holder_percent_artists_decile_6 | 44.3 |
| no_online_holder_percent_artists_decile_7 | 49.8 |
| no_online_holder_percent_artists_decile_8 | 50.6 |
| no_online_holder_percent_artists_decile_9 | 54.2 |
| no_online_holder_percent_artists_decile_10 | 56.5 |
| no_online_holder_percent | 17.3 |
| gini_artist_plays | 0.782 |
| gini_origin_bytes_per_play | 0.420 |
| active_releases | 13015 |
| availability_percent | 86.9 |
| availability_if_independent_percent | 87.7 |
| active_catalogue_99_percent_available_percent | 39.2 |
| active_catalogue_99_percent_available_if_independent_percent | 39.8 |
| availability_64k_percent | 34.7 |
| availability_64k_if_independent_percent | 35.4 |
| active_catalogue_99_percent_available_64k_percent | 4.8 |
| active_catalogue_99_percent_available_64k_if_independent_percent | 5.1 |
| replication_exponent | 0.74 |
| peak_hour_of_day | 12 |
| peak_hour_demand_mbit | 5.5 |
| peak_hour_peer_upload_capacity_mbit | 2401.3 |
| peak_hour_capacity_over_demand | 433.6 |
| peak_hour_peer_served_percent | 84.1 |
| sketch_overlap_error_rms | 0.000 |
| sketch_true_overlap_mean | 0.000 |
| mobile_data_plays_needing_network | 143688 |
| mobile_data_radio_wakeups_per_play | 1.0 |
| mobile_data_mb | 329720 |
| mobile_data_radio_joules_per_play | 12.2 |
| second_requests_sent_by_hedging | 0 |
| holder_lookups | 389066 |
| lookups_answered_by_a_mirror | 0 |
| lookups_unanswered_remembered_holders_tried | 0 |
| lookups_unanswered_nothing_to_try | 1920 |
| origin_mb_for_starts_during_lookups | 6663 |
| hours_a_revoked_release_can_still_be_served | 24 |
| status_requests_per_origin_per_day | 143 |
| status_requests_to_fallback | 0 |
| evictions | 404324 |
| refused_requests | 7485 |
| attempts_on_sources_that_had_gone | 1483 |
| transfers_cut_by_source_leaving | 115 |
| times_neighbours_were_asked_for_a_track | 695503 |
| neighbours_told_each_time | 9.9 |
| peers_that_saw_a_listeners_whole_library | 0 |
| cohorts | 0 |
| smallest_cohort | n/a |
| takedowns | 6 |
| takedown_copies_on_listener_devices | 523 |
| takedown_online_holders_minutes_p50 | 283 |
| takedown_online_holders_minutes_p90 | 831 |
| takedown_online_holders_minutes_max | 1882 |
| takedown_all_holders_hours_p90 | 12 |
| takedown_holders_never_told | 0 |
| unallocated_subscription_cents | 0 |

Per day: `daily.csv`. Per artist: `artists.csv`.

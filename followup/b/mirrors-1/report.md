# Simulation report

1000 listeners, 5000 artists, 90 days of which the first 30 are warm-up, seed 1.

These numbers come from a model. What the model assumes is in
`docs/decisions/0016-simulator-model.md`; the scenario is in `scenario.txt`
next to this file, and running it again gives the same numbers.

## Headlines

- **Traffic served by peers:** 80.7% of fetched audio bytes (80.5% in the last 30 days). Artist origins 19.3%, fallback origin 0.0%.
- **Plays:** 1937590, of which 72.5% were already on the device and 746 (0.0%) found no source.
- **Time to first audio** (plays that needed the network): p50 348 ms, p95 866 ms, p99 1252 ms.
- **Gini of artist earnings:** 0.797 (it would be 0.783 if subscriptions were pooled).
- **Gini of serving load across listener devices:** 0.732. Phones uploaded 12.9%, laptops 19.6%, supporters 67.6%.
- **Hash failures:** 366.
- **Origin bandwidth:** 403869 MB in total; busiest hour of any origin 0.1 Mbit/s. Fallback origin 0 MB.
- **Bottom tenth of artists:** 42 MB per origin, 57.2% of their audio came from an origin or the fallback.
- **Top tenth of artists:** 171 MB per origin, 7.0% of their audio came from an origin or the fallback.

## All numbers

| Metric | Value |
|---|---:|
| days_measured | 60 |
| events | 4554759 |
| plays | 1937590 |
| plays_already_on_device_percent | 72.5 |
| plays_needing_network | 532330 |
| plays_failed | 746 |
| plays_failed_percent | 0.0 |
| peer_served_percent | 80.7 |
| peer_served_percent_last_30_days | 80.5 |
| origin_served_percent | 19.3 |
| fallback_served_percent | 0.0 |
| share_of_bytes_at_64k_percent | 15.6 |
| peer_served_percent_at_64k | 46.2 |
| peer_served_percent_at_128k | 87.1 |
| relayed_share_of_peer_traffic_percent | 4.3 |
| first_audio_from_a_peer_percent | 37.5 |
| plays_with_start_fetched_ahead_percent | 0.0 |
| ttfa_ms_p50 | 348 |
| ttfa_ms_p95 | 866 |
| ttfa_ms_p99 | 1252 |
| ttfa_all_plays_ms_p50 | 0 |
| ttfa_all_plays_ms_p95 | 756 |
| ttfa_all_plays_ms_p99 | 1062 |
| gini_artist_earnings | 0.797 |
| gini_artist_earnings_if_pooled | 0.783 |
| gini_serving_load | 0.732 |
| upload_by_phones_percent | 12.9 |
| upload_by_laptops_percent | 19.6 |
| upload_by_supporters_percent | 67.6 |
| hash_failures | 366 |
| wasted_mb | 5 |
| fetched_gb | 2094.7 |
| origin_gb | 403.8 |
| mobile_data_gb | 329.8 |
| origin_mb | 403869 |
| fallback_mb | 0 |
| origin_peak_hour_mbit | 0.1 |
| top_tenth_share_of_plays_percent | 74.5 |
| top_tenth_origin_mb_per_artist | 171 |
| top_tenth_fallback_mb_per_artist | 0 |
| top_tenth_origin_and_fallback_share_percent | 7.0 |
| top_tenth_origin_peak_hour_mbit | 0.1 |
| bottom_tenth_share_of_plays_percent | 0.9 |
| bottom_tenth_origin_mb_per_artist | 42 |
| bottom_tenth_fallback_mb_per_artist | 0 |
| bottom_tenth_origin_and_fallback_share_percent | 57.2 |
| bottom_tenth_origin_peak_hour_mbit | 0.1 |
| peer_served_percent_artists_decile_1 | 93.0 |
| peer_served_percent_artists_decile_2 | 77.9 |
| peer_served_percent_artists_decile_3 | 69.9 |
| peer_served_percent_artists_decile_4 | 61.9 |
| peer_served_percent_artists_decile_5 | 57.1 |
| peer_served_percent_artists_decile_6 | 55.1 |
| peer_served_percent_artists_decile_7 | 50.0 |
| peer_served_percent_artists_decile_8 | 48.3 |
| peer_served_percent_artists_decile_9 | 44.7 |
| peer_served_percent_artists_decile_10 | 42.8 |
| no_online_holder_percent_artists_decile_1 | 8.9 |
| no_online_holder_percent_artists_decile_2 | 26.7 |
| no_online_holder_percent_artists_decile_3 | 34.1 |
| no_online_holder_percent_artists_decile_4 | 40.9 |
| no_online_holder_percent_artists_decile_5 | 45.1 |
| no_online_holder_percent_artists_decile_6 | 47.0 |
| no_online_holder_percent_artists_decile_7 | 52.0 |
| no_online_holder_percent_artists_decile_8 | 53.0 |
| no_online_holder_percent_artists_decile_9 | 55.7 |
| no_online_holder_percent_artists_decile_10 | 57.8 |
| no_online_holder_percent | 22.0 |
| gini_artist_plays | 0.782 |
| gini_origin_bytes_per_play | 0.389 |
| active_releases | 13015 |
| availability_percent | 86.9 |
| availability_if_independent_percent | 87.7 |
| active_catalogue_99_percent_available_percent | 39.2 |
| active_catalogue_99_percent_available_if_independent_percent | 39.8 |
| availability_64k_percent | 22.8 |
| availability_64k_if_independent_percent | 24.0 |
| active_catalogue_99_percent_available_64k_percent | 0.7 |
| active_catalogue_99_percent_available_64k_if_independent_percent | 1.2 |
| replication_exponent | 0.74 |
| peak_hour_of_day | 12 |
| peak_hour_demand_mbit | 5.4 |
| peak_hour_peer_upload_capacity_mbit | 2401.3 |
| peak_hour_capacity_over_demand | 438.0 |
| peak_hour_peer_served_percent | 81.5 |
| sketch_overlap_error_rms | 0.000 |
| sketch_true_overlap_mean | 0.000 |
| mobile_data_plays_needing_network | 143834 |
| mobile_data_radio_wakeups_per_play | 1.0 |
| mobile_data_mb | 329886 |
| mobile_data_radio_joules_per_play | 12.2 |
| second_requests_sent_by_hedging | 0 |
| holder_lookups | 428111 |
| lookups_answered_by_a_mirror | 1849 |
| lookups_unanswered_remembered_holders_tried | 0 |
| lookups_unanswered_nothing_to_try | 198 |
| origin_mb_for_starts_during_lookups | 7095 |
| hours_a_revoked_release_can_still_be_served | 24 |
| status_requests_per_origin_per_day | 143 |
| status_requests_to_fallback | 0 |
| evictions | 404601 |
| refused_requests | 15972 |
| attempts_on_sources_that_had_gone | 1653 |
| transfers_cut_by_source_leaving | 210 |
| times_neighbours_were_asked_for_a_track | 674643 |
| neighbours_told_each_time | 9.9 |
| peers_that_saw_a_listeners_whole_library | 0 |
| cohorts | 0 |
| smallest_cohort | n/a |
| takedowns | 6 |
| takedown_copies_on_listener_devices | 523 |
| takedown_online_holders_minutes_p50 | 275 |
| takedown_online_holders_minutes_p90 | 831 |
| takedown_online_holders_minutes_max | 1882 |
| takedown_all_holders_hours_p90 | 12 |
| takedown_holders_never_told | 0 |
| unallocated_subscription_cents | 0 |

Per day: `daily.csv`. Per artist: `artists.csv`.

# Simulation report

1000 listeners, 5000 artists, 90 days of which the first 30 are warm-up, seed 1.

These numbers come from a model. What the model assumes is in
`docs/decisions/0016-simulator-model.md`; the scenario is in `scenario.txt`
next to this file, and running it again gives the same numbers.

## Headlines

- **Traffic served by peers:** 82.4% of fetched audio bytes (81.9% in the last 30 days). Artist origins 17.6%, fallback origin 0.0%.
- **Plays:** 1937590, of which 72.4% were already on the device and 1724 (0.1%) found no source.
- **Time to first audio** (plays that needed the network): p50 328 ms, p95 866 ms, p99 1252 ms.
- **Gini of artist earnings:** 0.797 (it would be 0.783 if subscriptions were pooled).
- **Gini of serving load across listener devices:** 0.733. Phones uploaded 11.1%, laptops 25.9%, supporters 63.0%.
- **Hash failures:** 568.
- **Origin bandwidth:** 383734 MB in total; busiest hour of any origin 0.2 Mbit/s. Fallback origin 0 MB.
- **Bottom tenth of artists:** 47 MB per origin, 52.7% of their audio came from an origin or the fallback.
- **Top tenth of artists:** 143 MB per origin, 5.8% of their audio came from an origin or the fallback.

## All numbers

| Metric | Value |
|---|---:|
| days_measured | 60 |
| events | 4657220 |
| plays | 1937590 |
| plays_already_on_device_percent | 72.4 |
| plays_needing_network | 532321 |
| plays_failed | 1724 |
| plays_failed_percent | 0.1 |
| peer_served_percent | 82.4 |
| peer_served_percent_last_30_days | 81.9 |
| origin_served_percent | 17.6 |
| fallback_served_percent | 0.0 |
| share_of_bytes_at_64k_percent | 16.3 |
| peer_served_percent_at_64k | 55.6 |
| peer_served_percent_at_128k | 87.6 |
| relayed_share_of_peer_traffic_percent | 4.1 |
| first_audio_from_a_peer_percent | 37.7 |
| plays_with_start_fetched_ahead_percent | 0.0 |
| ttfa_ms_p50 | 328 |
| ttfa_ms_p95 | 866 |
| ttfa_ms_p99 | 1252 |
| ttfa_all_plays_ms_p50 | 0 |
| ttfa_all_plays_ms_p95 | 736 |
| ttfa_all_plays_ms_p99 | 1036 |
| gini_artist_earnings | 0.797 |
| gini_artist_earnings_if_pooled | 0.783 |
| gini_serving_load | 0.733 |
| upload_by_phones_percent | 11.1 |
| upload_by_laptops_percent | 25.9 |
| upload_by_supporters_percent | 63.0 |
| hash_failures | 568 |
| wasted_mb | 9 |
| fetched_gb | 2177.2 |
| origin_gb | 383.7 |
| mobile_data_gb | 329.2 |
| origin_mb | 383734 |
| fallback_mb | 0 |
| origin_peak_hour_mbit | 0.2 |
| top_tenth_share_of_plays_percent | 74.5 |
| top_tenth_origin_mb_per_artist | 143 |
| top_tenth_fallback_mb_per_artist | 0 |
| top_tenth_origin_and_fallback_share_percent | 5.8 |
| top_tenth_origin_peak_hour_mbit | 0.2 |
| bottom_tenth_share_of_plays_percent | 0.9 |
| bottom_tenth_origin_mb_per_artist | 47 |
| bottom_tenth_fallback_mb_per_artist | 0 |
| bottom_tenth_origin_and_fallback_share_percent | 52.7 |
| bottom_tenth_origin_peak_hour_mbit | 0.1 |
| peer_served_percent_artists_decile_1 | 94.2 |
| peer_served_percent_artists_decile_2 | 80.9 |
| peer_served_percent_artists_decile_3 | 73.6 |
| peer_served_percent_artists_decile_4 | 66.1 |
| peer_served_percent_artists_decile_5 | 61.9 |
| peer_served_percent_artists_decile_6 | 59.8 |
| peer_served_percent_artists_decile_7 | 55.2 |
| peer_served_percent_artists_decile_8 | 52.9 |
| peer_served_percent_artists_decile_9 | 50.3 |
| peer_served_percent_artists_decile_10 | 47.3 |
| no_online_holder_percent_artists_decile_1 | 6.2 |
| no_online_holder_percent_artists_decile_2 | 18.9 |
| no_online_holder_percent_artists_decile_3 | 24.2 |
| no_online_holder_percent_artists_decile_4 | 28.8 |
| no_online_holder_percent_artists_decile_5 | 31.6 |
| no_online_holder_percent_artists_decile_6 | 33.0 |
| no_online_holder_percent_artists_decile_7 | 36.8 |
| no_online_holder_percent_artists_decile_8 | 37.4 |
| no_online_holder_percent_artists_decile_9 | 39.0 |
| no_online_holder_percent_artists_decile_10 | 40.5 |
| no_online_holder_percent | 15.4 |
| gini_artist_plays | 0.782 |
| gini_origin_bytes_per_play | 0.431 |
| active_releases | 13015 |
| availability_percent | 88.8 |
| availability_if_independent_percent | 89.9 |
| active_catalogue_99_percent_available_percent | 40.0 |
| active_catalogue_99_percent_available_if_independent_percent | 40.9 |
| availability_64k_percent | 40.0 |
| availability_64k_if_independent_percent | 39.8 |
| active_catalogue_99_percent_available_64k_percent | 0.8 |
| active_catalogue_99_percent_available_64k_if_independent_percent | 1.3 |
| replication_exponent | 0.66 |
| peak_hour_of_day | 11 |
| peak_hour_demand_mbit | 5.7 |
| peak_hour_peer_upload_capacity_mbit | 2183.0 |
| peak_hour_capacity_over_demand | 377.1 |
| peak_hour_peer_served_percent | 80.0 |
| sketch_overlap_error_rms | 0.000 |
| sketch_true_overlap_mean | 0.000 |
| mobile_data_plays_needing_network | 143489 |
| mobile_data_radio_wakeups_per_play | 1.0 |
| mobile_data_mb | 329202 |
| mobile_data_radio_joules_per_play | 12.2 |
| second_requests_sent_by_hedging | 0 |
| holder_lookups | 454791 |
| lookups_answered_by_a_mirror | 0 |
| lookups_unanswered_remembered_holders_tried | 0 |
| lookups_unanswered_nothing_to_try | 2302 |
| origin_mb_for_starts_during_lookups | 8173 |
| hours_a_revoked_release_can_still_be_served | 24 |
| status_requests_per_origin_per_day | 143 |
| status_requests_to_fallback | 0 |
| evictions | 460415 |
| refused_requests | 21919 |
| attempts_on_sources_that_had_gone | 1720 |
| transfers_cut_by_source_leaving | 223 |
| times_neighbours_were_asked_for_a_track | 706348 |
| neighbours_told_each_time | 9.9 |
| peers_that_saw_a_listeners_whole_library | 0 |
| cohorts | 0 |
| smallest_cohort | n/a |
| takedowns | 6 |
| takedown_copies_on_listener_devices | 521 |
| takedown_online_holders_minutes_p50 | 275 |
| takedown_online_holders_minutes_p90 | 831 |
| takedown_online_holders_minutes_max | 1882 |
| takedown_all_holders_hours_p90 | 12 |
| takedown_holders_never_told | 0 |
| unallocated_subscription_cents | 0 |

Per day: `daily.csv`. Per artist: `artists.csv`.

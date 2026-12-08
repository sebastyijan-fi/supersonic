# Simulation report

1000 listeners, 5000 artists, 90 days of which the first 30 are warm-up, seed 1.

These numbers come from a model. What the model assumes is in
`docs/decisions/0016-simulator-model.md`; the scenario is in `scenario.txt`
next to this file, and running it again gives the same numbers.

## Headlines

- **Traffic served by peers:** 44.7% of fetched audio bytes (45.5% in the last 30 days). Artist origins 55.3%, fallback origin 0.0%.
- **Plays:** 1937590, of which 72.5% were already on the device and 1627 (0.1%) found no source.
- **Time to first audio** (plays that needed the network): p50 313 ms, p95 852 ms, p99 1252 ms.
- **Gini of artist earnings:** 0.797 (it would be 0.783 if subscriptions were pooled).
- **Gini of serving load across listener devices:** 0.892. Phones uploaded 2.2%, laptops 9.9%, supporters 88.0%.
- **Hash failures:** 58.
- **Origin bandwidth:** 1157052 MB in total; busiest hour of any origin 0.3 Mbit/s. Fallback origin 0 MB.
- **Bottom tenth of artists:** 67 MB per origin, 92.4% of their audio came from an origin or the fallback.
- **Top tenth of artists:** 900 MB per origin, 36.9% of their audio came from an origin or the fallback.

## All numbers

| Metric | Value |
|---|---:|
| days_measured | 60 |
| events | 4553223 |
| plays | 1937590 |
| plays_already_on_device_percent | 72.5 |
| plays_needing_network | 531614 |
| plays_failed | 1627 |
| plays_failed_percent | 0.1 |
| peer_served_percent | 44.7 |
| peer_served_percent_last_30_days | 45.5 |
| origin_served_percent | 55.3 |
| fallback_served_percent | 0.0 |
| share_of_bytes_at_64k_percent | 15.6 |
| peer_served_percent_at_64k | 3.3 |
| peer_served_percent_at_128k | 52.4 |
| relayed_share_of_peer_traffic_percent | 3.2 |
| first_audio_from_a_peer_percent | 40.1 |
| plays_with_start_fetched_ahead_percent | 0.0 |
| ttfa_ms_p50 | 313 |
| ttfa_ms_p95 | 852 |
| ttfa_ms_p99 | 1252 |
| ttfa_all_plays_ms_p50 | 0 |
| ttfa_all_plays_ms_p95 | 698 |
| ttfa_all_plays_ms_p99 | 1076 |
| gini_artist_earnings | 0.797 |
| gini_artist_earnings_if_pooled | 0.783 |
| gini_serving_load | 0.892 |
| upload_by_phones_percent | 2.2 |
| upload_by_laptops_percent | 9.9 |
| upload_by_supporters_percent | 88.0 |
| hash_failures | 58 |
| wasted_mb | 0 |
| fetched_gb | 2092.7 |
| origin_gb | 1157.0 |
| mobile_data_gb | 329.4 |
| origin_mb | 1157052 |
| fallback_mb | 0 |
| origin_peak_hour_mbit | 0.3 |
| top_tenth_share_of_plays_percent | 74.5 |
| top_tenth_origin_mb_per_artist | 900 |
| top_tenth_fallback_mb_per_artist | 0 |
| top_tenth_origin_and_fallback_share_percent | 36.9 |
| top_tenth_origin_peak_hour_mbit | 0.3 |
| bottom_tenth_share_of_plays_percent | 0.9 |
| bottom_tenth_origin_mb_per_artist | 67 |
| bottom_tenth_fallback_mb_per_artist | 0 |
| bottom_tenth_origin_and_fallback_share_percent | 92.4 |
| bottom_tenth_origin_peak_hour_mbit | 0.1 |
| peer_served_percent_artists_decile_1 | 63.1 |
| peer_served_percent_artists_decile_2 | 30.5 |
| peer_served_percent_artists_decile_3 | 20.9 |
| peer_served_percent_artists_decile_4 | 15.8 |
| peer_served_percent_artists_decile_5 | 13.7 |
| peer_served_percent_artists_decile_6 | 12.9 |
| peer_served_percent_artists_decile_7 | 10.5 |
| peer_served_percent_artists_decile_8 | 9.2 |
| peer_served_percent_artists_decile_9 | 8.2 |
| peer_served_percent_artists_decile_10 | 7.6 |
| no_online_holder_percent_artists_decile_1 | 8.9 |
| no_online_holder_percent_artists_decile_2 | 26.7 |
| no_online_holder_percent_artists_decile_3 | 34.0 |
| no_online_holder_percent_artists_decile_4 | 40.9 |
| no_online_holder_percent_artists_decile_5 | 45.1 |
| no_online_holder_percent_artists_decile_6 | 47.0 |
| no_online_holder_percent_artists_decile_7 | 52.0 |
| no_online_holder_percent_artists_decile_8 | 53.0 |
| no_online_holder_percent_artists_decile_9 | 55.7 |
| no_online_holder_percent_artists_decile_10 | 57.8 |
| no_online_holder_percent | 22.0 |
| gini_artist_plays | 0.782 |
| gini_origin_bytes_per_play | 0.233 |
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
| peak_hour_capacity_over_demand | 438.6 |
| peak_hour_peer_served_percent | 44.6 |
| sketch_overlap_error_rms | 0.000 |
| sketch_true_overlap_mean | 0.000 |
| mobile_data_plays_needing_network | 143514 |
| mobile_data_radio_wakeups_per_play | 1.0 |
| mobile_data_mb | 329405 |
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
| evictions | 404397 |
| refused_requests | 1671 |
| attempts_on_sources_that_had_gone | 1601 |
| transfers_cut_by_source_leaving | 33 |
| times_neighbours_were_asked_for_a_track | 674703 |
| neighbours_told_each_time | 9.9 |
| peers_that_saw_a_listeners_whole_library | 0 |
| cohorts | 8 |
| smallest_cohort | 89 |
| takedowns | 6 |
| takedown_copies_on_listener_devices | 523 |
| takedown_online_holders_minutes_p50 | 282 |
| takedown_online_holders_minutes_p90 | 831 |
| takedown_online_holders_minutes_max | 1882 |
| takedown_all_holders_hours_p90 | 12 |
| takedown_holders_never_told | 0 |
| unallocated_subscription_cents | 0 |

Per day: `daily.csv`. Per artist: `artists.csv`.

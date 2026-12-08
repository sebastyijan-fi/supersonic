# Simulation report

1000 listeners, 5000 artists, 90 days of which the first 30 are warm-up, seed 1.

These numbers come from a model. What the model assumes is in
`docs/decisions/0016-simulator-model.md`; the scenario is in `scenario.txt`
next to this file, and running it again gives the same numbers.

## Headlines

- **Traffic served by peers:** 93.6% of fetched audio bytes (93.1% in the last 30 days). Artist origins 6.4%, fallback origin 0.0%.
- **Plays:** 1937590, of which 72.5% were already on the device and 1557 (0.1%) found no source.
- **Time to first audio** (plays that needed the network): p50 312 ms, p95 846 ms, p99 1181 ms.
- **Gini of artist earnings:** 0.797 (it would be 0.783 if subscriptions were pooled).
- **Gini of serving load across listener devices:** 0.816. Phones uploaded 7.1%, laptops 11.4%, supporters 81.4%.
- **Hash failures:** 230.
- **Origin bandwidth:** 139012 MB in total; busiest hour of any origin 0.1 Mbit/s. Fallback origin 0 MB.
- **Bottom tenth of artists:** 21 MB per origin, 23.7% of their audio came from an origin or the fallback.
- **Top tenth of artists:** 49 MB per origin, 2.0% of their audio came from an origin or the fallback.

## All numbers

| Metric | Value |
|---|---:|
| days_measured | 60 |
| events | 4655889 |
| plays | 1937590 |
| plays_already_on_device_percent | 72.5 |
| plays_needing_network | 531017 |
| plays_failed | 1557 |
| plays_failed_percent | 0.1 |
| peer_served_percent | 93.6 |
| peer_served_percent_last_30_days | 93.1 |
| origin_served_percent | 6.4 |
| fallback_served_percent | 0.0 |
| share_of_bytes_at_64k_percent | 16.3 |
| peer_served_percent_at_64k | 85.7 |
| peer_served_percent_at_128k | 95.1 |
| relayed_share_of_peer_traffic_percent | 3.7 |
| first_audio_from_a_peer_percent | 43.9 |
| plays_with_start_fetched_ahead_percent | 0.0 |
| ttfa_ms_p50 | 312 |
| ttfa_ms_p95 | 846 |
| ttfa_ms_p99 | 1181 |
| ttfa_all_plays_ms_p50 | 0 |
| ttfa_all_plays_ms_p95 | 676 |
| ttfa_all_plays_ms_p99 | 995 |
| gini_artist_earnings | 0.797 |
| gini_artist_earnings_if_pooled | 0.783 |
| gini_serving_load | 0.816 |
| upload_by_phones_percent | 7.1 |
| upload_by_laptops_percent | 11.4 |
| upload_by_supporters_percent | 81.4 |
| hash_failures | 230 |
| wasted_mb | 3 |
| fetched_gb | 2172.2 |
| origin_gb | 139.0 |
| mobile_data_gb | 329.3 |
| origin_mb | 139012 |
| fallback_mb | 0 |
| origin_peak_hour_mbit | 0.1 |
| top_tenth_share_of_plays_percent | 74.5 |
| top_tenth_origin_mb_per_artist | 49 |
| top_tenth_fallback_mb_per_artist | 0 |
| top_tenth_origin_and_fallback_share_percent | 2.0 |
| top_tenth_origin_peak_hour_mbit | 0.1 |
| bottom_tenth_share_of_plays_percent | 0.9 |
| bottom_tenth_origin_mb_per_artist | 21 |
| bottom_tenth_fallback_mb_per_artist | 0 |
| bottom_tenth_origin_and_fallback_share_percent | 23.7 |
| bottom_tenth_origin_peak_hour_mbit | 0.1 |
| peer_served_percent_artists_decile_1 | 98.0 |
| peer_served_percent_artists_decile_2 | 94.0 |
| peer_served_percent_artists_decile_3 | 91.3 |
| peer_served_percent_artists_decile_4 | 88.0 |
| peer_served_percent_artists_decile_5 | 86.5 |
| peer_served_percent_artists_decile_6 | 84.6 |
| peer_served_percent_artists_decile_7 | 82.8 |
| peer_served_percent_artists_decile_8 | 81.3 |
| peer_served_percent_artists_decile_9 | 79.2 |
| peer_served_percent_artists_decile_10 | 76.3 |
| no_online_holder_percent_artists_decile_1 | 1.4 |
| no_online_holder_percent_artists_decile_2 | 3.2 |
| no_online_holder_percent_artists_decile_3 | 3.9 |
| no_online_holder_percent_artists_decile_4 | 4.7 |
| no_online_holder_percent_artists_decile_5 | 4.7 |
| no_online_holder_percent_artists_decile_6 | 5.2 |
| no_online_holder_percent_artists_decile_7 | 5.4 |
| no_online_holder_percent_artists_decile_8 | 5.6 |
| no_online_holder_percent_artists_decile_9 | 6.0 |
| no_online_holder_percent_artists_decile_10 | 6.3 |
| no_online_holder_percent | 2.7 |
| gini_artist_plays | 0.782 |
| gini_origin_bytes_per_play | 0.576 |
| active_releases | 13015 |
| availability_percent | 98.8 |
| availability_if_independent_percent | 98.8 |
| active_catalogue_99_percent_available_percent | 59.8 |
| active_catalogue_99_percent_available_if_independent_percent | 59.3 |
| availability_64k_percent | 93.4 |
| availability_64k_if_independent_percent | 93.4 |
| active_catalogue_99_percent_available_64k_percent | 2.3 |
| active_catalogue_99_percent_available_64k_if_independent_percent | 3.2 |
| replication_exponent | 0.68 |
| peak_hour_of_day | 12 |
| peak_hour_demand_mbit | 5.5 |
| peak_hour_peer_upload_capacity_mbit | 2401.3 |
| peak_hour_capacity_over_demand | 433.7 |
| peak_hour_peer_served_percent | 96.2 |
| sketch_overlap_error_rms | 0.000 |
| sketch_true_overlap_mean | 0.000 |
| mobile_data_plays_needing_network | 143560 |
| mobile_data_radio_wakeups_per_play | 1.0 |
| mobile_data_mb | 329354 |
| mobile_data_radio_joules_per_play | 12.2 |
| second_requests_sent_by_hedging | 0 |
| holder_lookups | 411262 |
| lookups_answered_by_a_mirror | 0 |
| lookups_unanswered_remembered_holders_tried | 0 |
| lookups_unanswered_nothing_to_try | 2168 |
| origin_mb_for_starts_during_lookups | 9294 |
| hours_a_revoked_release_can_still_be_served | 24 |
| status_requests_per_origin_per_day | 152 |
| status_requests_to_fallback | 0 |
| evictions | 404212 |
| refused_requests | 10635 |
| attempts_on_sources_that_had_gone | 1563 |
| transfers_cut_by_source_leaving | 160 |
| times_neighbours_were_asked_for_a_track | 704798 |
| neighbours_told_each_time | 9.9 |
| peers_that_saw_a_listeners_whole_library | 0 |
| cohorts | 0 |
| smallest_cohort | n/a |
| takedowns | 6 |
| takedown_copies_on_listener_devices | 528 |
| takedown_online_holders_minutes_p50 | 265 |
| takedown_online_holders_minutes_p90 | 831 |
| takedown_online_holders_minutes_max | 1882 |
| takedown_all_holders_hours_p90 | 12 |
| takedown_holders_never_told | 0 |
| unallocated_subscription_cents | 0 |

Per day: `daily.csv`. Per artist: `artists.csv`.

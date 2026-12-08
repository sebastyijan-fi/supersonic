# Simulation report

1000 listeners, 5000 artists, 90 days of which the first 30 are warm-up, seed 1.

These numbers come from a model. What the model assumes is in
`docs/decisions/0016-simulator-model.md`; the scenario is in `scenario.txt`
next to this file, and running it again gives the same numbers.

## Headlines

- **Traffic served by peers:** 81.1% of fetched audio bytes (81.0% in the last 30 days). Artist origins 18.9%, fallback origin 0.0%.
- **Plays:** 1937590, of which 72.3% were already on the device and 1736 (0.1%) found no source.
- **Time to first audio** (plays that needed the network): p50 348 ms, p95 866 ms, p99 1252 ms.
- **Gini of artist earnings:** 0.797 (it would be 0.783 if subscriptions were pooled).
- **Gini of serving load across listener devices:** 0.728. Phones uploaded 13.2%, laptops 19.4%, supporters 67.4%.
- **Hash failures:** 356.
- **Origin bandwidth:** 397385 MB in total; busiest hour of any origin 0.1 Mbit/s. Fallback origin 0 MB.
- **Bottom tenth of artists:** 42 MB per origin, 57.2% of their audio came from an origin or the fallback.
- **Top tenth of artists:** 167 MB per origin, 6.8% of their audio came from an origin or the fallback.

## All numbers

| Metric | Value |
|---|---:|
| days_measured | 60 |
| events | 4556309 |
| plays | 1937590 |
| plays_already_on_device_percent | 72.3 |
| plays_needing_network | 534274 |
| plays_failed | 1736 |
| plays_failed_percent | 0.1 |
| peer_served_percent | 81.1 |
| peer_served_percent_last_30_days | 81.0 |
| origin_served_percent | 18.9 |
| fallback_served_percent | 0.0 |
| share_of_bytes_at_64k_percent | 15.6 |
| peer_served_percent_at_64k | 48.4 |
| peer_served_percent_at_128k | 87.1 |
| relayed_share_of_peer_traffic_percent | 4.3 |
| first_audio_from_a_peer_percent | 37.6 |
| plays_with_start_fetched_ahead_percent | 0.0 |
| ttfa_ms_p50 | 348 |
| ttfa_ms_p95 | 866 |
| ttfa_ms_p99 | 1252 |
| ttfa_all_plays_ms_p50 | 0 |
| ttfa_all_plays_ms_p95 | 742 |
| ttfa_all_plays_ms_p99 | 1036 |
| gini_artist_earnings | 0.797 |
| gini_artist_earnings_if_pooled | 0.783 |
| gini_serving_load | 0.728 |
| upload_by_phones_percent | 13.2 |
| upload_by_laptops_percent | 19.4 |
| upload_by_supporters_percent | 67.4 |
| hash_failures | 356 |
| wasted_mb | 5 |
| fetched_gb | 2099.9 |
| origin_gb | 397.3 |
| mobile_data_gb | 331.0 |
| origin_mb | 397385 |
| fallback_mb | 0 |
| origin_peak_hour_mbit | 0.1 |
| top_tenth_share_of_plays_percent | 74.5 |
| top_tenth_origin_mb_per_artist | 167 |
| top_tenth_fallback_mb_per_artist | 0 |
| top_tenth_origin_and_fallback_share_percent | 6.8 |
| top_tenth_origin_peak_hour_mbit | 0.1 |
| bottom_tenth_share_of_plays_percent | 0.9 |
| bottom_tenth_origin_mb_per_artist | 42 |
| bottom_tenth_fallback_mb_per_artist | 0 |
| bottom_tenth_origin_and_fallback_share_percent | 57.2 |
| bottom_tenth_origin_peak_hour_mbit | 0.1 |
| peer_served_percent_artists_decile_1 | 93.2 |
| peer_served_percent_artists_decile_2 | 78.6 |
| peer_served_percent_artists_decile_3 | 70.4 |
| peer_served_percent_artists_decile_4 | 62.1 |
| peer_served_percent_artists_decile_5 | 57.3 |
| peer_served_percent_artists_decile_6 | 55.1 |
| peer_served_percent_artists_decile_7 | 50.0 |
| peer_served_percent_artists_decile_8 | 48.3 |
| peer_served_percent_artists_decile_9 | 44.6 |
| peer_served_percent_artists_decile_10 | 42.8 |
| no_online_holder_percent_artists_decile_1 | 8.4 |
| no_online_holder_percent_artists_decile_2 | 25.0 |
| no_online_holder_percent_artists_decile_3 | 32.8 |
| no_online_holder_percent_artists_decile_4 | 40.3 |
| no_online_holder_percent_artists_decile_5 | 44.6 |
| no_online_holder_percent_artists_decile_6 | 46.7 |
| no_online_holder_percent_artists_decile_7 | 51.7 |
| no_online_holder_percent_artists_decile_8 | 52.8 |
| no_online_holder_percent_artists_decile_9 | 55.7 |
| no_online_holder_percent_artists_decile_10 | 57.8 |
| no_online_holder_percent | 21.1 |
| gini_artist_plays | 0.782 |
| gini_origin_bytes_per_play | 0.395 |
| active_releases | 13015 |
| availability_percent | 86.9 |
| availability_if_independent_percent | 87.7 |
| active_catalogue_99_percent_available_percent | 39.1 |
| active_catalogue_99_percent_available_if_independent_percent | 39.7 |
| availability_64k_percent | 26.5 |
| availability_64k_if_independent_percent | 28.2 |
| active_catalogue_99_percent_available_64k_percent | 0.7 |
| active_catalogue_99_percent_available_64k_if_independent_percent | 1.2 |
| replication_exponent | 0.74 |
| peak_hour_of_day | 12 |
| peak_hour_demand_mbit | 5.4 |
| peak_hour_peer_upload_capacity_mbit | 2401.3 |
| peak_hour_capacity_over_demand | 437.1 |
| peak_hour_peer_served_percent | 81.9 |
| sketch_overlap_error_rms | 0.000 |
| sketch_true_overlap_mean | 0.000 |
| mobile_data_plays_needing_network | 144573 |
| mobile_data_radio_wakeups_per_play | 1.0 |
| mobile_data_mb | 331071 |
| mobile_data_radio_joules_per_play | 12.2 |
| second_requests_sent_by_hedging | 0 |
| holder_lookups | 427215 |
| origin_mb_for_starts_during_lookups | 7234 |
| hours_a_revoked_release_can_still_be_served | 24 |
| status_requests_per_origin_per_day | 146 |
| status_requests_to_fallback | 0 |
| evictions | 403033 |
| refused_requests | 16135 |
| attempts_on_sources_that_had_gone | 1712 |
| transfers_cut_by_source_leaving | 220 |
| times_neighbours_were_asked_for_a_track | 677803 |
| neighbours_told_each_time | 9.9 |
| peers_that_saw_a_listeners_whole_library | 0 |
| cohorts | 0 |
| smallest_cohort | n/a |
| takedowns | 6 |
| takedown_copies_on_listener_devices | 532 |
| takedown_online_holders_minutes_p50 | 268 |
| takedown_online_holders_minutes_p90 | 831 |
| takedown_online_holders_minutes_max | 1882 |
| takedown_all_holders_hours_p90 | 12 |
| takedown_holders_never_told | 0 |
| unallocated_subscription_cents | 0 |

Per day: `daily.csv`. Per artist: `artists.csv`.

# Simulation report

1000 listeners, 5000 artists, 90 days of which the first 30 are warm-up, seed 1.

These numbers come from a model. What the model assumes is in
`docs/decisions/0016-simulator-model.md`; the scenario is in `scenario.txt`
next to this file, and running it again gives the same numbers.

## Headlines

- **Traffic served by peers:** 41.9% of fetched audio bytes (42.6% in the last 30 days). Artist origins 58.1%, fallback origin 0.0%.
- **Plays:** 1937590, of which 72.5% were already on the device and 1750 (0.1%) found no source.
- **Time to first audio** (plays that needed the network): p50 312 ms, p95 792 ms, p99 1156 ms.
- **Gini of artist earnings:** 0.797 (it would be 0.783 if subscriptions were pooled).
- **Gini of serving load across listener devices:** 0.909. Phones uploaded 1.0%, laptops 4.2%, supporters 94.8%.
- **Hash failures:** 32.
- **Origin bandwidth:** 1216361 MB in total; busiest hour of any origin 0.3 Mbit/s. Fallback origin 0 MB.
- **Bottom tenth of artists:** 69 MB per origin, 94.3% of their audio came from an origin or the fallback.
- **Top tenth of artists:** 956 MB per origin, 39.2% of their audio came from an origin or the fallback.

## All numbers

| Metric | Value |
|---|---:|
| days_measured | 60 |
| events | 4553079 |
| plays | 1937590 |
| plays_already_on_device_percent | 72.5 |
| plays_needing_network | 531531 |
| plays_failed | 1750 |
| plays_failed_percent | 0.1 |
| peer_served_percent | 41.9 |
| peer_served_percent_last_30_days | 42.6 |
| origin_served_percent | 58.1 |
| fallback_served_percent | 0.0 |
| share_of_bytes_at_64k_percent | 15.6 |
| peer_served_percent_at_64k | 1.5 |
| peer_served_percent_at_128k | 49.3 |
| relayed_share_of_peer_traffic_percent | 2.9 |
| first_audio_from_a_peer_percent | 37.3 |
| plays_with_start_fetched_ahead_percent | 0.0 |
| ttfa_ms_p50 | 312 |
| ttfa_ms_p95 | 792 |
| ttfa_ms_p99 | 1156 |
| ttfa_all_plays_ms_p50 | 0 |
| ttfa_all_plays_ms_p95 | 676 |
| ttfa_all_plays_ms_p99 | 1036 |
| gini_artist_earnings | 0.797 |
| gini_artist_earnings_if_pooled | 0.783 |
| gini_serving_load | 0.909 |
| upload_by_phones_percent | 1.0 |
| upload_by_laptops_percent | 4.2 |
| upload_by_supporters_percent | 94.8 |
| hash_failures | 32 |
| wasted_mb | 0 |
| fetched_gb | 2092.3 |
| origin_gb | 1216.3 |
| mobile_data_gb | 329.4 |
| origin_mb | 1216361 |
| fallback_mb | 0 |
| origin_peak_hour_mbit | 0.3 |
| top_tenth_share_of_plays_percent | 74.5 |
| top_tenth_origin_mb_per_artist | 956 |
| top_tenth_fallback_mb_per_artist | 0 |
| top_tenth_origin_and_fallback_share_percent | 39.2 |
| top_tenth_origin_peak_hour_mbit | 0.3 |
| bottom_tenth_share_of_plays_percent | 0.9 |
| bottom_tenth_origin_mb_per_artist | 69 |
| bottom_tenth_fallback_mb_per_artist | 0 |
| bottom_tenth_origin_and_fallback_share_percent | 94.3 |
| bottom_tenth_origin_peak_hour_mbit | 0.1 |
| peer_served_percent_artists_decile_1 | 60.8 |
| peer_served_percent_artists_decile_2 | 25.9 |
| peer_served_percent_artists_decile_3 | 16.6 |
| peer_served_percent_artists_decile_4 | 12.4 |
| peer_served_percent_artists_decile_5 | 10.9 |
| peer_served_percent_artists_decile_6 | 9.7 |
| peer_served_percent_artists_decile_7 | 7.7 |
| peer_served_percent_artists_decile_8 | 6.6 |
| peer_served_percent_artists_decile_9 | 6.1 |
| peer_served_percent_artists_decile_10 | 5.7 |
| no_online_holder_percent_artists_decile_1 | 8.9 |
| no_online_holder_percent_artists_decile_2 | 26.7 |
| no_online_holder_percent_artists_decile_3 | 34.0 |
| no_online_holder_percent_artists_decile_4 | 40.9 |
| no_online_holder_percent_artists_decile_5 | 45.1 |
| no_online_holder_percent_artists_decile_6 | 46.9 |
| no_online_holder_percent_artists_decile_7 | 52.0 |
| no_online_holder_percent_artists_decile_8 | 52.9 |
| no_online_holder_percent_artists_decile_9 | 55.7 |
| no_online_holder_percent_artists_decile_10 | 57.8 |
| no_online_holder_percent | 21.9 |
| gini_artist_plays | 0.782 |
| gini_origin_bytes_per_play | 0.225 |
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
| peak_hour_capacity_over_demand | 438.8 |
| peak_hour_peer_served_percent | 41.9 |
| sketch_overlap_error_rms | 0.000 |
| sketch_true_overlap_mean | 0.000 |
| mobile_data_plays_needing_network | 143509 |
| mobile_data_radio_wakeups_per_play | 1.0 |
| mobile_data_mb | 329427 |
| mobile_data_radio_joules_per_play | 12.2 |
| second_requests_sent_by_hedging | 0 |
| holder_lookups | 0 |
| origin_mb_for_starts_during_lookups | 0 |
| hours_a_revoked_release_can_still_be_served | 24 |
| status_requests_per_origin_per_day | 143 |
| status_requests_to_fallback | 0 |
| evictions | 404321 |
| refused_requests | 639 |
| attempts_on_sources_that_had_gone | 1725 |
| transfers_cut_by_source_leaving | 13 |
| times_neighbours_were_asked_for_a_track | 674744 |
| neighbours_told_each_time | 9.9 |
| peers_that_saw_a_listeners_whole_library | 0 |
| cohorts | 0 |
| smallest_cohort | n/a |
| takedowns | 6 |
| takedown_copies_on_listener_devices | 523 |
| takedown_online_holders_minutes_p50 | 272 |
| takedown_online_holders_minutes_p90 | 831 |
| takedown_online_holders_minutes_max | 1882 |
| takedown_all_holders_hours_p90 | 12 |
| takedown_holders_never_told | 0 |
| unallocated_subscription_cents | 0 |

Per day: `daily.csv`. Per artist: `artists.csv`.

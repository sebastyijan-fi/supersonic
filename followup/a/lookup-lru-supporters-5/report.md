# Simulation report

1000 listeners, 5000 artists, 90 days of which the first 30 are warm-up, seed 1.

These numbers come from a model. What the model assumes is in
`docs/decisions/0016-simulator-model.md`; the scenario is in `scenario.txt`
next to this file, and running it again gives the same numbers.

## Headlines

- **Traffic served by peers:** 78.8% of fetched audio bytes (78.7% in the last 30 days). Artist origins 21.2%, fallback origin 0.0%.
- **Plays:** 1906427, of which 72.2% were already on the device and 1740 (0.1%) found no source.
- **Time to first audio** (plays that needed the network): p50 362 ms, p95 926 ms, p99 1252 ms.
- **Gini of artist earnings:** 0.798 (it would be 0.783 if subscriptions were pooled).
- **Gini of serving load across listener devices:** 0.736. Phones uploaded 14.5%, laptops 24.3%, supporters 61.2%.
- **Hash failures:** 442.
- **Origin bandwidth:** 436564 MB in total; busiest hour of any origin 0.1 Mbit/s. Fallback origin 0 MB.
- **Bottom tenth of artists:** 44 MB per origin, 62.5% of their audio came from an origin or the fallback.
- **Top tenth of artists:** 183 MB per origin, 7.6% of their audio came from an origin or the fallback.

## All numbers

| Metric | Value |
|---|---:|
| days_measured | 60 |
| events | 4501415 |
| plays | 1906427 |
| plays_already_on_device_percent | 72.2 |
| plays_needing_network | 527629 |
| plays_failed | 1740 |
| plays_failed_percent | 0.1 |
| peer_served_percent | 78.8 |
| peer_served_percent_last_30_days | 78.7 |
| origin_served_percent | 21.2 |
| fallback_served_percent | 0.0 |
| share_of_bytes_at_64k_percent | 16.4 |
| peer_served_percent_at_64k | 46.6 |
| peer_served_percent_at_128k | 85.2 |
| relayed_share_of_peer_traffic_percent | 4.2 |
| first_audio_from_a_peer_percent | 37.0 |
| plays_with_start_fetched_ahead_percent | 0.0 |
| ttfa_ms_p50 | 362 |
| ttfa_ms_p95 | 926 |
| ttfa_ms_p99 | 1252 |
| ttfa_all_plays_ms_p50 | 0 |
| ttfa_all_plays_ms_p95 | 772 |
| ttfa_all_plays_ms_p99 | 1076 |
| gini_artist_earnings | 0.798 |
| gini_artist_earnings_if_pooled | 0.783 |
| gini_serving_load | 0.736 |
| upload_by_phones_percent | 14.5 |
| upload_by_laptops_percent | 24.3 |
| upload_by_supporters_percent | 61.2 |
| hash_failures | 442 |
| wasted_mb | 7 |
| fetched_gb | 2062.3 |
| origin_gb | 436.5 |
| mobile_data_gb | 342.3 |
| origin_mb | 436564 |
| fallback_mb | 0 |
| origin_peak_hour_mbit | 0.1 |
| top_tenth_share_of_plays_percent | 74.5 |
| top_tenth_origin_mb_per_artist | 183 |
| top_tenth_fallback_mb_per_artist | 0 |
| top_tenth_origin_and_fallback_share_percent | 7.6 |
| top_tenth_origin_peak_hour_mbit | 0.1 |
| bottom_tenth_share_of_plays_percent | 0.9 |
| bottom_tenth_origin_mb_per_artist | 44 |
| bottom_tenth_fallback_mb_per_artist | 0 |
| bottom_tenth_origin_and_fallback_share_percent | 62.5 |
| bottom_tenth_origin_peak_hour_mbit | 0.1 |
| peer_served_percent_artists_decile_1 | 92.4 |
| peer_served_percent_artists_decile_2 | 74.9 |
| peer_served_percent_artists_decile_3 | 65.8 |
| peer_served_percent_artists_decile_4 | 57.1 |
| peer_served_percent_artists_decile_5 | 53.5 |
| peer_served_percent_artists_decile_6 | 50.2 |
| peer_served_percent_artists_decile_7 | 45.8 |
| peer_served_percent_artists_decile_8 | 43.4 |
| peer_served_percent_artists_decile_9 | 41.6 |
| peer_served_percent_artists_decile_10 | 37.5 |
| no_online_holder_percent_artists_decile_1 | 9.2 |
| no_online_holder_percent_artists_decile_2 | 29.1 |
| no_online_holder_percent_artists_decile_3 | 37.4 |
| no_online_holder_percent_artists_decile_4 | 45.1 |
| no_online_holder_percent_artists_decile_5 | 48.5 |
| no_online_holder_percent_artists_decile_6 | 51.4 |
| no_online_holder_percent_artists_decile_7 | 55.6 |
| no_online_holder_percent_artists_decile_8 | 57.0 |
| no_online_holder_percent_artists_decile_9 | 59.0 |
| no_online_holder_percent_artists_decile_10 | 62.6 |
| no_online_holder_percent | 23.5 |
| gini_artist_plays | 0.782 |
| gini_origin_bytes_per_play | 0.376 |
| active_releases | 13005 |
| availability_percent | 82.3 |
| availability_if_independent_percent | 83.8 |
| active_catalogue_99_percent_available_percent | 30.0 |
| active_catalogue_99_percent_available_if_independent_percent | 31.5 |
| availability_64k_percent | 23.7 |
| availability_64k_if_independent_percent | 25.0 |
| active_catalogue_99_percent_available_64k_percent | 0.7 |
| active_catalogue_99_percent_available_64k_if_independent_percent | 1.3 |
| replication_exponent | 0.74 |
| peak_hour_of_day | 12 |
| peak_hour_demand_mbit | 5.4 |
| peak_hour_peer_upload_capacity_mbit | 1876.3 |
| peak_hour_capacity_over_demand | 343.3 |
| peak_hour_peer_served_percent | 79.5 |
| sketch_overlap_error_rms | 0.000 |
| sketch_true_overlap_mean | 0.000 |
| mobile_data_plays_needing_network | 149115 |
| mobile_data_radio_wakeups_per_play | 1.0 |
| mobile_data_mb | 342328 |
| mobile_data_radio_joules_per_play | 12.2 |
| second_requests_sent_by_hedging | 0 |
| holder_lookups | 425486 |
| origin_mb_for_starts_during_lookups | 6835 |
| hours_a_revoked_release_can_still_be_served | 24 |
| status_requests_per_origin_per_day | 132 |
| status_requests_to_fallback | 0 |
| evictions | 419866 |
| refused_requests | 16955 |
| attempts_on_sources_that_had_gone | 1721 |
| transfers_cut_by_source_leaving | 251 |
| times_neighbours_were_asked_for_a_track | 670465 |
| neighbours_told_each_time | 9.9 |
| peers_that_saw_a_listeners_whole_library | 0 |
| cohorts | 0 |
| smallest_cohort | n/a |
| takedowns | 6 |
| takedown_copies_on_listener_devices | 520 |
| takedown_online_holders_minutes_p50 | 309 |
| takedown_online_holders_minutes_p90 | 923 |
| takedown_online_holders_minutes_max | 1882 |
| takedown_all_holders_hours_p90 | 12 |
| takedown_holders_never_told | 0 |
| unallocated_subscription_cents | 0 |

Per day: `daily.csv`. Per artist: `artists.csv`.

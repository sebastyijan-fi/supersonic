# Simulation report

1000 listeners, 5000 artists, 90 days of which the first 30 are warm-up, seed 1.

These numbers come from a model. What the model assumes is in
`docs/decisions/0016-simulator-model.md`; the scenario is in `scenario.txt`
next to this file, and running it again gives the same numbers.

## Headlines

- **Traffic served by peers:** 83.4% of fetched audio bytes (84.0% in the last 30 days). Artist origins 16.6%, fallback origin 0.0%.
- **Plays:** 1937590, of which 67.7% were already on the device and 1907 (0.1%) found no source.
- **Time to first audio** (plays that needed the network): p50 362 ms, p95 866 ms, p99 1252 ms.
- **Gini of artist earnings:** 0.797 (it would be 0.783 if subscriptions were pooled).
- **Gini of serving load across listener devices:** 0.717. Phones uploaded 14.9%, laptops 16.9%, supporters 68.2%.
- **Hash failures:** 434.
- **Origin bandwidth:** 391524 MB in total; busiest hour of any origin 0.1 Mbit/s. Fallback origin 0 MB.
- **Bottom tenth of artists:** 40 MB per origin, 56.2% of their audio came from an origin or the fallback.
- **Top tenth of artists:** 177 MB per origin, 5.9% of their audio came from an origin or the fallback.

## All numbers

| Metric | Value |
|---|---:|
| days_measured | 60 |
| events | 4649278 |
| plays | 1937590 |
| plays_already_on_device_percent | 67.7 |
| plays_needing_network | 624798 |
| plays_failed | 1907 |
| plays_failed_percent | 0.1 |
| peer_served_percent | 83.4 |
| peer_served_percent_last_30_days | 84.0 |
| origin_served_percent | 16.6 |
| fallback_served_percent | 0.0 |
| share_of_bytes_at_64k_percent | 16.6 |
| peer_served_percent_at_64k | 56.7 |
| peer_served_percent_at_128k | 88.7 |
| relayed_share_of_peer_traffic_percent | 4.7 |
| first_audio_from_a_peer_percent | 41.2 |
| plays_with_start_fetched_ahead_percent | 0.0 |
| ttfa_ms_p50 | 362 |
| ttfa_ms_p95 | 866 |
| ttfa_ms_p99 | 1252 |
| ttfa_all_plays_ms_p50 | 0 |
| ttfa_all_plays_ms_p95 | 756 |
| ttfa_all_plays_ms_p99 | 1076 |
| gini_artist_earnings | 0.797 |
| gini_artist_earnings_if_pooled | 0.783 |
| gini_serving_load | 0.717 |
| upload_by_phones_percent | 14.9 |
| upload_by_laptops_percent | 16.9 |
| upload_by_supporters_percent | 68.2 |
| hash_failures | 434 |
| wasted_mb | 7 |
| fetched_gb | 2358.0 |
| origin_gb | 391.5 |
| mobile_data_gb | 391.5 |
| origin_mb | 391524 |
| fallback_mb | 0 |
| origin_peak_hour_mbit | 0.1 |
| top_tenth_share_of_plays_percent | 74.5 |
| top_tenth_origin_mb_per_artist | 177 |
| top_tenth_fallback_mb_per_artist | 0 |
| top_tenth_origin_and_fallback_share_percent | 5.9 |
| top_tenth_origin_peak_hour_mbit | 0.1 |
| bottom_tenth_share_of_plays_percent | 0.9 |
| bottom_tenth_origin_mb_per_artist | 40 |
| bottom_tenth_fallback_mb_per_artist | 0 |
| bottom_tenth_origin_and_fallback_share_percent | 56.2 |
| bottom_tenth_origin_peak_hour_mbit | 0.1 |
| peer_served_percent_artists_decile_1 | 94.1 |
| peer_served_percent_artists_decile_2 | 79.1 |
| peer_served_percent_artists_decile_3 | 71.1 |
| peer_served_percent_artists_decile_4 | 63.1 |
| peer_served_percent_artists_decile_5 | 58.2 |
| peer_served_percent_artists_decile_6 | 56.3 |
| peer_served_percent_artists_decile_7 | 51.1 |
| peer_served_percent_artists_decile_8 | 49.4 |
| peer_served_percent_artists_decile_9 | 45.8 |
| peer_served_percent_artists_decile_10 | 43.8 |
| no_online_holder_percent_artists_decile_1 | 6.8 |
| no_online_holder_percent_artists_decile_2 | 24.3 |
| no_online_holder_percent_artists_decile_3 | 31.8 |
| no_online_holder_percent_artists_decile_4 | 38.6 |
| no_online_holder_percent_artists_decile_5 | 43.0 |
| no_online_holder_percent_artists_decile_6 | 44.8 |
| no_online_holder_percent_artists_decile_7 | 49.9 |
| no_online_holder_percent_artists_decile_8 | 50.9 |
| no_online_holder_percent_artists_decile_9 | 53.9 |
| no_online_holder_percent_artists_decile_10 | 56.1 |
| no_online_holder_percent | 17.6 |
| gini_artist_plays | 0.782 |
| gini_origin_bytes_per_play | 0.398 |
| active_releases | 13015 |
| availability_percent | 88.2 |
| availability_if_independent_percent | 88.8 |
| active_catalogue_99_percent_available_percent | 40.3 |
| active_catalogue_99_percent_available_if_independent_percent | 40.7 |
| availability_64k_percent | 34.4 |
| availability_64k_if_independent_percent | 36.6 |
| active_catalogue_99_percent_available_64k_percent | 0.6 |
| active_catalogue_99_percent_available_64k_if_independent_percent | 1.3 |
| replication_exponent | 0.69 |
| peak_hour_of_day | 12 |
| peak_hour_demand_mbit | 6.1 |
| peak_hour_peer_upload_capacity_mbit | 2401.3 |
| peak_hour_capacity_over_demand | 392.3 |
| peak_hour_peer_served_percent | 84.0 |
| sketch_overlap_error_rms | 0.000 |
| sketch_true_overlap_mean | 0.000 |
| mobile_data_plays_needing_network | 179936 |
| mobile_data_radio_wakeups_per_play | 1.0 |
| mobile_data_mb | 391513 |
| mobile_data_radio_joules_per_play | 12.1 |
| second_requests_sent_by_hedging | 0 |
| holder_lookups | 461787 |
| origin_mb_for_starts_during_lookups | 8428 |
| hours_a_revoked_release_can_still_be_served | 24 |
| status_requests_per_origin_per_day | 152 |
| status_requests_to_fallback | 0 |
| evictions | 491267 |
| refused_requests | 18669 |
| attempts_on_sources_that_had_gone | 1874 |
| transfers_cut_by_source_leaving | 315 |
| times_neighbours_were_asked_for_a_track | 770756 |
| neighbours_told_each_time | 9.9 |
| peers_that_saw_a_listeners_whole_library | 0 |
| cohorts | 0 |
| smallest_cohort | n/a |
| takedowns | 6 |
| takedown_copies_on_listener_devices | 537 |
| takedown_online_holders_minutes_p50 | 277 |
| takedown_online_holders_minutes_p90 | 831 |
| takedown_online_holders_minutes_max | 1882 |
| takedown_all_holders_hours_p90 | 12 |
| takedown_holders_never_told | 0 |
| unallocated_subscription_cents | 0 |

Per day: `daily.csv`. Per artist: `artists.csv`.

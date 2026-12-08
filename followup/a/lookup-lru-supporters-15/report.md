# Simulation report

1000 listeners, 5000 artists, 90 days of which the first 30 are warm-up, seed 1.

These numbers come from a model. What the model assumes is in
`docs/decisions/0016-simulator-model.md`; the scenario is in `scenario.txt`
next to this file, and running it again gives the same numbers.

## Headlines

- **Traffic served by peers:** 83.9% of fetched audio bytes (83.5% in the last 30 days). Artist origins 16.1%, fallback origin 0.0%.
- **Plays:** 2009039, of which 73.1% were already on the device and 1753 (0.1%) found no source.
- **Time to first audio** (plays that needed the network): p50 312 ms, p95 852 ms, p99 1186 ms.
- **Gini of artist earnings:** 0.797 (it would be 0.784 if subscriptions were pooled).
- **Gini of serving load across listener devices:** 0.704. Phones uploaded 10.0%, laptops 13.5%, supporters 76.5%.
- **Hash failures:** 304.
- **Origin bandwidth:** 348749 MB in total; busiest hour of any origin 0.1 Mbit/s. Fallback origin 0 MB.
- **Bottom tenth of artists:** 37 MB per origin, 48.5% of their audio came from an origin or the fallback.
- **Top tenth of artists:** 154 MB per origin, 6.2% of their audio came from an origin or the fallback.

## All numbers

| Metric | Value |
|---|---:|
| days_measured | 60 |
| events | 4678024 |
| plays | 2009039 |
| plays_already_on_device_percent | 73.1 |
| plays_needing_network | 539192 |
| plays_failed | 1753 |
| plays_failed_percent | 0.1 |
| peer_served_percent | 83.9 |
| peer_served_percent_last_30_days | 83.5 |
| origin_served_percent | 16.1 |
| fallback_served_percent | 0.0 |
| share_of_bytes_at_64k_percent | 13.7 |
| peer_served_percent_at_64k | 44.5 |
| peer_served_percent_at_128k | 90.1 |
| relayed_share_of_peer_traffic_percent | 3.5 |
| first_audio_from_a_peer_percent | 38.3 |
| plays_with_start_fetched_ahead_percent | 0.0 |
| ttfa_ms_p50 | 312 |
| ttfa_ms_p95 | 852 |
| ttfa_ms_p99 | 1186 |
| ttfa_all_plays_ms_p50 | 0 |
| ttfa_all_plays_ms_p95 | 712 |
| ttfa_all_plays_ms_p99 | 866 |
| gini_artist_earnings | 0.797 |
| gini_artist_earnings_if_pooled | 0.784 |
| gini_serving_load | 0.704 |
| upload_by_phones_percent | 10.0 |
| upload_by_laptops_percent | 13.5 |
| upload_by_supporters_percent | 76.5 |
| hash_failures | 304 |
| wasted_mb | 4 |
| fetched_gb | 2159.8 |
| origin_gb | 348.7 |
| mobile_data_gb | 298.8 |
| origin_mb | 348749 |
| fallback_mb | 0 |
| origin_peak_hour_mbit | 0.1 |
| top_tenth_share_of_plays_percent | 74.5 |
| top_tenth_origin_mb_per_artist | 154 |
| top_tenth_fallback_mb_per_artist | 0 |
| top_tenth_origin_and_fallback_share_percent | 6.2 |
| top_tenth_origin_peak_hour_mbit | 0.1 |
| bottom_tenth_share_of_plays_percent | 0.9 |
| bottom_tenth_origin_mb_per_artist | 37 |
| bottom_tenth_fallback_mb_per_artist | 0 |
| bottom_tenth_origin_and_fallback_share_percent | 48.5 |
| bottom_tenth_origin_peak_hour_mbit | 0.1 |
| peer_served_percent_artists_decile_1 | 93.8 |
| peer_served_percent_artists_decile_2 | 82.3 |
| peer_served_percent_artists_decile_3 | 76.4 |
| peer_served_percent_artists_decile_4 | 69.8 |
| peer_served_percent_artists_decile_5 | 65.6 |
| peer_served_percent_artists_decile_6 | 62.0 |
| peer_served_percent_artists_decile_7 | 58.1 |
| peer_served_percent_artists_decile_8 | 56.6 |
| peer_served_percent_artists_decile_9 | 54.0 |
| peer_served_percent_artists_decile_10 | 51.5 |
| no_online_holder_percent_artists_decile_1 | 8.4 |
| no_online_holder_percent_artists_decile_2 | 22.8 |
| no_online_holder_percent_artists_decile_3 | 28.2 |
| no_online_holder_percent_artists_decile_4 | 33.7 |
| no_online_holder_percent_artists_decile_5 | 37.0 |
| no_online_holder_percent_artists_decile_6 | 41.3 |
| no_online_holder_percent_artists_decile_7 | 43.9 |
| no_online_holder_percent_artists_decile_8 | 45.5 |
| no_online_holder_percent_artists_decile_9 | 47.0 |
| no_online_holder_percent_artists_decile_10 | 49.4 |
| no_online_holder_percent | 19.2 |
| gini_artist_plays | 0.782 |
| gini_origin_bytes_per_play | 0.405 |
| active_releases | 13008 |
| availability_percent | 92.8 |
| availability_if_independent_percent | 93.0 |
| active_catalogue_99_percent_available_percent | 53.8 |
| active_catalogue_99_percent_available_if_independent_percent | 53.5 |
| availability_64k_percent | 21.0 |
| availability_64k_if_independent_percent | 21.9 |
| active_catalogue_99_percent_available_64k_percent | 0.6 |
| active_catalogue_99_percent_available_64k_if_independent_percent | 1.0 |
| replication_exponent | 0.76 |
| peak_hour_of_day | 11 |
| peak_hour_demand_mbit | 5.4 |
| peak_hour_peer_upload_capacity_mbit | 3436.1 |
| peak_hour_capacity_over_demand | 625.5 |
| peak_hour_peer_served_percent | 83.9 |
| sketch_overlap_error_rms | 0.000 |
| sketch_true_overlap_mean | 0.000 |
| mobile_data_plays_needing_network | 130356 |
| mobile_data_radio_wakeups_per_play | 1.0 |
| mobile_data_mb | 298846 |
| mobile_data_radio_joules_per_play | 12.2 |
| second_requests_sent_by_hedging | 0 |
| holder_lookups | 426363 |
| origin_mb_for_starts_during_lookups | 7525 |
| hours_a_revoked_release_can_still_be_served | 24 |
| status_requests_per_origin_per_day | 172 |
| status_requests_to_fallback | 0 |
| evictions | 365836 |
| refused_requests | 13120 |
| attempts_on_sources_that_had_gone | 1720 |
| transfers_cut_by_source_leaving | 179 |
| times_neighbours_were_asked_for_a_track | 685233 |
| neighbours_told_each_time | 9.9 |
| peers_that_saw_a_listeners_whole_library | 0 |
| cohorts | 0 |
| smallest_cohort | n/a |
| takedowns | 6 |
| takedown_copies_on_listener_devices | 552 |
| takedown_online_holders_minutes_p50 | 231 |
| takedown_online_holders_minutes_p90 | 693 |
| takedown_online_holders_minutes_max | 1882 |
| takedown_all_holders_hours_p90 | 12 |
| takedown_holders_never_told | 0 |
| unallocated_subscription_cents | 0 |

Per day: `daily.csv`. Per artist: `artists.csv`.

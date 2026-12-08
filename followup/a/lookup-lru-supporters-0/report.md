# Simulation report

1000 listeners, 5000 artists, 90 days of which the first 30 are warm-up, seed 1.

These numbers come from a model. What the model assumes is in
`docs/decisions/0016-simulator-model.md`; the scenario is in `scenario.txt`
next to this file, and running it again gives the same numbers.

## Headlines

- **Traffic served by peers:** 73.6% of fetched audio bytes (73.5% in the last 30 days). Artist origins 26.4%, fallback origin 0.0%.
- **Plays:** 1855944, of which 71.7% were already on the device and 1762 (0.1%) found no source.
- **Time to first audio** (plays that needed the network): p50 422 ms, p95 1252 ms, p99 1666 ms.
- **Gini of artist earnings:** 0.798 (it would be 0.783 if subscriptions were pooled).
- **Gini of serving load across listener devices:** 0.601. Phones uploaded 23.7%, laptops 76.3%, supporters 0.0%.
- **Hash failures:** 321.
- **Origin bandwidth:** 532602 MB in total; busiest hour of any origin 0.1 Mbit/s. Fallback origin 0 MB.
- **Bottom tenth of artists:** 49 MB per origin, 70.9% of their audio came from an origin or the fallback.
- **Top tenth of artists:** 243 MB per origin, 10.3% of their audio came from an origin or the fallback.

## All numbers

| Metric | Value |
|---|---:|
| days_measured | 60 |
| events | 4414788 |
| plays | 1855944 |
| plays_already_on_device_percent | 71.7 |
| plays_needing_network | 522984 |
| plays_failed | 1762 |
| plays_failed_percent | 0.1 |
| peer_served_percent | 73.6 |
| peer_served_percent_last_30_days | 73.5 |
| origin_served_percent | 26.4 |
| fallback_served_percent | 0.0 |
| share_of_bytes_at_64k_percent | 18.0 |
| peer_served_percent_at_64k | 47.2 |
| peer_served_percent_at_128k | 79.4 |
| relayed_share_of_peer_traffic_percent | 5.8 |
| first_audio_from_a_peer_percent | 36.7 |
| plays_with_start_fetched_ahead_percent | 0.0 |
| ttfa_ms_p50 | 422 |
| ttfa_ms_p95 | 1252 |
| ttfa_ms_p99 | 1666 |
| ttfa_all_plays_ms_p50 | 0 |
| ttfa_all_plays_ms_p95 | 846 |
| ttfa_all_plays_ms_p99 | 1302 |
| gini_artist_earnings | 0.798 |
| gini_artist_earnings_if_pooled | 0.783 |
| gini_serving_load | 0.601 |
| upload_by_phones_percent | 23.7 |
| upload_by_laptops_percent | 76.3 |
| upload_by_supporters_percent | 0.0 |
| hash_failures | 321 |
| wasted_mb | 5 |
| fetched_gb | 2015.6 |
| origin_gb | 532.6 |
| mobile_data_gb | 365.1 |
| origin_mb | 532602 |
| fallback_mb | 0 |
| origin_peak_hour_mbit | 0.1 |
| top_tenth_share_of_plays_percent | 74.4 |
| top_tenth_origin_mb_per_artist | 243 |
| top_tenth_fallback_mb_per_artist | 0 |
| top_tenth_origin_and_fallback_share_percent | 10.3 |
| top_tenth_origin_peak_hour_mbit | 0.1 |
| bottom_tenth_share_of_plays_percent | 0.9 |
| bottom_tenth_origin_mb_per_artist | 49 |
| bottom_tenth_fallback_mb_per_artist | 0 |
| bottom_tenth_origin_and_fallback_share_percent | 70.9 |
| bottom_tenth_origin_peak_hour_mbit | 0.1 |
| peer_served_percent_artists_decile_1 | 89.7 |
| peer_served_percent_artists_decile_2 | 66.7 |
| peer_served_percent_artists_decile_3 | 56.0 |
| peer_served_percent_artists_decile_4 | 48.0 |
| peer_served_percent_artists_decile_5 | 43.7 |
| peer_served_percent_artists_decile_6 | 40.2 |
| peer_served_percent_artists_decile_7 | 35.1 |
| peer_served_percent_artists_decile_8 | 33.2 |
| peer_served_percent_artists_decile_9 | 32.4 |
| peer_served_percent_artists_decile_10 | 29.1 |
| no_online_holder_percent_artists_decile_1 | 10.4 |
| no_online_holder_percent_artists_decile_2 | 35.2 |
| no_online_holder_percent_artists_decile_3 | 45.4 |
| no_online_holder_percent_artists_decile_4 | 53.0 |
| no_online_holder_percent_artists_decile_5 | 57.5 |
| no_online_holder_percent_artists_decile_6 | 60.3 |
| no_online_holder_percent_artists_decile_7 | 64.9 |
| no_online_holder_percent_artists_decile_8 | 66.7 |
| no_online_holder_percent_artists_decile_9 | 67.4 |
| no_online_holder_percent_artists_decile_10 | 71.1 |
| no_online_holder_percent | 27.3 |
| gini_artist_plays | 0.782 |
| gini_origin_bytes_per_play | 0.343 |
| active_releases | 12998 |
| availability_percent | 65.8 |
| availability_if_independent_percent | 71.3 |
| active_catalogue_99_percent_available_percent | 5.7 |
| active_catalogue_99_percent_available_if_independent_percent | 11.5 |
| availability_64k_percent | 24.8 |
| availability_64k_if_independent_percent | 26.3 |
| active_catalogue_99_percent_available_64k_percent | 0.8 |
| active_catalogue_99_percent_available_64k_if_independent_percent | 1.4 |
| replication_exponent | 0.73 |
| peak_hour_of_day | 11 |
| peak_hour_demand_mbit | 5.4 |
| peak_hour_peer_upload_capacity_mbit | 756.8 |
| peak_hour_capacity_over_demand | 139.4 |
| peak_hour_peer_served_percent | 73.2 |
| sketch_overlap_error_rms | 0.000 |
| sketch_true_overlap_mean | 0.000 |
| mobile_data_plays_needing_network | 159217 |
| mobile_data_radio_wakeups_per_play | 1.0 |
| mobile_data_mb | 365102 |
| mobile_data_radio_joules_per_play | 12.2 |
| second_requests_sent_by_hedging | 0 |
| holder_lookups | 422715 |
| origin_mb_for_starts_during_lookups | 6173 |
| hours_a_revoked_release_can_still_be_served | 24 |
| status_requests_per_origin_per_day | 112 |
| status_requests_to_fallback | 0 |
| evictions | 447608 |
| refused_requests | 29384 |
| attempts_on_sources_that_had_gone | 1752 |
| transfers_cut_by_source_leaving | 467 |
| times_neighbours_were_asked_for_a_track | 664224 |
| neighbours_told_each_time | 9.9 |
| peers_that_saw_a_listeners_whole_library | 0 |
| cohorts | 0 |
| smallest_cohort | n/a |
| takedowns | 6 |
| takedown_copies_on_listener_devices | 507 |
| takedown_online_holders_minutes_p50 | 456 |
| takedown_online_holders_minutes_p90 | 1285 |
| takedown_online_holders_minutes_max | 1882 |
| takedown_all_holders_hours_p90 | 13 |
| takedown_holders_never_told | 0 |
| unallocated_subscription_cents | 0 |

Per day: `daily.csv`. Per artist: `artists.csv`.

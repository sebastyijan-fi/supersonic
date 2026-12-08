# Simulation report

1000 listeners, 5000 artists, 90 days of which the first 30 are warm-up, seed 1.

These numbers come from a model. What the model assumes is in
`docs/decisions/0016-simulator-model.md`; the scenario is in `scenario.txt`
next to this file, and running it again gives the same numbers.

## Headlines

- **Traffic served by peers:** 84.8% of fetched audio bytes (84.5% in the last 30 days). Artist origins 15.2%, fallback origin 0.0%.
- **Plays:** 1937590, of which 59.9% were already on the device and 2205 (0.1%) found no source.
- **Time to first audio** (plays that needed the network): p50 362 ms, p95 926 ms, p99 1252 ms.
- **Gini of artist earnings:** 0.797 (it would be 0.783 if subscriptions were pooled).
- **Gini of serving load across listener devices:** 0.714. Phones uploaded 15.8%, laptops 15.4%, supporters 68.8%.
- **Hash failures:** 481.
- **Origin bandwidth:** 424265 MB in total; busiest hour of any origin 0.1 Mbit/s. Fallback origin 0 MB.
- **Bottom tenth of artists:** 40 MB per origin, 55.4% of their audio came from an origin or the fallback.
- **Top tenth of artists:** 230 MB per origin, 6.2% of their audio came from an origin or the fallback.

## All numbers

| Metric | Value |
|---|---:|
| days_measured | 60 |
| events | 4801356 |
| plays | 1937590 |
| plays_already_on_device_percent | 59.9 |
| plays_needing_network | 774505 |
| plays_failed | 2205 |
| plays_failed_percent | 0.1 |
| peer_served_percent | 84.8 |
| peer_served_percent_last_30_days | 84.5 |
| origin_served_percent | 15.2 |
| fallback_served_percent | 0.0 |
| share_of_bytes_at_64k_percent | 17.8 |
| peer_served_percent_at_64k | 59.9 |
| peer_served_percent_at_128k | 90.2 |
| relayed_share_of_peer_traffic_percent | 5.1 |
| first_audio_from_a_peer_percent | 43.0 |
| plays_with_start_fetched_ahead_percent | 0.0 |
| ttfa_ms_p50 | 362 |
| ttfa_ms_p95 | 926 |
| ttfa_ms_p99 | 1252 |
| ttfa_all_plays_ms_p50 | 0 |
| ttfa_all_plays_ms_p95 | 786 |
| ttfa_all_plays_ms_p99 | 1136 |
| gini_artist_earnings | 0.797 |
| gini_artist_earnings_if_pooled | 0.783 |
| gini_serving_load | 0.714 |
| upload_by_phones_percent | 15.8 |
| upload_by_laptops_percent | 15.4 |
| upload_by_supporters_percent | 68.8 |
| hash_failures | 481 |
| wasted_mb | 7 |
| fetched_gb | 2785.3 |
| origin_gb | 424.2 |
| mobile_data_gb | 496.5 |
| origin_mb | 424265 |
| fallback_mb | 0 |
| origin_peak_hour_mbit | 0.1 |
| top_tenth_share_of_plays_percent | 74.5 |
| top_tenth_origin_mb_per_artist | 230 |
| top_tenth_fallback_mb_per_artist | 0 |
| top_tenth_origin_and_fallback_share_percent | 6.2 |
| top_tenth_origin_peak_hour_mbit | 0.1 |
| bottom_tenth_share_of_plays_percent | 0.9 |
| bottom_tenth_origin_mb_per_artist | 40 |
| bottom_tenth_fallback_mb_per_artist | 0 |
| bottom_tenth_origin_and_fallback_share_percent | 55.4 |
| bottom_tenth_origin_peak_hour_mbit | 0.1 |
| peer_served_percent_artists_decile_1 | 93.8 |
| peer_served_percent_artists_decile_2 | 79.9 |
| peer_served_percent_artists_decile_3 | 72.0 |
| peer_served_percent_artists_decile_4 | 64.2 |
| peer_served_percent_artists_decile_5 | 59.2 |
| peer_served_percent_artists_decile_6 | 57.4 |
| peer_served_percent_artists_decile_7 | 52.0 |
| peer_served_percent_artists_decile_8 | 50.2 |
| peer_served_percent_artists_decile_9 | 46.5 |
| peer_served_percent_artists_decile_10 | 44.6 |
| no_online_holder_percent_artists_decile_1 | 7.3 |
| no_online_holder_percent_artists_decile_2 | 23.3 |
| no_online_holder_percent_artists_decile_3 | 30.9 |
| no_online_holder_percent_artists_decile_4 | 37.4 |
| no_online_holder_percent_artists_decile_5 | 42.0 |
| no_online_holder_percent_artists_decile_6 | 43.7 |
| no_online_holder_percent_artists_decile_7 | 48.9 |
| no_online_holder_percent_artists_decile_8 | 50.1 |
| no_online_holder_percent_artists_decile_9 | 53.1 |
| no_online_holder_percent_artists_decile_10 | 55.3 |
| no_online_holder_percent | 16.1 |
| gini_artist_plays | 0.782 |
| gini_origin_bytes_per_play | 0.391 |
| active_releases | 13015 |
| availability_percent | 88.6 |
| availability_if_independent_percent | 89.1 |
| active_catalogue_99_percent_available_percent | 40.9 |
| active_catalogue_99_percent_available_if_independent_percent | 41.0 |
| availability_64k_percent | 38.0 |
| availability_64k_if_independent_percent | 40.7 |
| active_catalogue_99_percent_available_64k_percent | 0.3 |
| active_catalogue_99_percent_available_64k_if_independent_percent | 0.6 |
| replication_exponent | 0.66 |
| peak_hour_of_day | 11 |
| peak_hour_demand_mbit | 7.1 |
| peak_hour_peer_upload_capacity_mbit | 2183.0 |
| peak_hour_capacity_over_demand | 303.5 |
| peak_hour_peer_served_percent | 84.9 |
| sketch_overlap_error_rms | 0.000 |
| sketch_true_overlap_mean | 0.000 |
| mobile_data_plays_needing_network | 239368 |
| mobile_data_radio_wakeups_per_play | 1.0 |
| mobile_data_mb | 496535 |
| mobile_data_radio_joules_per_play | 12.0 |
| second_requests_sent_by_hedging | 0 |
| holder_lookups | 536671 |
| origin_mb_for_starts_during_lookups | 10377 |
| hours_a_revoked_release_can_still_be_served | 24 |
| status_requests_per_origin_per_day | 154 |
| status_requests_to_fallback | 0 |
| evictions | 640232 |
| refused_requests | 22478 |
| attempts_on_sources_that_had_gone | 2163 |
| transfers_cut_by_source_leaving | 397 |
| times_neighbours_were_asked_for_a_track | 922467 |
| neighbours_told_each_time | 9.9 |
| peers_that_saw_a_listeners_whole_library | 0 |
| cohorts | 0 |
| smallest_cohort | n/a |
| takedowns | 6 |
| takedown_copies_on_listener_devices | 543 |
| takedown_online_holders_minutes_p50 | 265 |
| takedown_online_holders_minutes_p90 | 831 |
| takedown_online_holders_minutes_max | 1882 |
| takedown_all_holders_hours_p90 | 12 |
| takedown_holders_never_told | 0 |
| unallocated_subscription_cents | 0 |

Per day: `daily.csv`. Per artist: `artists.csv`.

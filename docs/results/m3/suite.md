# Simulation suite

1000 listeners, 5000 artists, 90 days, seed 1.

`baseline` is the protocol as the node implements it today. Every other
run changes only what its name says. The listeners, their devices and
what they play are identical in every run with the same seed, catalogue
and share of supporters. The first 30 days are warm-up and not measured. All numbers: `comparison.csv`; each run has its own
directory with a report, the scenario and per-day and per-artist CSVs.

These numbers come from a model: see
`docs/decisions/0016-simulator-model.md` for what it assumes.

## Every run

| Run | Peers % | Origins % | Fallback % | Fetched GB | On device % | Failed plays | First audio p50 ms | p95 | p99 | No online holder % |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| baseline | 41.9 | 58.1 | 0.0 | 2092.3 | 72.5 | 1750 | 312 | 792 | 1156 | 21.9 |
| no-refresh | 3.7 | 96.3 | 0.0 | 2090.2 | 72.5 | 2633 | 506 | 1114 | 1430 | 21.9 |
| fallback | 41.8 | 57.9 | 0.3 | 2097.3 | 72.5 | 0 | 312 | 816 | 1252 | 21.9 |
| sketch | 42.7 | 57.3 | 0.0 | 2092.2 | 72.5 | 1662 | 252 | 746 | 990 | 21.9 |
| sketch-eps-3 | 42.4 | 57.6 | 0.0 | 2092.6 | 72.5 | 1681 | 372 | 1013 | 1365 | 21.9 |
| sketch-eps-2 | 42.2 | 57.8 | 0.0 | 2092.5 | 72.5 | 1670 | 372 | 966 | 1252 | 21.9 |
| sketch-eps-1 | 41.8 | 58.2 | 0.0 | 2092.6 | 72.5 | 1710 | 372 | 926 | 1252 | 21.9 |
| cohort | 42.5 | 57.5 | 0.0 | 2092.5 | 72.5 | 1716 | 312 | 816 | 1216 | 21.9 |
| hedge | 42.0 | 58.0 | 0.0 | 2092.6 | 72.5 | 1719 | 312 | 778 | 1156 | 21.9 |
| hedge-at-once | 42.0 | 58.0 | 0.0 | 2092.6 | 72.5 | 1719 | 312 | 778 | 1156 | 21.9 |
| prefetch | 41.8 | 58.2 | 0.0 | 2092.5 | 72.5 | 1678 | 0 | 287 | 736 | 21.9 |
| rarity-local | 45.0 | 55.0 | 0.0 | 2341.2 | 68.0 | 1929 | 312 | 816 | 1156 | 17.7 |
| rarity-hint | 48.4 | 51.6 | 0.0 | 2786.5 | 59.9 | 2176 | 313 | 816 | 1156 | 16.1 |
| keep-score-7 | 43.0 | 57.0 | 0.0 | 2133.5 | 71.7 | 1761 | 312 | 792 | 1156 | 20.5 |
| keep-score-14 | 43.9 | 56.1 | 0.0 | 2199.7 | 70.5 | 1784 | 312 | 816 | 1156 | 19.4 |
| keep-score-30 | 45.8 | 54.2 | 0.0 | 2358.6 | 67.7 | 1875 | 312 | 816 | 1156 | 17.6 |
| keep-score-14-local | 43.0 | 57.0 | 0.0 | 2135.9 | 71.7 | 1720 | 312 | 792 | 1156 | 20.3 |
| marginal-7 | 42.2 | 57.8 | 0.0 | 2098.2 | 72.4 | 1751 | 312 | 792 | 1156 | 21.1 |
| marginal-14 | 42.2 | 57.8 | 0.0 | 2100.2 | 72.3 | 1751 | 312 | 792 | 1156 | 21.1 |
| marginal-30 | 42.2 | 57.8 | 0.0 | 2107.6 | 72.2 | 1757 | 312 | 792 | 1156 | 21.0 |
| marginal-14-local | 43.4 | 56.6 | 0.0 | 2223.2 | 70.1 | 1830 | 312 | 816 | 1156 | 19.0 |
| keep-heads | 42.0 | 58.0 | 0.0 | 2173.5 | 70.8 | 1724 | 312 | 772 | 1142 | 22.6 |
| nat-aware | 41.9 | 58.1 | 0.0 | 2092.4 | 72.5 | 1732 | 312 | 778 | 1156 | 21.9 |
| skip-gated | 40.0 | 60.0 | 0.0 | 1851.4 | 69.6 | 1794 | 312 | 772 | 1156 | 23.2 |
| burst-after-30s | 40.0 | 60.0 | 0.0 | 1851.4 | 69.6 | 1794 | 312 | 772 | 1156 | 23.2 |
| gossip | 41.9 | 58.1 | 0.0 | 2092.4 | 72.5 | 1738 | 312 | 778 | 1156 | 21.9 |
| lookup-tracker | 81.0 | 19.0 | 0.0 | 2094.9 | 72.5 | 652 | 423 | 1243 | 1666 | 22.0 |
| lookup-origin | 81.0 | 19.0 | 0.0 | 2092.0 | 72.5 | 1733 | 423 | 1243 | 1666 | 21.9 |
| lookup-dht | 79.4 | 20.6 | 0.0 | 2093.3 | 72.5 | 741 | 959 | 21319 | 31336 | 22.0 |
| lookup-cohort | 59.4 | 40.6 | 0.0 | 2093.5 | 72.5 | 1244 | 492 | 1293 | 1691 | 21.9 |
| lookup-tracker-hybrid | 80.7 | 19.3 | 0.0 | 2095.0 | 72.5 | 654 | 348 | 866 | 1252 | 22.0 |
| lookup-origin-hybrid | 80.7 | 19.3 | 0.0 | 2091.8 | 72.5 | 1721 | 348 | 866 | 1252 | 21.9 |
| lookup-dht-hybrid | 79.1 | 20.9 | 0.0 | 2093.3 | 72.5 | 734 | 372 | 1312 | 1676 | 22.0 |
| all | 41.3 | 58.5 | 0.3 | 1934.1 | 68.2 | 0 | 0 | 236 | 712 | 22.8 |
| all-sketch | 44.0 | 55.8 | 0.2 | 1934.2 | 68.2 | 0 | 0 | 190 | 556 | 22.8 |
| all-lookup-tracker-hybrid | 79.8 | 20.1 | 0.1 | 1933.8 | 68.2 | 0 | 0 | 236 | 786 | 22.8 |
| all-lookup-origin-hybrid | 79.6 | 20.1 | 0.3 | 1933.8 | 68.2 | 0 | 0 | 236 | 786 | 22.8 |
| grace-24h-refresh-1h | 41.8 | 58.2 | 0.0 | 2092.4 | 72.5 | 1755 | 312 | 778 | 1156 | 21.9 |
| grace-24h-refresh-24h | 41.8 | 58.2 | 0.0 | 2092.5 | 72.5 | 1738 | 312 | 778 | 1156 | 21.9 |
| grace-72h-refresh-1h | 41.8 | 58.2 | 0.0 | 2092.4 | 72.5 | 1751 | 312 | 778 | 1156 | 21.9 |
| grace-72h-refresh-6h | 41.9 | 58.1 | 0.0 | 2092.3 | 72.5 | 1747 | 312 | 792 | 1156 | 21.9 |
| grace-72h-refresh-24h | 42.0 | 58.0 | 0.0 | 2092.5 | 72.5 | 1691 | 312 | 778 | 1156 | 21.9 |
| grace-7d-refresh-1h | 41.8 | 58.2 | 0.0 | 2092.4 | 72.5 | 1751 | 312 | 778 | 1156 | 21.9 |
| grace-7d-refresh-6h | 41.9 | 58.1 | 0.0 | 2092.3 | 72.5 | 1747 | 312 | 792 | 1156 | 21.9 |
| grace-7d-refresh-24h | 42.0 | 58.0 | 0.0 | 2092.5 | 72.5 | 1691 | 312 | 778 | 1156 | 21.9 |
| supporters-0 | 39.6 | 60.4 | 0.0 | 2015.9 | 71.7 | 1746 | 392 | 1216 | 1556 | 27.3 |
| supporters-2 | 41.1 | 58.9 | 0.0 | 2036.3 | 71.9 | 1734 | 372 | 1076 | 1556 | 25.5 |
| supporters-5 | 41.5 | 58.5 | 0.0 | 2062.7 | 72.2 | 1742 | 313 | 816 | 1252 | 23.5 |
| supporters-15 | 42.4 | 57.6 | 0.0 | 2160.1 | 73.1 | 1741 | 312 | 756 | 1142 | 19.2 |
| all-supporters-0 | 38.8 | 60.9 | 0.3 | 1871.3 | 67.3 | 0 | 0 | 313 | 756 | 28.3 |
| all-supporters-2 | 40.4 | 59.3 | 0.3 | 1887.9 | 67.5 | 0 | 0 | 253 | 736 | 26.5 |
| all-supporters-15 | 41.9 | 57.9 | 0.3 | 1993.0 | 69.0 | 0 | 0 | 190 | 676 | 19.9 |
| zipf-0.8 | 38.5 | 61.5 | 0.0 | 2805.5 | 61.6 | 2344 | 312 | 792 | 1156 | 23.0 |
| zipf-1.2 | 45.2 | 54.8 | 0.0 | 1378.0 | 82.8 | 1174 | 312 | 778 | 1156 | 20.9 |
| high-160k | 44.2 | 55.8 | 0.0 | 2788.3 | 68.7 | 1924 | 312 | 816 | 1156 | 22.7 |
| slow-peers | 41.9 | 58.1 | 0.0 | 2092.3 | 72.5 | 1750 | 312 | 742 | 1095 | 21.9 |
| slow-peers-hedge | 42.0 | 58.0 | 0.0 | 2092.5 | 72.5 | 1721 | 312 | 742 | 969 | 21.9 |
| slow-clients | 41.9 | 58.1 | 0.0 | 2092.3 | 72.5 | 1750 | 342 | 1065 | 1165 | 21.9 |
| slow-clients-hedge | 42.0 | 58.0 | 0.0 | 2092.6 | 72.5 | 1719 | 328 | 1062 | 1156 | 21.9 |
| hostile-5 | 41.6 | 58.4 | 0.0 | 2092.6 | 72.5 | 1718 | 312 | 792 | 1156 | 21.9 |
| hostile-20 | 40.2 | 59.8 | 0.0 | 2092.4 | 72.5 | 1753 | 334 | 816 | 1181 | 21.9 |
| 50-artists | 74.6 | 25.4 | 0.0 | 1046.5 | 87.1 | 837 | 253 | 816 | 1142 | 2.1 |
| 50-artists-all | 73.5 | 26.3 | 0.2 | 989.0 | 84.9 | 0 | 0 | 236 | 713 | 2.3 |
| seed-2 | 41.1 | 58.9 | 0.0 | 2012.5 | 73.0 | 1423 | 312 | 778 | 1156 | 22.0 |
| seed-3 | 40.3 | 59.7 | 0.0 | 2109.1 | 71.6 | 1608 | 312 | 780 | 1156 | 22.6 |
| seed-4 | 40.3 | 59.7 | 0.0 | 2015.6 | 73.3 | 1555 | 312 | 778 | 1156 | 22.3 |
| seed-5 | 39.1 | 60.9 | 0.0 | 1888.2 | 74.0 | 1435 | 312 | 778 | 1156 | 22.7 |
| lookup-tracker-hybrid-seed-2 | 80.2 | 19.8 | 0.0 | 2014.7 | 73.0 | 533 | 348 | 866 | 1252 | 22.1 |
| lookup-tracker-hybrid-seed-3 | 80.0 | 20.0 | 0.0 | 2112.5 | 71.6 | 558 | 348 | 866 | 1252 | 22.6 |
| lookup-tracker-hybrid-seed-4 | 80.3 | 19.7 | 0.0 | 2018.2 | 73.3 | 579 | 362 | 866 | 1252 | 22.3 |
| lookup-tracker-hybrid-seed-5 | 79.6 | 20.4 | 0.0 | 1890.3 | 74.0 | 511 | 362 | 866 | 1252 | 22.7 |
| lookup-origin-hybrid-seed-2 | 80.2 | 19.8 | 0.0 | 2012.1 | 73.0 | 1455 | 348 | 866 | 1252 | 22.1 |
| lookup-origin-hybrid-seed-3 | 80.0 | 20.0 | 0.0 | 2108.7 | 71.6 | 1601 | 348 | 866 | 1252 | 22.6 |
| lookup-origin-hybrid-seed-4 | 80.2 | 19.8 | 0.0 | 2015.3 | 73.3 | 1530 | 362 | 866 | 1252 | 22.3 |
| lookup-origin-hybrid-seed-5 | 79.6 | 20.4 | 0.0 | 1887.9 | 74.0 | 1440 | 362 | 866 | 1252 | 22.7 |
| all-seed-2 | 40.8 | 58.9 | 0.3 | 1857.0 | 68.8 | 0 | 0 | 236 | 712 | 23.0 |
| all-seed-3 | 40.0 | 59.7 | 0.3 | 1951.4 | 67.3 | 0 | 0 | 236 | 712 | 23.4 |
| all-seed-4 | 39.7 | 60.0 | 0.3 | 1857.6 | 69.2 | 0 | 0 | 236 | 712 | 23.3 |
| all-seed-5 | 38.6 | 61.2 | 0.3 | 1731.8 | 70.1 | 0 | 0 | 236 | 736 | 23.8 |

## How much is chance

The baseline with five seeds: different listeners, artists and devices each time.

| Run | Peers % | On device % | First audio p50 ms | p95 | No online holder % | Gini artist plays | Gini origin bytes per play |
|---|---:|---:|---:|---:|---:|---:|---:|
| baseline | 41.9 | 72.5 | 312 | 792 | 21.9 | 0.782 | 0.225 |
| seed-2 | 41.1 | 73.0 | 312 | 778 | 22.0 | 0.783 | 0.225 |
| seed-3 | 40.3 | 71.6 | 312 | 780 | 22.6 | 0.781 | 0.220 |
| seed-4 | 40.3 | 73.3 | 312 | 778 | 22.3 | 0.783 | 0.224 |
| seed-5 | 39.1 | 74.0 | 312 | 778 | 22.7 | 0.780 | 0.226 |

## Headline numbers with their spread

Mean and 95% confidence interval of the mean over five seeds (five different worlds: other listeners, artists and devices). The rows marked "vs baseline" are differences from the baseline with the same seed.

| Run | Peers % | Origins GB | On device % | First audio p50 ms | p95 ms | No online holder % | Least played tenth: peers % |
|---|---:|---:|---:|---:|---:|---:|---:|
| baseline | 40.5 ± 1.3 | 1202.2 ± 50.1 | 72.9 ± 1.1 | 312.0 ± 0.0 | 781.2 ± 7.6 | 22.3 ± 0.4 | 5.3 ± 0.3 |
| lookup-tracker-hybrid | 80.2 ± 0.5 | 401.6 ± 16.4 | 72.9 ± 1.1 | 353.6 ± 9.5 | 866.0 ± 0.0 | 22.3 ± 0.4 | 42.2 ± 0.8 |
| lookup-tracker-hybrid vs baseline | 39.6 ± 0.8 | -800.6 ± 34.1 | 0.0 ± 0.0 | 41.6 ± 9.5 | 84.8 ± 7.6 | 0.0 ± 0.1 | 36.8 ± 0.7 |
| lookup-origin-hybrid | 80.1 ± 0.5 | 401.6 ± 16.5 | 72.9 ± 1.1 | 353.6 ± 9.5 | 866.0 ± 0.0 | 22.3 ± 0.4 | 42.1 ± 0.8 |
| lookup-origin-hybrid vs baseline | 39.6 ± 0.8 | -800.6 ± 33.9 | 0.0 ± 0.0 | 41.6 ± 9.5 | 84.8 ± 7.6 | 0.0 ± 0.1 | 36.7 ± 0.7 |
| all | 40.1 ± 1.3 | 1113.0 ± 49.6 | 68.7 ± 1.3 | 0.0 ± 0.0 | 236.0 ± 0.0 | 23.3 ± 0.5 | 4.9 ± 0.3 |
| all vs baseline | -0.5 ± 0.2 | -89.2 ± 3.6 | -4.2 ± 0.2 | -312.0 ± 0.0 | -545.2 ± 7.6 | 1.0 ± 0.1 | -0.5 ± 0.5 |

## Finding a peer that has the track

"No online holder" is the share of plays waiting on the network for which no online listener device held the whole track at the bitrate wanted. The rest could have come from a peer, had the listener's device known whom to ask.

| Run | Peers % | First audio from a peer % | No online holder % | p95 ms | Asks of neighbours | Neighbours told each time | Peers that saw a listener's whole library | Sketch: true overlap, mean | Sketch: error of estimate, rms | Cohorts | Smallest | Lookups |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| baseline | 41.9 | 37.3 | 21.9 | 792 | 674744 | 9.9 | 0 | 0.000 | 0.000 | 0 | n/a | 0 |
| sketch | 42.7 | 39.7 | 21.9 | 746 | 0 | 0 | 998 | 0.000 | 0.000 | 0 | n/a | 0 |
| sketch-eps-3 | 42.4 | 38.3 | 21.9 | 1013 | 674823 | 9.9 | 0 | 0.102 | 0.085 | 0 | n/a | 0 |
| sketch-eps-2 | 42.2 | 38.1 | 21.9 | 966 | 674762 | 9.9 | 0 | 0.103 | 0.122 | 0 | n/a | 0 |
| sketch-eps-1 | 41.8 | 37.7 | 21.9 | 926 | 674831 | 9.9 | 0 | 0.105 | 0.340 | 0 | n/a | 0 |
| cohort | 42.5 | 37.9 | 21.9 | 816 | 674745 | 9.9 | 0 | 0.000 | 0.000 | 5 | 43 | 0 |
| lookup-tracker | 81.0 | 78.1 | 22.0 | 1243 | 674619 | 9.9 | 0 | 0.000 | 0.000 | 0 | n/a | 428250 |
| all | 41.3 | 31.0 | 22.8 | 236 | 1253329 | 9.9 | 0 | 0.000 | 0.000 | 5 | 43 | 0 |
| all-sketch | 44.0 | 33.3 | 22.8 | 190 | 0 | 0 | 996 | 0.000 | 0.000 | 0 | n/a | 0 |
| all-lookup-tracker-hybrid | 79.8 | 31.3 | 22.8 | 236 | 1253525 | 9.9 | 0 | 0.000 | 0.000 | 5 | 43 | 811241 |

## Looking further for a holder

When no neighbour has the track. Tracker: one party knows which online device holds which track. Origin: the artist's origin knows it for its own releases. DHT: holders leave records anyone can read; slower, and records linger after a device has gone. Cohort: 30 more devices of the listener's cohort are asked. Hybrid: the origin sends the first chunks while the lookup runs.

| Run | Peers % | Origins GB | of which starts, MB | p50 ms | p95 | p99 | Lookups | Attempts on devices that had gone | Devices told what is wanted, per ask | Least played tenth: peers % | Upload by supporters % |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| baseline | 41.9 | 1216.3 | 0 | 312 | 792 | 1156 | 0 | 1725 | 9.9 | 5.7 | 94.8 |
| lookup-tracker | 81.0 | 397.0 | 0 | 423 | 1243 | 1666 | 428250 | 645 | 9.9 | 43.0 | 67.4 |
| lookup-origin | 81.0 | 396.8 | 0 | 423 | 1243 | 1666 | 426464 | 1709 | 9.9 | 43.0 | 67.5 |
| lookup-dht | 79.4 | 430.3 | 0 | 959 | 21319 | 31336 | 428790 | 189231 | 9.9 | 43.0 | 68.7 |
| lookup-cohort | 59.4 | 849.8 | 0 | 492 | 1293 | 1691 | 424437 | 1228 | 26.0 | 15.7 | 76.1 |
| lookup-tracker-hybrid | 80.7 | 404.0 | 7095 | 348 | 866 | 1252 | 428345 | 1638 | 9.9 | 42.7 | 67.5 |
| lookup-origin-hybrid | 80.7 | 404.3 | 7105 | 348 | 866 | 1252 | 426785 | 1698 | 9.9 | 42.7 | 67.6 |
| lookup-dht-hybrid | 79.1 | 437.0 | 8091 | 372 | 1312 | 1676 | 428451 | 189887 | 9.9 | 42.6 | 68.9 |
| all | 41.3 | 1131.0 | 0 | 0 | 236 | 712 | 0 | 3136 | 9.9 | 4.8 | 92.2 |
| all-lookup-tracker-hybrid | 79.8 | 388.6 | 459 | 0 | 236 | 786 | 811241 | 1140 | 9.9 | 38.2 | 66.2 |
| all-lookup-origin-hybrid | 79.6 | 388.7 | 459 | 0 | 236 | 786 | 807398 | 3108 | 9.9 | 38.2 | 66.4 |

## Freshness: how long a device serves on its last check, and how often it checks

A device that has not heard of a revocation can go on serving for the grace period after its last check: that is the worst case in the second column. The takedown columns are what was measured for the takedowns in the run.

| Run | Peers % | Worst case: hours a revoked release is still served | Refused requests | Status requests per origin per day | Online holders told: p50 min | p90 min | All holders told: p90 h |
|---|---:|---:|---:|---:|---:|---:|---:|
| baseline | 41.9 | 24 | 639 | 143 | 272 | 831 | 12 |
| no-refresh | 3.7 | 24 | 747953 | 0 | 97130 | 100764 | 1679 |
| grace-24h-refresh-1h | 41.8 | 24 | 707 | 471 | 36 | 332 | 12 |
| grace-24h-refresh-24h | 41.8 | 24 | 2137 | 106 | 578 | 1329 | 16 |
| grace-72h-refresh-1h | 41.8 | 72 | 703 | 471 | 36 | 332 | 12 |
| grace-72h-refresh-6h | 41.9 | 72 | 629 | 143 | 272 | 831 | 12 |
| grace-72h-refresh-24h | 42.0 | 72 | 797 | 106 | 578 | 1326 | 16 |
| grace-7d-refresh-1h | 41.8 | 168 | 703 | 471 | 36 | 332 | 12 |
| grace-7d-refresh-6h | 41.9 | 168 | 629 | 143 | 272 | 831 | 12 |
| grace-7d-refresh-24h | 42.0 | 168 | 797 | 106 | 578 | 1326 | 16 |

## What a full cache evicts

Availability: of the releases played, sampled hourly, the share of time some online listener device held one. Replication exponent: how replicas follow plays (1 = in proportion, 0.5 = square root, the reference).

| Run | Peers % | On device % | Origins GB | Availability % | Catalogue 99% available % | Replication exponent | Least played tenth: peers % | Evictions |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| baseline | 41.9 | 72.5 | 1216.3 | 86.9 | 39.2 | 0.74 | 5.7 | 404321 |
| rarity-local | 45.0 | 68.0 | 1287.5 | 88.2 | 40.3 | 0.70 | 6.2 | 468113 |
| rarity-hint | 48.4 | 59.9 | 1438.1 | 88.6 | 40.9 | 0.66 | 5.6 | 640458 |
| keep-score-7 | 43.0 | 71.7 | 1215.9 | 87.5 | 39.5 | 0.72 | 5.6 | 414737 |
| keep-score-14 | 43.9 | 70.5 | 1233.9 | 87.8 | 39.8 | 0.70 | 5.4 | 435920 |
| keep-score-30 | 45.8 | 67.7 | 1279.3 | 88.2 | 40.3 | 0.69 | 5.8 | 491309 |
| keep-score-14-local | 43.0 | 71.7 | 1216.4 | 87.4 | 39.6 | 0.72 | 5.9 | 412429 |
| marginal-7 | 42.2 | 72.4 | 1213.7 | 86.9 | 39.1 | 0.74 | 5.7 | 402625 |
| marginal-14 | 42.2 | 72.3 | 1214.9 | 86.9 | 39.1 | 0.74 | 5.7 | 403048 |
| marginal-30 | 42.2 | 72.2 | 1217.6 | 86.9 | 39.1 | 0.74 | 5.7 | 404391 |
| marginal-14-local | 43.4 | 70.1 | 1258.1 | 88.1 | 40.0 | 0.70 | 5.9 | 430413 |
| keep-heads | 42.0 | 70.8 | 1260.1 | 86.7 | 39.1 | 0.75 | 5.8 | 580341 |

## Starting playback

Time to first audio for plays that needed the network, ms. Slow peers: 20% of requests to a peer are 400 ms slow and no play is slow on the listener's side; slow clients: the reverse.

| Run | p50 | p95 | p99 | All plays p95 | Start fetched ahead % | Second requests | Wasted MB | Relayed % of peer traffic |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| baseline | 312 | 792 | 1156 | 676 | 0.0 | 0 | 0 | 2.9 |
| hedge | 312 | 778 | 1156 | 676 | 0.0 | 125038 | 5 | 1.8 |
| hedge-at-once | 312 | 778 | 1156 | 676 | 0.0 | 129040 | 406 | 1.7 |
| prefetch | 0 | 287 | 736 | 0 | 93.0 | 0 | 0 | 2.8 |
| nat-aware | 312 | 778 | 1156 | 676 | 0.0 | 0 | 0 | 1.1 |
| lookup-tracker | 423 | 1243 | 1666 | 846 | 0.0 | 0 | 6 | 4.3 |
| all | 0 | 236 | 712 | 0 | 94.3 | 6679 | 1 | 1.2 |
| slow-peers | 312 | 742 | 1095 | 676 | 0.0 | 0 | 0 | 2.9 |
| slow-peers-hedge | 312 | 742 | 969 | 676 | 0.0 | 125481 | 5 | 2.0 |
| slow-clients | 342 | 1065 | 1165 | 712 | 0.0 | 0 | 0 | 2.9 |
| slow-clients-hedge | 328 | 1062 | 1156 | 712 | 0.0 | 124573 | 5 | 1.5 |

## How much is fetched

| Run | Fetched GB | Origins GB | Peers % | Mobile data GB | Radio wake-ups per play | Radio J per play | Bytes at 64k % | Peers % at 64k | Peers % at high rate |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| baseline | 2092.3 | 1216.3 | 41.9 | 329.4 | 1.0 | 12.2 | 15.6 | 1.5 | 49.3 |
| skip-gated | 1851.4 | 1110.3 | 40.0 | 288.6 | 14.8 | 150.3 | 15.4 | 1.4 | 47.1 |
| burst-after-30s | 1851.4 | 1110.3 | 40.0 | 288.6 | 1.7 | 18.9 | 15.4 | 1.4 | 47.1 |
| all | 1934.1 | 1131.0 | 41.3 | 308.0 | 15.2 | 154.3 | 15.8 | 1.9 | 48.6 |
| high-160k | 2788.3 | 1555.1 | 44.2 | 379.5 | 1.0 | 12.1 | 13.5 | 1.5 | 50.9 |

## Peer-served % by artist popularity

Tenths of artists, most played first.

| Run | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | Top tenth's share of plays % |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| baseline | 60.8 | 25.9 | 16.6 | 12.4 | 10.9 | 9.7 | 7.7 | 6.6 | 6.1 | 5.7 | 74.5 |
| lookup-tracker | 93.3 | 78.2 | 70.3 | 62.3 | 57.5 | 55.5 | 50.3 | 48.7 | 45.0 | 43.0 | 74.5 |
| all | 59.8 | 23.6 | 15.1 | 10.8 | 9.5 | 8.4 | 7.3 | 6.1 | 5.3 | 4.8 | 74.5 |
| all-lookup-tracker-hybrid | 92.6 | 76.6 | 67.8 | 58.8 | 53.8 | 51.6 | 46.5 | 44.2 | 40.7 | 38.2 | 74.5 |
| zipf-0.8 | 60.0 | 31.8 | 23.1 | 19.8 | 17.5 | 14.9 | 13.5 | 13.3 | 11.9 | 10.0 | 55.8 |
| zipf-1.2 | 59.8 | 16.7 | 9.8 | 6.8 | 5.3 | 3.9 | 3.8 | 2.7 | 2.3 | 2.4 | 88.3 |
| 50-artists | 79.0 | 76.9 | 77.3 | 72.8 | 73.6 | 75.4 | 71.9 | 70.3 | 66.4 | 67.2 | 47.3 |
| 50-artists-all | 78.7 | 76.1 | 76.3 | 71.9 | 71.4 | 74.2 | 70.6 | 69.1 | 63.9 | 64.4 | 47.3 |

## No online holder %, by artist popularity

| Run | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| baseline | 8.9 | 26.7 | 34.0 | 40.9 | 45.1 | 46.9 | 52.0 | 52.9 | 55.7 | 57.8 |
| lookup-tracker | 8.9 | 26.7 | 34.1 | 40.9 | 45.1 | 47.0 | 52.0 | 53.0 | 55.7 | 57.9 |
| all | 9.4 | 27.3 | 35.7 | 43.5 | 48.2 | 49.9 | 55.3 | 56.8 | 59.6 | 61.7 |
| all-lookup-tracker-hybrid | 9.4 | 27.3 | 35.7 | 43.5 | 48.2 | 49.9 | 55.3 | 56.8 | 59.5 | 61.7 |
| zipf-0.8 | 10.4 | 24.2 | 29.2 | 32.5 | 35.6 | 38.2 | 40.4 | 41.1 | 43.3 | 46.3 |
| zipf-1.2 | 8.5 | 32.7 | 44.7 | 52.6 | 59.7 | 63.0 | 66.8 | 68.8 | 73.4 | 77.9 |
| 50-artists | 1.2 | 1.0 | 1.0 | 2.3 | 2.6 | 2.1 | 2.2 | 2.9 | 4.1 | 4.8 |
| 50-artists-all | 0.8 | 1.1 | 1.2 | 2.9 | 3.1 | 2.7 | 2.6 | 3.7 | 4.9 | 5.4 |

## How many supporters

Share of listeners running a desktop supporter node: 0, 2, 5, 8 (the baseline and `all`) and 15%.

| Run | Peers % | Origins GB | Least played tenth: MB per origin | origin+fallback % | Most played tenth: origin+fallback % | No online holder % | Availability % | Upload by supporters % |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| baseline | 41.9 | 1216.3 | 69 | 94.3 | 39.2 | 21.9 | 86.9 | 94.8 |
| all | 41.3 | 1131.0 | 61 | 95.2 | 40.2 | 22.8 | 83.2 | 92.2 |
| supporters-0 | 39.6 | 1218.5 | 66 | 95.6 | 41.7 | 27.3 | 65.8 | 0.0 |
| supporters-2 | 41.1 | 1199.5 | 67 | 95.3 | 40.2 | 25.5 | 74.6 | 80.9 |
| supporters-5 | 41.5 | 1206.3 | 68 | 95.1 | 39.7 | 23.5 | 82.3 | 91.7 |
| supporters-15 | 42.4 | 1244.3 | 73 | 94.3 | 38.2 | 19.2 | 92.8 | 97.3 |
| all-supporters-0 | 38.8 | 1139.1 | 59 | 96.2 | 43.0 | 28.3 | 61.0 | 0.0 |
| all-supporters-2 | 40.4 | 1120.3 | 59 | 95.9 | 41.4 | 26.5 | 69.9 | 69.2 |
| all-supporters-15 | 41.9 | 1153.1 | 64 | 94.5 | 39.1 | 19.9 | 90.3 | 96.1 |

## Availability and capacity

Availability as measured, and as the holders' uptimes would predict if devices came and went independently. Capacity: what the listener devices online at the busiest hour could upload, against what was fetched then.

| Run | Releases played | Availability % | if independent | Catalogue 99% available % | if independent | At 64k: availability % | if independent | Peak demand Mbit/s | Peer capacity Mbit/s | Peers % at peak |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| baseline | 13015 | 86.9 | 87.7 | 39.2 | 39.8 | 22.8 | 24.0 | 5.4 | 2401.3 | 41.9 |
| lookup-tracker | 13015 | 86.9 | 87.7 | 39.2 | 39.8 | 22.8 | 24.0 | 5.4 | 2401.3 | 81.9 |
| all | 13015 | 83.2 | 84.1 | 34.0 | 34.5 | 23.6 | 25.0 | 5.0 | 2401.3 | 41.3 |
| supporters-0 | 12998 | 65.8 | 71.3 | 5.7 | 11.5 | 24.8 | 26.3 | 5.4 | 756.8 | 39.6 |
| supporters-15 | 13008 | 92.8 | 93.0 | 53.8 | 53.5 | 21.0 | 21.9 | 5.4 | 3436.1 | 42.6 |

## Who serves, who earns, who pays

The Gini of plays is set by what listeners like; no protocol choice changes it. It is here to check the workload.

| Run | Gini serving load | Phones % | Laptops % | Supporters % | Gini artist plays | Gini earnings | if pooled | Gini origin bytes per play | Busiest origin hour Mbit/s |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| baseline | 0.909 | 1.0 | 4.2 | 94.8 | 0.782 | 0.797 | 0.783 | 0.225 | 0.3 |
| lookup-tracker | 0.731 | 13.0 | 19.6 | 67.4 | 0.782 | 0.797 | 0.783 | 0.393 | 0.1 |
| all | 0.901 | 1.4 | 6.5 | 92.2 | 0.782 | 0.797 | 0.783 | 0.226 | 0.2 |
| supporters-0 | 0.701 | 13.9 | 86.1 | 0.0 | 0.782 | 0.798 | 0.783 | 0.215 | 0.3 |
| zipf-0.8 | 0.908 | 0.7 | 4.9 | 94.4 | 0.606 | 0.633 | 0.610 | 0.218 | 0.3 |
| zipf-1.2 | 0.909 | 1.2 | 3.9 | 94.9 | 0.903 | 0.912 | 0.905 | 0.260 | 0.5 |

## Devices that send bad data

0.5% (baseline), 5% and 20% of listener devices corrupt half of what they send.

| Run | Chunks that failed | Wasted MB | Peers % | p50 ms | p95 | p99 |
|---|---:|---:|---:|---:|---:|---:|
| baseline | 32 | 0 | 41.9 | 312 | 792 | 1156 |
| hostile-5 | 6625 | 108 | 41.6 | 312 | 792 | 1156 |
| hostile-20 | 30517 | 499 | 40.2 | 334 | 816 | 1181 |

## Takedowns

| Run | Copies on devices | Online holders told: p50 min | p90 min | max min | All holders told: p90 h | Never told |
|---|---:|---:|---:|---:|---:|---:|
| baseline | 523 | 272 | 831 | 1882 | 12 | 0 |
| no-refresh | 523 | 97130 | 100764 | 114804 | 1679 | 523 |
| gossip | 523 | 0 | 0 | 0 | 12 | 0 |
| all | 592 | 0 | 0 | 4 | 11 | 0 |

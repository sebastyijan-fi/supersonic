#!/usr/bin/env bash
# Follow-ups (c), (d), (e). Origin as tracker and hybrid start on, as in
# (a) and (b); the comparison is b/origin-only (same settings, nothing
# else changed). (e) also without lookup, against M3's cohort run.
cd "$(dirname "$0")"
mkdir -p cde
L="--set holder_lookup=origin --set hybrid_start=true"
run() { name=$1; shift; [ -f cde/$name/summary.csv ] || nice -n 15 bin/sim-cde run "$@" --out cde/$name > cde/$name.log 2>&1; }
export -f run
{
echo "c-keep-both $L --set supporters_keep_both=true"
echo "c-64k-origin-only $L --set low_rendition_from_origins_only=true"
echo "d-desktops-supporters $L --set artist_desktops=true"
echo "d-desktops-laptops $L --set artist_desktops=true --set artist_desktops_are_laptops=true"
echo "e-cohort-artist --set overlay=cohort"
echo "e-cohort-genre --set overlay=cohort --set cohort_by_genre=true"
echo "e-cohort-artist-lookup $L --set overlay=cohort"
echo "e-cohort-genre-lookup $L --set overlay=cohort --set cohort_by_genre=true"
} | xargs -P 2 -I{} bash -c 'run {}'
echo finished

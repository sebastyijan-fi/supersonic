#!/usr/bin/env bash
# Shared origin: 30 artists on one server, against an origin each.
# Origin as tracker and hybrid start on, as in the earlier follow-ups.
cd "$(dirname "$0")"
L="--scenario base.txt --set artists=30 --set holder_lookup=origin --set hybrid_start=true"
run() { name=$1; shift; [ -f $name/summary.csv ] || nice -n 15 bin/sim run "$@" --out $name > $name.log 2>&1; }
export -f run
{
echo "own $L"
echo "shared $L --set artists_per_origin=30"
echo "shared-outages-4 $L --set artists_per_origin=30 --set origin_outages_per_30_days=4"
echo "shared-remember $L --set artists_per_origin=30 --set remember_holders=true"
echo "shared-mirror $L --set artists_per_origin=30 --set remember_holders=true --set lookup_mirrors=1"
echo "shared-5000 $L --set artists_per_origin=30 --set listeners=5000"
echo "own-5000 $L --set listeners=5000"
} | xargs -P 3 -I{} bash -c 'run {}'
echo finished

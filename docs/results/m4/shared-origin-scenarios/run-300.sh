#!/usr/bin/env bash
# The same question with a catalogue ten times the size: 300 artists,
# on ten servers of 30 or on a server each.
cd "$(dirname "$0")"
L="--scenario base.txt --set artists=300 --set holder_lookup=origin --set hybrid_start=true"
run() { name=$1; shift; [ -f $name/summary.csv ] || nice -n 15 bin/sim run "$@" --out $name > $name.log 2>&1; }
export -f run
{
echo "own-300 $L"
echo "shared-300 $L --set artists_per_origin=30"
echo "shared-300-outages-4 $L --set artists_per_origin=30 --set origin_outages_per_30_days=4"
echo "own-300-outages-4 $L --set origin_outages_per_30_days=4"
} | xargs -P 2 -I{} bash -c 'run {}'
echo finished

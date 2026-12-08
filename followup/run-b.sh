#!/usr/bin/env bash
# Follow-up (b): lookups when the origin is down. Origin as tracker and
# hybrid start on throughout; what varies is who else can answer a lookup.
# The second group makes origins fail far more often, so that the effect
# can be seen at all: at the default (one outage a month of 30 to 360
# minutes) an origin is away about 0.5% of the time.
cd "$(dirname "$0")"
mkdir -p b
L="--set holder_lookup=origin --set hybrid_start=true"
run() { name=$1; shift; [ -f b/$name/summary.csv ] || nice -n 15 bin/sim-b run $L "$@" --out b/$name > b/$name.log 2>&1; }
export -f run; export L
OUT="--set origin_outages_per_30_days=10 --set origin_outage_minutes_min=120 --set origin_outage_minutes_max=720"
{
echo "origin-only"
echo "remembered --set remember_holders=true"
echo "mirrors-1 --set lookup_mirrors=1"
echo "mirrors-2 --set lookup_mirrors=2"
echo "mirrors-2-remembered --set lookup_mirrors=2 --set remember_holders=true"
echo "outages-origin-only $OUT"
echo "outages-remembered $OUT --set remember_holders=true"
echo "outages-mirrors-1 $OUT --set lookup_mirrors=1"
echo "outages-mirrors-2 $OUT --set lookup_mirrors=2"
echo "outages-mirrors-2-remembered $OUT --set lookup_mirrors=2 --set remember_holders=true"
echo "outages-no-lookup $OUT --set holder_lookup=none --set hybrid_start=false"
} | xargs -P 2 -I{} bash -c 'run {}'
echo finished

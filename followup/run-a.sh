#!/usr/bin/env bash
# Follow-up (a): the supporter sweep and the eviction policies, with the
# artist's origin as tracker and hybrid start on.
cd "$(dirname "$0")"
L="--set holder_lookup=origin --set hybrid_start=true"
run() { name=$1; shift; [ -f a/$name/summary.csv ] || nice -n 15 bin/sim-a run $L "$@" --out a/$name > a/$name.log 2>&1; }
export -f run; export L
{
echo "lookup-lru-supporters-8"
for s in 0 2 5 15; do echo "lookup-lru-supporters-$s --set supporter_percent=$s"; done
for e in rarity_local rarity_hint keep_score_7 keep_score_30 marginal_14; do echo "lookup-$e --set eviction=$e"; done
} | xargs -P 2 -I{} bash -c 'run {}'
echo finished

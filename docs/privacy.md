# What others can learn about you

Written for people who use Supersonic, in plain words. It says what the
network shows about a listener **today**. The precise version is in
[`spec/threats.md`](spec/threats.md).

Supersonic has no central server that streams music to you. You get music
from the artist's own server and from other listeners' devices, and your
device passes on what it holds. That has consequences.

**The artist's server knows you fetched from it.** When you play a track,
your device asks the artist's server who else has it, and usually fetches
the start of the track from that server. The server sees your device's
internet address and its current device key, and which track you asked
for. That is the artist's server, not ours.

**The artist's server lists your device as a holder.** Once you have a
track, your device tells the artist's server so, and the server gives your
device's address to other listeners who want that track. Listings last a
day and are renewed while you keep the track.

**Other listeners see your address.** A listener who fetches from your
device, or whom you fetch from, sees your internet address, as with any
peer-to-peer software.

**Your device key changes every week.** Your device identifies itself with
a key. It makes a new one every seven days, the next time the app starts,
so that nobody can follow your device by its key over months.

**What that does not hide.**

- Two artists who compare their servers' lists in the same week can see
  that one device holds music by both.
- Your internet address stays the same for as long as your provider
  leaves it, and it shows across key changes. On a home connection it
  identifies your household about as well as a key would.
- A device with an unusual collection can be recognised by the
  collection.

**What nobody collects.** There are no accounts yet, no listening history
on any server of ours, and no analytics. What you play is known to the
servers and devices you fetched it from, as above, and to nobody else.

**Not built yet.** A mode that sends every connection through a relay,
which would hide your address from artists and other listeners at the
cost of speed. A separate key for each artist.

//! Who holds what: the list an artist's origin keeps of the devices that
//! hold that artist's audio, and the messages that fill and read it
//! (ADR 0020).
//!
//! A device that holds some of a blob tells the origin (an
//! **announcement**); a device that wants the blob asks the origin who
//! holds it (a **lookup**). The origin checks nothing about an
//! announcement except who made it: the transport authenticates the
//! announcer's key, so no device can be announced by another. Whether a
//! holder really has the bytes is found out by whoever asks it, chunk by
//! verified chunk, as with any source.
//!
//! Everything here is untrusted input with a bound: the size of a
//! message, the holders kept per blob, the blobs per holder, the entries
//! in all. No I/O; the clock and the randomness are passed in.

use std::collections::{BTreeMap, BTreeSet};

use crate::cbor::Value;
use crate::types::{Blake3Hash, PublicKey, Timestamp};

/// How long an announcement counts, in seconds, from when the origin
/// received it. The same as the revocation grace period: a holder that
/// has not been in touch for this long has stopped serving anyway
/// (`copy::DEFAULT_REVOCATION_GRACE_SECS`), and one that is in touch
/// renews its announcements on that schedule.
pub const ANNOUNCEMENT_TTL_SECS: u64 = 24 * 60 * 60;
/// Longest address text a holder may give for itself, in bytes.
pub const MAX_ADDRESS_BYTES: usize = 2048;
/// Most blobs named in one announcement or withdrawal.
pub const MAX_ROOTS_PER_REQUEST: usize = 1024;
/// Largest request, in bytes.
pub const MAX_REQUEST_BYTES: usize = 40 * 1024;
/// Most holders named in one answer to a lookup.
pub const MAX_HOLDERS_IN_ANSWER: usize = 8;
/// Largest answer, in bytes.
pub const MAX_ANSWER_BYTES: usize = 17 * 1024;
/// Most holders kept for one blob: the most recently announced.
pub const MAX_HOLDERS_PER_BLOB: usize = 64;
/// Most blobs one holder may be listed for.
pub const MAX_BLOBS_PER_HOLDER: usize = 4096;
/// How long after a holder was checked for a blob it is listed again
/// without a new check. Half the lifetime of an announcement: a holder
/// that renews every 6 hours is checked on every second renewal.
pub const RECHECK_AFTER_SECS: u64 = 12 * 60 * 60;
/// The length of the period over which a device's requests are counted.
pub const BUDGET_PERIOD_SECS: u64 = 6 * 60 * 60;
/// Most blobs one device may announce in a period: twice what it may be
/// listed for, so that a device at the limit can renew.
pub const MAX_ANNOUNCED_PER_PERIOD: u32 = 2 * MAX_BLOBS_PER_HOLDER as u32;
/// Most reports of a holder that did not serve one device may make in a
/// period.
pub const MAX_REPORTS_PER_PERIOD: u32 = 256;
/// Default limit on entries in a whole table.
pub const DEFAULT_MAX_ENTRIES: usize = 1 << 18;

/// What a device sends to an origin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// "I hold some or all of these blobs, and can be reached at
    /// `address`."
    Announce {
        /// How to reach the announcer. Opaque here; the receiver checks
        /// that it names the key the transport authenticated.
        address: String,
        /// The blobs, by root.
        roots: Vec<Blake3Hash>,
    },
    /// "I no longer hold these."
    Withdraw {
        /// The blobs, by root.
        roots: Vec<Blake3Hash>,
    },
    /// "Who holds this blob?"
    Lookup {
        /// The blob.
        root: Blake3Hash,
        /// How many holders the asker wants at most.
        max: u8,
    },
    /// "This holder, which you named, did not give me any of this blob."
    /// The origin does not take the reporter's word: it checks the
    /// holder again and drops it if the check fails.
    Report {
        /// The blob.
        root: Blake3Hash,
        /// The holder's key.
        holder: PublicKey,
    },
}

/// Why bytes are not a request or an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum HoldersError {
    /// Longer than the limit for its kind.
    #[error("the message is too large")]
    TooLarge,
    /// Not the canonical encoding of a message this version knows.
    #[error("the message is malformed")]
    Malformed,
    /// A count or a length in it is over its limit.
    #[error("the message names too much")]
    TooMany,
}

fn roots_value(roots: &[Blake3Hash]) -> Value {
    Value::Array(
        roots
            .iter()
            .map(|root| Value::Bytes(root.as_bytes().to_vec()))
            .collect(),
    )
}

fn root_of(value: &Value) -> Result<Blake3Hash, HoldersError> {
    match value {
        Value::Bytes(bytes) => <[u8; 32]>::try_from(bytes.as_slice())
            .map(Blake3Hash::from_bytes)
            .map_err(|_| HoldersError::Malformed),
        _ => Err(HoldersError::Malformed),
    }
}

/// Roots: at least one, at most the limit, strictly ascending (so each
/// request has one encoding and names no blob twice).
fn roots_of(value: &Value) -> Result<Vec<Blake3Hash>, HoldersError> {
    let Value::Array(items) = value else {
        return Err(HoldersError::Malformed);
    };
    if items.len() > MAX_ROOTS_PER_REQUEST {
        return Err(HoldersError::TooMany);
    }
    let roots = items.iter().map(root_of).collect::<Result<Vec<_>, _>>()?;
    let ascending = roots
        .windows(2)
        .all(|pair| pair[0].as_bytes() < pair[1].as_bytes());
    if roots.is_empty() || !ascending {
        return Err(HoldersError::Malformed);
    }
    Ok(roots)
}

fn address_ok(address: &str) -> bool {
    !address.is_empty()
        && address.len() <= MAX_ADDRESS_BYTES
        && !address.chars().any(char::is_control)
}

impl Request {
    /// The canonical encoding. `None` if the request is over a limit or
    /// its roots are not strictly ascending: such a request cannot be
    /// sent.
    pub fn encode(&self) -> Option<Vec<u8>> {
        let value = match self {
            Request::Announce { address, roots } => Value::Array(vec![
                Value::Uint(0),
                Value::Text(address.clone()),
                roots_value(roots),
            ]),
            Request::Withdraw { roots } => Value::Array(vec![Value::Uint(1), roots_value(roots)]),
            Request::Lookup { root, max } => Value::Array(vec![
                Value::Uint(2),
                Value::Bytes(root.as_bytes().to_vec()),
                Value::Uint(u64::from(*max)),
            ]),
            Request::Report { root, holder } => Value::Array(vec![
                Value::Uint(3),
                Value::Bytes(root.as_bytes().to_vec()),
                Value::Bytes(holder.as_bytes().to_vec()),
            ]),
        };
        let bytes = value.encode();
        (Request::decode(&bytes).as_ref() == Ok(self)).then_some(bytes)
    }

    /// Reads a request, checking every limit.
    pub fn decode(bytes: &[u8]) -> Result<Self, HoldersError> {
        if bytes.len() > MAX_REQUEST_BYTES {
            return Err(HoldersError::TooLarge);
        }
        let Ok(Value::Array(items)) = Value::decode(bytes) else {
            return Err(HoldersError::Malformed);
        };
        match items.as_slice() {
            [Value::Uint(0), Value::Text(address), roots] => {
                if address.len() > MAX_ADDRESS_BYTES {
                    return Err(HoldersError::TooMany);
                }
                if !address_ok(address) {
                    return Err(HoldersError::Malformed);
                }
                Ok(Request::Announce {
                    address: address.clone(),
                    roots: roots_of(roots)?,
                })
            }
            [Value::Uint(1), roots] => Ok(Request::Withdraw {
                roots: roots_of(roots)?,
            }),
            [Value::Uint(2), root, Value::Uint(max)] => {
                let max = u8::try_from(*max).map_err(|_| HoldersError::TooMany)?;
                if max == 0 || usize::from(max) > MAX_HOLDERS_IN_ANSWER {
                    return Err(HoldersError::TooMany);
                }
                Ok(Request::Lookup {
                    root: root_of(root)?,
                    max,
                })
            }
            [Value::Uint(3), root, Value::Bytes(holder)] => Ok(Request::Report {
                root: root_of(root)?,
                holder: <[u8; 32]>::try_from(holder.as_slice())
                    .map(PublicKey::from_bytes)
                    .map_err(|_| HoldersError::Malformed)?,
            }),
            _ => Err(HoldersError::Malformed),
        }
    }
}

/// The answer to an announcement, a withdrawal or a report. After an
/// announcement: how many of the blobs named the origin lists the device
/// for or has taken to check. Otherwise 0.
pub fn encode_count(count: usize) -> Vec<u8> {
    Value::Uint(count as u64).encode()
}

/// Reads the answer to an announcement or a withdrawal.
pub fn decode_count(bytes: &[u8]) -> Result<usize, HoldersError> {
    if bytes.len() > 9 {
        return Err(HoldersError::TooLarge);
    }
    match Value::decode(bytes) {
        Ok(Value::Uint(count)) if count <= MAX_ROOTS_PER_REQUEST as u64 => Ok(count as usize),
        Ok(Value::Uint(_)) => Err(HoldersError::TooMany),
        _ => Err(HoldersError::Malformed),
    }
}

/// The answer to a lookup: the addresses of holders, as they gave them.
/// Addresses beyond [`MAX_HOLDERS_IN_ANSWER`] are left out.
pub fn encode_holders(addresses: &[String]) -> Vec<u8> {
    Value::Array(
        addresses
            .iter()
            .take(MAX_HOLDERS_IN_ANSWER)
            .map(|address| Value::Text(address.clone()))
            .collect(),
    )
    .encode()
}

/// Reads the answer to a lookup. The addresses are whatever the holders
/// claimed; the caller parses them and treats each as an untrusted source.
pub fn decode_holders(bytes: &[u8]) -> Result<Vec<String>, HoldersError> {
    if bytes.len() > MAX_ANSWER_BYTES {
        return Err(HoldersError::TooLarge);
    }
    let Ok(Value::Array(items)) = Value::decode(bytes) else {
        return Err(HoldersError::Malformed);
    };
    if items.len() > MAX_HOLDERS_IN_ANSWER {
        return Err(HoldersError::TooMany);
    }
    items
        .into_iter()
        .map(|item| match item {
            Value::Text(address) if address_ok(&address) => Ok(address),
            _ => Err(HoldersError::Malformed),
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    holder: PublicKey,
    address: String,
    at: Timestamp,
}

/// The list an origin keeps. In memory only: after a restart it fills
/// again as holders renew.
#[derive(Clone, Debug)]
pub struct HolderTable {
    by_blob: BTreeMap<Blake3Hash, Vec<Entry>>,
    blobs_of: BTreeMap<PublicKey, BTreeSet<Blake3Hash>>,
    entries: usize,
    max_entries: usize,
}

impl Default for HolderTable {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_ENTRIES)
    }
}

fn live(entry: &Entry, now: Timestamp) -> bool {
    now.0 < entry.at.0.saturating_add(ANNOUNCEMENT_TTL_SECS)
}

impl HolderTable {
    /// An empty table that will hold at most `max_entries` entries.
    pub fn new(max_entries: usize) -> Self {
        Self {
            by_blob: BTreeMap::new(),
            blobs_of: BTreeMap::new(),
            entries: 0,
            max_entries,
        }
    }

    /// How many entries (holder and blob pairs) are kept, expired ones
    /// not yet removed included.
    pub fn len(&self) -> usize {
        self.entries
    }

    /// Whether the table is empty.
    pub fn is_empty(&self) -> bool {
        self.entries == 0
    }

    fn remove_where(&mut self, root: &Blake3Hash, gone: impl Fn(&Entry) -> bool) {
        let Some(list) = self.by_blob.get_mut(root) else {
            return;
        };
        let mut kept = Vec::with_capacity(list.len());
        for entry in list.drain(..) {
            if gone(&entry) {
                self.entries -= 1;
                if let Some(blobs) = self.blobs_of.get_mut(&entry.holder) {
                    blobs.remove(root);
                    if blobs.is_empty() {
                        self.blobs_of.remove(&entry.holder);
                    }
                }
            } else {
                kept.push(entry);
            }
        }
        if kept.is_empty() {
            self.by_blob.remove(root);
        } else {
            *list = kept;
        }
    }

    /// Removes every announcement that no longer counts at `now`.
    pub fn expire(&mut self, now: Timestamp) {
        let roots: Vec<Blake3Hash> = self.by_blob.keys().copied().collect();
        for root in roots {
            self.remove_where(&root, |entry| !live(entry, now));
        }
    }

    /// Records that `holder`, reachable at `address`, holds some of
    /// `root`, as of `now` (the table owner's clock). Returns whether the
    /// holder is listed for the blob afterwards.
    ///
    /// A holder already listed is renewed. A blob keeps its
    /// [`MAX_HOLDERS_PER_BLOB`] most recent announcements. A holder at
    /// its limit of blobs takes no more. A table that is full of
    /// announcements that still count makes room by dropping one of the
    /// holder that is listed for the most blobs, so that no few holders
    /// can fill it and shut the others out; only that holder itself is
    /// then refused.
    pub fn announce(
        &mut self,
        holder: PublicKey,
        address: &str,
        root: Blake3Hash,
        now: Timestamp,
    ) -> bool {
        if !address_ok(address) {
            return false;
        }
        if let Some(entry) = self
            .by_blob
            .get_mut(&root)
            .and_then(|list| list.iter_mut().find(|entry| entry.holder == holder))
        {
            entry.at = now;
            entry.address = address.to_owned();
            return true;
        }
        if self.blobs_of.get(&holder).map_or(0, BTreeSet::len) >= MAX_BLOBS_PER_HOLDER {
            return false;
        }
        self.remove_where(&root, |entry| !live(entry, now));
        if self.by_blob.get(&root).map_or(0, Vec::len) >= MAX_HOLDERS_PER_BLOB {
            let oldest = self.by_blob[&root]
                .iter()
                .min_by_key(|entry| entry.at)
                .map(|entry| entry.holder);
            self.remove_where(&root, |entry| Some(entry.holder) == oldest);
        }
        if self.entries >= self.max_entries {
            self.expire(now);
        }
        if self.entries >= self.max_entries {
            let heaviest = self
                .blobs_of
                .iter()
                .max_by_key(|(_, blobs)| blobs.len())
                .map(|(heaviest, blobs)| (*heaviest, blobs.len()));
            let Some((heaviest, listed)) = heaviest else {
                return false;
            };
            // With one more the newcomer would be as heavy as the
            // heaviest (or is the heaviest): the table is full of
            // holders like it, and it is refused.
            let own = self.blobs_of.get(&holder).map_or(0, BTreeSet::len);
            if own + 1 >= listed {
                return false;
            }
            let dropped = self.blobs_of[&heaviest].iter().next().copied();
            if let Some(dropped) = dropped {
                self.remove_where(&dropped, |entry| entry.holder == heaviest);
            }
        }
        if self.entries >= self.max_entries {
            return false;
        }
        self.by_blob.entry(root).or_default().push(Entry {
            holder,
            address: address.to_owned(),
            at: now,
        });
        self.blobs_of.entry(holder).or_default().insert(root);
        self.entries += 1;
        true
    }

    /// Where `holder` said it can be reached, if it is listed for `root`.
    pub fn address_of(&self, holder: PublicKey, root: Blake3Hash) -> Option<&str> {
        self.by_blob
            .get(&root)?
            .iter()
            .find(|entry| entry.holder == holder)
            .map(|entry| entry.address.as_str())
    }

    /// Whether `holder` is listed for `root` on a check that is recent
    /// enough ([`RECHECK_AFTER_SECS`]) for an announcement to be taken
    /// without another. [`HolderTable::announce`] is what records a
    /// check: the owner calls it when the holder has passed one.
    pub fn checked_recently(&self, holder: PublicKey, root: Blake3Hash, now: Timestamp) -> bool {
        self.by_blob.get(&root).is_some_and(|list| {
            list.iter().any(|entry| {
                entry.holder == holder && now.0 < entry.at.0.saturating_add(RECHECK_AFTER_SECS)
            })
        })
    }

    /// Removes `holder` from the list for `root`.
    pub fn withdraw(&mut self, holder: PublicKey, root: Blake3Hash) {
        self.remove_where(&root, |entry| entry.holder == holder);
    }

    /// Removes everything listed for `root`: the blob is no longer
    /// something this origin answers for.
    pub fn forget(&mut self, root: Blake3Hash) {
        self.remove_where(&root, |_| true);
    }

    /// The blobs something is listed for.
    pub fn blobs(&self) -> impl Iterator<Item = Blake3Hash> + '_ {
        self.by_blob.keys().copied()
    }

    /// Up to `max` holders of `root` whose announcements count at `now`,
    /// as the addresses they gave, never including `asker` itself. Which
    /// ones, when there are more, depends on `pick`, which the caller
    /// draws at random so that load spreads over holders.
    pub fn lookup(
        &self,
        root: Blake3Hash,
        asker: PublicKey,
        max: usize,
        now: Timestamp,
        pick: u64,
    ) -> Vec<String> {
        let Some(list) = self.by_blob.get(&root) else {
            return Vec::new();
        };
        let fit: Vec<&Entry> = list
            .iter()
            .filter(|entry| entry.holder != asker && live(entry, now))
            .collect();
        if fit.is_empty() {
            return Vec::new();
        }
        let start = (pick % fit.len() as u64) as usize;
        (0..fit.len().min(max).min(MAX_HOLDERS_IN_ANSWER))
            .map(|n| fit[(start + n) % fit.len()].address.clone())
            .collect()
    }
}

/// Counts what each device asks of an origin, so that no one key can
/// make it do unbounded work. Per device and per period
/// ([`BUDGET_PERIOD_SECS`]): [`MAX_ANNOUNCED_PER_PERIOD`] blobs announced
/// and [`MAX_REPORTS_PER_PERIOD`] reports. Keys are free, so this bounds
/// a device, not an attacker; what bounds an attacker is that every
/// announcement is checked before it is listed, and the size of the
/// queue of checks.
#[derive(Clone, Debug)]
pub struct Budget<K = PublicKey> {
    used: BTreeMap<K, Used>,
}

impl<K> Default for Budget<K> {
    fn default() -> Self {
        Self {
            used: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Used {
    since: Timestamp,
    announced: u32,
    reports: u32,
}

/// Most devices a [`Budget`] counts at once. When it is full, counts
/// whose period has run out are dropped; if none has, the count that
/// was begun first is dropped. A new device is never refused for the
/// number of others.
pub const MAX_BUDGET_DEVICES: usize = 1 << 16;

impl<K: Ord + Copy> Budget<K> {
    fn entry(&mut self, device: K, now: Timestamp) -> Option<&mut Used> {
        let fresh = Used {
            since: now,
            announced: 0,
            reports: 0,
        };
        let current = |used: &Used| used.since <= now && now.0 - used.since.0 < BUDGET_PERIOD_SECS;
        if !self.used.contains_key(&device) && self.used.len() >= MAX_BUDGET_DEVICES {
            self.used.retain(|_, used| current(used));
            if self.used.len() >= MAX_BUDGET_DEVICES {
                let oldest = self
                    .used
                    .iter()
                    .min_by_key(|(_, used)| used.since)
                    .map(|(device, _)| *device);
                if let Some(oldest) = oldest {
                    self.used.remove(&oldest);
                }
            }
        }
        let used = self.used.entry(device).or_insert(fresh);
        if !current(used) {
            *used = fresh;
        }
        Some(used)
    }

    /// Whether `device` may announce one more blob now; if so, it is
    /// counted.
    pub fn take_announcement(&mut self, device: K, now: Timestamp) -> bool {
        match self.entry(device, now) {
            Some(used) if used.announced < MAX_ANNOUNCED_PER_PERIOD => {
                used.announced += 1;
                true
            }
            _ => false,
        }
    }

    /// Whether `device` may make one more report now; if so, it is
    /// counted.
    pub fn take_report(&mut self, device: K, now: Timestamp) -> bool {
        match self.entry(device, now) {
            Some(used) if used.reports < MAX_REPORTS_PER_PERIOD => {
                used.reports += 1;
                true
            }
            _ => false,
        }
    }

    /// How many devices are being counted.
    pub fn len(&self) -> usize {
        self.used.len()
    }

    /// Whether no device is being counted.
    pub fn is_empty(&self) -> bool {
        self.used.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn key(n: u16) -> PublicKey {
        let mut bytes = [0; 32];
        bytes[..2].copy_from_slice(&n.to_be_bytes());
        PublicKey::from_bytes(bytes)
    }

    fn root(n: u16) -> Blake3Hash {
        let mut bytes = [7; 32];
        bytes[..2].copy_from_slice(&n.to_be_bytes());
        Blake3Hash::from_bytes(bytes)
    }

    const T0: Timestamp = Timestamp(1_800_000_000);

    fn later(secs: u64) -> Timestamp {
        Timestamp(T0.0 + secs)
    }

    #[test]
    fn requests_have_one_encoding() {
        let requests = [
            Request::Announce {
                address: "aa@192.0.2.7:4433".into(),
                roots: vec![root(1), root(2)],
            },
            Request::Withdraw {
                roots: vec![root(9)],
            },
            Request::Lookup {
                root: root(3),
                max: 3,
            },
        ];
        for request in requests {
            let bytes = request.encode().unwrap();
            assert_eq!(Request::decode(&bytes), Ok(request));
        }
        // Not sendable: nothing named, a blob named twice, out of order,
        // too many, no address, a line break in the address, no holders
        // wanted, more wanted than an answer carries.
        let unsendable = [
            Request::Withdraw { roots: vec![] },
            Request::Withdraw {
                roots: vec![root(1), root(1)],
            },
            Request::Withdraw {
                roots: vec![root(2), root(1)],
            },
            Request::Withdraw {
                roots: (0..=MAX_ROOTS_PER_REQUEST as u16).map(root).collect(),
            },
            Request::Announce {
                address: String::new(),
                roots: vec![root(1)],
            },
            Request::Announce {
                address: "a\nb".into(),
                roots: vec![root(1)],
            },
            Request::Announce {
                address: "a".repeat(MAX_ADDRESS_BYTES + 1),
                roots: vec![root(1)],
            },
            Request::Lookup {
                root: root(1),
                max: 0,
            },
            Request::Lookup {
                root: root(1),
                max: MAX_HOLDERS_IN_ANSWER as u8 + 1,
            },
        ];
        for request in unsendable {
            assert_eq!(request.encode(), None, "{request:?}");
        }
        // The largest request there can be fits the limit.
        let largest = Request::Announce {
            address: "a".repeat(MAX_ADDRESS_BYTES),
            roots: (0..MAX_ROOTS_PER_REQUEST as u16).map(root).collect(),
        };
        assert!(largest.encode().unwrap().len() <= MAX_REQUEST_BYTES);
        assert_eq!(
            Request::decode(&vec![0; MAX_REQUEST_BYTES + 1]),
            Err(HoldersError::TooLarge)
        );
        // Unknown kinds and wrong shapes.
        for value in [
            Value::Array(vec![Value::Uint(3), Value::Bytes(vec![0; 32])]),
            Value::Array(vec![
                Value::Uint(2),
                Value::Bytes(vec![0; 31]),
                Value::Uint(1),
            ]),
            Value::Array(vec![Value::Uint(2), Value::Bytes(vec![0; 32])]),
            Value::Array(vec![]),
            Value::Uint(2),
        ] {
            assert_eq!(
                Request::decode(&value.encode()),
                Err(HoldersError::Malformed)
            );
        }
    }

    #[test]
    fn answers_are_bounded() {
        let addresses: Vec<String> = (0..20).map(|n| format!("holder-{n}")).collect();
        let answer = encode_holders(&addresses);
        assert_eq!(
            decode_holders(&answer).unwrap(),
            addresses[..MAX_HOLDERS_IN_ANSWER]
        );
        let largest = vec!["a".repeat(MAX_ADDRESS_BYTES); MAX_HOLDERS_IN_ANSWER];
        assert!(encode_holders(&largest).len() <= MAX_ANSWER_BYTES);
        assert_eq!(decode_holders(&encode_holders(&[])), Ok(vec![]));

        let nine = Value::Array(vec![Value::Text("a".into()); MAX_HOLDERS_IN_ANSWER + 1]);
        assert_eq!(decode_holders(&nine.encode()), Err(HoldersError::TooMany));
        let odd = Value::Array(vec![Value::Text("a\u{7}".into())]);
        assert_eq!(decode_holders(&odd.encode()), Err(HoldersError::Malformed));
        let odd = Value::Array(vec![Value::Uint(1)]);
        assert_eq!(decode_holders(&odd.encode()), Err(HoldersError::Malformed));
        assert_eq!(
            decode_holders(&vec![0; MAX_ANSWER_BYTES + 1]),
            Err(HoldersError::TooLarge)
        );

        assert_eq!(decode_count(&encode_count(3)), Ok(3));
        assert_eq!(
            decode_count(&encode_count(100_000)),
            Err(HoldersError::TooMany)
        );
        assert_eq!(decode_count(&[0x40]), Err(HoldersError::Malformed));
    }

    #[test]
    fn a_holder_is_listed_until_it_withdraws_or_goes_quiet() {
        let mut table = HolderTable::default();
        assert!(table.announce(key(1), "one", root(1), T0));
        assert!(table.announce(key(2), "two", root(1), later(100)));
        assert!(table.announce(key(1), "one", root(2), T0));
        assert_eq!(table.len(), 3);

        // The asker is never told about itself.
        assert_eq!(table.lookup(root(1), key(1), 8, later(200), 0), ["two"]);
        assert_eq!(
            table.lookup(root(1), key(9), 8, later(200), 0),
            ["one", "two"]
        );
        assert_eq!(
            table.lookup(root(1), key(9), 8, later(200), 1),
            ["two", "one"]
        );
        assert_eq!(table.lookup(root(1), key(9), 1, later(200), 1), ["two"]);
        assert_eq!(table.lookup(root(3), key(9), 8, later(200), 0), [""; 0]);

        // Announcing again renews, with the address now given.
        assert!(table.announce(key(1), "one, moved", root(1), later(50_000)));
        assert_eq!(table.len(), 3);
        // A day after the first announcements: only what was renewed.
        let next_day = later(ANNOUNCEMENT_TTL_SECS + 50);
        assert_eq!(
            table.lookup(root(1), key(9), 8, next_day, 0),
            ["one, moved", "two"]
        );
        let after = later(ANNOUNCEMENT_TTL_SECS + 100);
        assert_eq!(table.lookup(root(1), key(9), 8, after, 0), ["one, moved"]);
        assert_eq!(table.lookup(root(2), key(9), 8, after, 0), [""; 0]);
        table.expire(after);
        assert_eq!(table.len(), 1);

        table.withdraw(key(1), root(1));
        assert!(table.is_empty());
        assert_eq!(table.blobs().count(), 0);

        // An address that could not be sent is not taken either.
        assert!(!table.announce(key(1), "", root(1), T0));
        assert!(!table.announce(key(1), "a\nb", root(1), T0));
        assert!(table.is_empty());
    }

    #[test]
    fn the_limits_hold() {
        // A blob keeps the most recent announcements.
        let mut table = HolderTable::default();
        for n in 0..MAX_HOLDERS_PER_BLOB as u16 + 10 {
            assert!(table.announce(key(n), &format!("h{n}"), root(1), later(u64::from(n))));
        }
        assert_eq!(table.len(), MAX_HOLDERS_PER_BLOB);
        let all = |table: &HolderTable| -> Vec<String> {
            (0..MAX_HOLDERS_PER_BLOB as u64)
                .flat_map(|pick| table.lookup(root(1), key(9999), 1, later(100), pick))
                .collect()
        };
        let listed = all(&table);
        assert!(!listed.contains(&"h0".to_owned()) && !listed.contains(&"h9".to_owned()));
        assert!(listed.contains(&"h10".to_owned()) && listed.contains(&"h73".to_owned()));
        table.forget(root(1));
        assert!(table.is_empty());

        // A holder is listed for so many blobs and no more.
        let mut table = HolderTable::default();
        for n in 0..MAX_BLOBS_PER_HOLDER as u16 {
            assert!(table.announce(key(1), "one", root(n), T0));
        }
        assert!(!table.announce(key(1), "one", root(u16::MAX), T0));
        assert!(
            table.announce(key(1), "one", root(5), later(5)),
            "renewing is not adding"
        );
        assert!(table.announce(key(2), "two", root(u16::MAX), T0));
        table.withdraw(key(1), root(0));
        assert!(table.announce(key(1), "one", root(u16::MAX), T0));

        // A full table of holders that each list one blob takes nothing
        // new until something expires: nobody is heavier than the
        // newcomer.
        let mut table = HolderTable::new(3);
        for n in 0..3 {
            assert!(table.announce(key(n), "x", root(n), T0));
        }
        assert!(!table.announce(key(7), "x", root(7), later(10)));
        assert!(
            table.announce(key(0), "x", root(0), later(10)),
            "renewing still works"
        );
        assert!(table.announce(key(7), "x", root(7), later(ANNOUNCEMENT_TTL_SECS + 5)));
        assert_eq!(table.len(), 2);
    }

    /// A few keys that fill the table do not shut out everyone else: a
    /// newcomer takes a place from whoever is listed for the most.
    #[test]
    fn a_full_table_makes_room_at_the_cost_of_the_heaviest() {
        let mut table = HolderTable::new(100);
        // Two keys take everything.
        for n in 0..50 {
            assert!(table.announce(key(1), "one", root(n), T0));
            assert!(table.announce(key(2), "two", root(100 + n), T0));
        }
        assert_eq!(table.len(), 100);
        // Forty others still get in, one blob each, and the table stays
        // within its size.
        for n in 0..40 {
            assert!(table.announce(key(10 + n), "new", root(200 + n), later(1)));
            assert_eq!(table.len(), 100);
            assert_eq!(
                table.lookup(root(200 + n), key(9999), 8, later(1), 0),
                vec!["new".to_owned()]
            );
        }
        // What was dropped was the two heavy keys', evenly.
        let listed = |holder: u16, from: u16| {
            (0..50)
                .filter(|n| table.address_of(key(holder), root(from + n)).is_some())
                .count()
        };
        assert_eq!(listed(1, 0) + listed(2, 100), 60);
        assert!(listed(1, 0).abs_diff(listed(2, 100)) <= 1);
        // The heaviest itself gets nothing more while the table is full.
        let heavy = if listed(1, 0) >= listed(2, 100) { 1 } else { 2 };
        assert!(!table.announce(key(heavy), "x", root(999), later(1)));
    }

    #[test]
    fn a_full_budget_forgets_the_oldest_count_and_refuses_nobody() {
        let mut budget: Budget<u32> = Budget::default();
        for device in 0..MAX_BUDGET_DEVICES as u32 {
            assert!(budget.take_report(device, later(u64::from(device) / 1024)));
        }
        assert_eq!(budget.len(), MAX_BUDGET_DEVICES);
        assert!(budget.take_report(u32::MAX, later(100)));
        assert_eq!(budget.len(), MAX_BUDGET_DEVICES);
    }

    #[test]
    fn a_report_has_one_encoding() {
        let report = Request::Report {
            root: root(1),
            holder: key(2),
        };
        let bytes = report.encode().unwrap();
        assert_eq!(Request::decode(&bytes), Ok(report));
        // A key of the wrong length is not a key.
        let short = Value::Array(vec![
            Value::Uint(3),
            Value::Bytes(root(1).as_bytes().to_vec()),
            Value::Bytes(vec![0; 31]),
        ])
        .encode();
        assert_eq!(Request::decode(&short), Err(HoldersError::Malformed));
    }

    #[test]
    fn a_check_counts_for_half_a_day() {
        let mut table = HolderTable::default();
        assert!(!table.checked_recently(key(1), root(1), T0));
        assert_eq!(table.address_of(key(1), root(1)), None);
        assert!(table.announce(key(1), "h1", root(1), T0));
        assert_eq!(table.address_of(key(1), root(1)), Some("h1"));
        assert!(table.checked_recently(key(1), root(1), later(RECHECK_AFTER_SECS - 1)));
        assert!(!table.checked_recently(key(1), root(1), later(RECHECK_AFTER_SECS)));
        // For that holder and that blob only.
        assert!(!table.checked_recently(key(2), root(1), T0));
        assert!(!table.checked_recently(key(1), root(2), T0));
    }

    #[test]
    fn a_device_has_a_budget_per_period() {
        let mut budget = Budget::default();
        for _ in 0..MAX_ANNOUNCED_PER_PERIOD {
            assert!(budget.take_announcement(key(1), T0));
        }
        assert!(!budget.take_announcement(key(1), T0));
        assert!(!budget.take_announcement(key(1), later(BUDGET_PERIOD_SECS - 1)));
        // Another device has its own; reports are counted apart.
        assert!(budget.take_announcement(key(2), T0));
        for _ in 0..MAX_REPORTS_PER_PERIOD {
            assert!(budget.take_report(key(1), T0));
        }
        assert!(!budget.take_report(key(1), T0));
        // A new period, a new budget.
        assert!(budget.take_announcement(key(1), later(BUDGET_PERIOD_SECS)));
        assert!(budget.take_report(key(1), later(BUDGET_PERIOD_SECS)));
        assert_eq!(budget.len(), 2);
    }

    proptest! {
        /// A budget never lets a device past its limits within a period,
        /// whatever the order of requests and however the clock moves.
        #[test]
        fn a_budget_holds(steps in proptest::collection::vec((0u16..3, any::<bool>(), 0u64..9_000), 0..400)) {
            let mut budget = Budget::default();
            let mut now = T0;
            // Per device: the periods' starts and what was granted in each.
            let mut granted: BTreeMap<(u16, bool), Vec<Timestamp>> = BTreeMap::new();
            for (device, report, wait) in steps {
                now = Timestamp(now.0 + wait);
                let ok = if report {
                    budget.take_report(key(device), now)
                } else {
                    budget.take_announcement(key(device), now)
                };
                if ok {
                    granted.entry((device, report)).or_default().push(now);
                }
            }
            for ((_, report), times) in granted {
                let limit = if report { MAX_REPORTS_PER_PERIOD } else { MAX_ANNOUNCED_PER_PERIOD } as usize;
                // No more than two periods' worth in any stretch shorter
                // than a period (periods start at a device's first request).
                for (i, start) in times.iter().enumerate() {
                    let within = times[i..].iter().filter(|t| t.0 - start.0 < BUDGET_PERIOD_SECS).count();
                    prop_assert!(within <= 2 * limit);
                }
            }
        }

        /// No input makes the decoders panic, and whatever decodes
        /// encodes back to the same bytes.
        #[test]
        fn decoding_is_total_and_canonical(bytes in proptest::collection::vec(any::<u8>(), 0..300)) {
            if let Ok(request) = Request::decode(&bytes) {
                prop_assert_eq!(request.encode(), Some(bytes.clone()));
            }
            if let Ok(holders) = decode_holders(&bytes) {
                prop_assert_eq!(encode_holders(&holders), bytes.clone());
            }
            if let Ok(count) = decode_count(&bytes) {
                prop_assert_eq!(encode_count(count), bytes);
            }
        }

        /// Whatever is done to a table, its counts agree with its
        /// contents, the limits hold, and a lookup names only holders
        /// whose announcement still counts, never the asker, never one
        /// twice.
        #[test]
        fn the_table_stays_consistent(
            steps in proptest::collection::vec((0u8..5, 0u16..6, 0u16..4, 0u64..40_000), 0..200),
            max_entries in 1usize..12,
        ) {
            let mut table = HolderTable::new(max_entries);
            let mut now = T0;
            // What a correct table may still list: (holder, blob) -> when.
            let mut model: BTreeMap<(u16, u16), Timestamp> = BTreeMap::new();
            for (action, holder, blob, wait) in steps {
                now = Timestamp(now.0 + wait);
                match action {
                    0 | 1 => {
                        if table.announce(key(holder), &format!("h{holder}"), root(blob), now) {
                            model.insert((holder, blob), now);
                        }
                    }
                    2 => {
                        table.withdraw(key(holder), root(blob));
                        model.remove(&(holder, blob));
                    }
                    3 => table.expire(now),
                    _ => {
                        table.forget(root(blob));
                        model.retain(|(_, b), _| *b != blob);
                    }
                }
                prop_assert!(table.len() <= max_entries);
                let counted: usize = table.by_blob.values().map(Vec::len).sum();
                prop_assert_eq!(counted, table.len());
                prop_assert_eq!(table.blobs_of.values().map(BTreeSet::len).sum::<usize>(), table.len());
                for blob in 0..4 {
                    let answer = table.lookup(root(blob), key(holder), 8, now, wait);
                    let mut seen = std::collections::BTreeSet::new();
                    for address in &answer {
                        let named: u16 = address[1..].parse().unwrap();
                        prop_assert!(named != holder);
                        prop_assert!(seen.insert(named));
                        let at = model.get(&(named, blob));
                        prop_assert!(at.is_some_and(|at| now.0 < at.0 + ANNOUNCEMENT_TTL_SECS));
                    }
                }
            }
        }
    }
}

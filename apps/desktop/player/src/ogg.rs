//! Reading Ogg pages and the packets in them (RFC 3533), from bytes
//! that arrive in pieces and may begin anywhere in a file.

/// The page continues a packet begun on the page before.
pub const CONTINUED: u8 = 1;
/// The last page of the stream.
pub const END_OF_STREAM: u8 = 4;
/// A page's granule position when no packet ends on it.
pub const NO_GRANULE: u64 = u64::MAX;

const HEADER: usize = 27;

/// One page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    /// [`CONTINUED`], [`END_OF_STREAM`] and the beginning-of-stream bit.
    pub flags: u8,
    /// For Opus: how many samples, at 48 kHz, the stream holds up to the
    /// end of the last packet that ends on this page.
    pub granule: u64,
    /// The lengths of the segments of the body.
    pub lacing: Vec<u8>,
    /// The segments, one after another.
    pub body: Vec<u8>,
}

/// What the bytes at hand begin with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Parsed {
    /// A whole page with a correct checksum, and how many bytes it took.
    Page(Page, usize),
    /// A page may begin here, but more bytes are needed to tell.
    NeedMore,
    /// No page begins here: drop this many bytes and look again.
    Skip(usize),
}

const fn crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut r = (i as u32) << 24;
        let mut bit = 0;
        while bit < 8 {
            r = if r & 0x8000_0000 != 0 {
                (r << 1) ^ 0x04c1_1db7
            } else {
                r << 1
            };
            bit += 1;
        }
        table[i] = r;
        i += 1;
    }
    table
}

static CRC: [u32; 256] = crc_table();

fn crc(parts: &[&[u8]]) -> u32 {
    let mut crc = 0u32;
    for part in parts {
        for byte in *part {
            crc = (crc << 8) ^ CRC[((crc >> 24) as u8 ^ byte) as usize];
        }
    }
    crc
}

/// Looks for a page at the start of `bytes`.
pub fn parse(bytes: &[u8]) -> Parsed {
    const MAGIC: &[u8] = b"OggS";
    if !bytes.starts_with(MAGIC) {
        // To the next place a page could begin, keeping a tail that may
        // be the start of the magic.
        let next = bytes
            .windows(MAGIC.len())
            .skip(1)
            .position(|window| window == MAGIC)
            .map(|at| at + 1);
        return match next {
            Some(at) => Parsed::Skip(at),
            None if bytes.len() < MAGIC.len() => {
                if MAGIC.starts_with(bytes) {
                    Parsed::NeedMore
                } else {
                    Parsed::Skip(1)
                }
            }
            None => {
                let keep = (1..MAGIC.len())
                    .rev()
                    .find(|n| bytes.ends_with(&MAGIC[..*n]))
                    .unwrap_or(0);
                Parsed::Skip(bytes.len() - keep)
            }
        };
    }
    if bytes.len() < HEADER {
        return Parsed::NeedMore;
    }
    if bytes[4] != 0 {
        return Parsed::Skip(1);
    }
    let segments = usize::from(bytes[26]);
    if bytes.len() < HEADER + segments {
        return Parsed::NeedMore;
    }
    let lacing = &bytes[HEADER..HEADER + segments];
    let body_len: usize = lacing.iter().map(|n| usize::from(*n)).sum();
    let total = HEADER + segments + body_len;
    if bytes.len() < total {
        return Parsed::NeedMore;
    }
    let stated = u32::from_le_bytes(bytes[22..26].try_into().expect("four bytes"));
    let actual = crc(&[&bytes[..22], &[0; 4], &bytes[26..total]]);
    if stated != actual {
        // The magic was by chance, or the page is damaged.
        return Parsed::Skip(1);
    }
    Parsed::Page(
        Page {
            flags: bytes[5],
            granule: u64::from_le_bytes(bytes[6..14].try_into().expect("eight bytes")),
            lacing: lacing.to_vec(),
            body: bytes[HEADER + segments..total].to_vec(),
        },
        total,
    )
}

/// Puts packets together from pages.
#[derive(Debug, Default)]
pub struct Packets {
    partial: Vec<u8>,
    /// Whether the start of the packet being put together was seen.
    whole: bool,
}

impl Packets {
    /// Nothing seen yet. A packet that the first page continues is
    /// dropped, as after a seek into the middle of a file.
    pub fn new() -> Self {
        Self::default()
    }

    /// The packets that end on `page`, in order.
    pub fn push(&mut self, page: &Page) -> Vec<Vec<u8>> {
        if page.flags & CONTINUED == 0 {
            // Whatever was begun was never finished.
            self.partial.clear();
            self.whole = true;
        }
        let mut done = Vec::new();
        let mut at = 0;
        for length in &page.lacing {
            let length = usize::from(*length);
            self.partial.extend_from_slice(&page.body[at..at + length]);
            at += length;
            if length < 255 {
                let packet = std::mem::take(&mut self.partial);
                if self.whole {
                    done.push(packet);
                }
                self.whole = true;
            }
        }
        done
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A page as an encoder writes it.
    pub(crate) fn page(
        flags: u8,
        granule: u64,
        sequence: u32,
        packets: &[&[u8]],
        open: bool,
    ) -> Vec<u8> {
        let mut lacing = Vec::new();
        let mut body = Vec::new();
        for (index, packet) in packets.iter().enumerate() {
            let last = index + 1 == packets.len();
            let mut left = packet.len();
            while left >= 255 {
                lacing.push(255);
                left -= 255;
            }
            if !(last && open) {
                lacing.push(left as u8);
            }
            body.extend_from_slice(packet);
        }
        let mut bytes = b"OggS\0".to_vec();
        bytes.push(flags);
        bytes.extend_from_slice(&granule.to_le_bytes());
        bytes.extend_from_slice(&7u32.to_le_bytes());
        bytes.extend_from_slice(&sequence.to_le_bytes());
        bytes.extend_from_slice(&[0; 4]);
        bytes.push(lacing.len() as u8);
        bytes.extend_from_slice(&lacing);
        bytes.extend_from_slice(&body);
        let sum = crc(&[&bytes]);
        bytes[22..26].copy_from_slice(&sum.to_le_bytes());
        bytes
    }

    #[test]
    fn pages_are_found_checked_and_resynchronised() {
        let first = page(2, 0, 0, &[b"head"], false);
        let second = page(0, 960, 1, &[b"one", b"two"], false);
        let mut bytes = first.clone();
        bytes.extend_from_slice(&second);

        let Parsed::Page(read, used) = parse(&bytes) else {
            panic!()
        };
        assert_eq!((used, read.flags, read.granule), (first.len(), 2, 0));
        assert_eq!(read.body, b"head");
        // Every prefix of a page asks for more, never guesses.
        for cut in 0..first.len() {
            assert_eq!(parse(&first[..cut]), Parsed::NeedMore, "{cut}");
        }
        // From the middle of a page: skipped to the next one.
        let mut rest = &bytes[3..];
        let found = loop {
            match parse(rest) {
                Parsed::Skip(n) => rest = &rest[n..],
                Parsed::Page(page, _) => break page,
                Parsed::NeedMore => panic!(),
            }
        };
        assert_eq!(found.granule, 960);
        // A damaged page is not a page; the one after it still is.
        let mut damaged = bytes.clone();
        damaged[first.len() - 1] ^= 1;
        assert_eq!(parse(&damaged), Parsed::Skip(1));
        // Garbage that ends in the start of the magic keeps that tail.
        assert_eq!(parse(b"xxxxxOg"), Parsed::Skip(5));
        assert_eq!(parse(b"xxxxxxx"), Parsed::Skip(7));
    }

    #[test]
    fn packets_span_pages_and_a_headless_one_is_dropped() {
        let long = vec![9u8; 600];
        let a = page(0, NO_GRANULE, 0, &[b"x", &long[..510]], true);
        let b = page(CONTINUED, 1920, 1, &[&long[510..], b"y"], false);
        let read = |bytes: &[u8]| match parse(bytes) {
            Parsed::Page(page, _) => page,
            other => panic!("{other:?}"),
        };
        let mut packets = Packets::new();
        assert_eq!(packets.push(&read(&a)), vec![b"x".to_vec()]);
        assert_eq!(packets.push(&read(&b)), vec![long.clone(), b"y".to_vec()]);
        // Starting at the second page: the tail of the long packet has no
        // head, so only what begins on this page counts.
        let mut packets = Packets::new();
        assert_eq!(packets.push(&read(&b)), vec![b"y".to_vec()]);
        // A packet of exactly 255 bytes ends with an empty segment.
        let exact = vec![1u8; 255];
        let c = page(0, 0, 2, &[&exact], false);
        assert_eq!(read(&c).lacing, vec![255, 0]);
        assert_eq!(Packets::new().push(&read(&c)), vec![exact]);
    }
}

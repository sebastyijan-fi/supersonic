//! Links: how a person hands music to another person, and to the app.
//! Specified in `docs/spec/links.md`.
//!
//! A link is an ordinary `https` URL on an artist's origin. It names the
//! origin's network key, so the app can reach the origin without asking
//! the web server anything, and a browser can later open the same
//! address as a page.

use std::fmt;
use std::str::FromStr;

use crate::types::{ArtistId, PublicKey, ReleaseId};

/// The UDP port an origin listens on unless the link says otherwise.
pub const DEFAULT_UDP_PORT: u16 = 47800;

/// The longest link that is read.
pub const MAX_LINK_BYTES: usize = 2048;

/// An origin, as a link names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OriginLink {
    /// A DNS name, an IPv4 address, or an IPv6 address in brackets, in
    /// lower case.
    pub host: String,
    /// The HTTPS port, if the link gives one.
    pub https_port: Option<u16>,
    /// The origin's network key.
    pub key: PublicKey,
    /// The UDP port the origin's node listens on.
    pub udp_port: u16,
}

/// A link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    /// An origin: everything it lists.
    Origin(OriginLink),
    /// One release, at an origin that hosts it.
    Release {
        /// Where.
        origin: OriginLink,
        /// Whose.
        artist: ArtistId,
        /// Which.
        release: ReleaseId,
    },
}

/// Why a text is not a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LinkError {
    /// Longer than [`MAX_LINK_BYTES`].
    #[error("the link is too long")]
    TooLong,
    /// Not `https://`.
    #[error("a link begins with https://")]
    NotHttps,
    /// The host is missing or has characters a host cannot have.
    #[error("the link's host is not valid")]
    BadHost,
    /// A port that is not a number from 1 to 65535.
    #[error("the link's port is not valid")]
    BadPort,
    /// The path is not `/s/<key>` or `/s/<key>/<artist>/<release>`.
    #[error("this is not a Supersonic link")]
    NotALink,
}

impl Link {
    /// The origin the link points at.
    pub fn origin(&self) -> &OriginLink {
        match self {
            Link::Origin(origin) | Link::Release { origin, .. } => origin,
        }
    }
}

/// An invite to a server, as a link: the server's link, with the
/// invite's token after `#invite=` as 64 hexadecimal digits. The token
/// is in the fragment so that a browser handed the link does not send
/// it to anybody.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InviteLink {
    /// The server.
    pub origin: OriginLink,
    /// The invite's secret.
    pub token: [u8; 32],
}

impl FromStr for InviteLink {
    type Err = LinkError;

    fn from_str(text: &str) -> Result<Self, LinkError> {
        let text = text.trim();
        let (_, fragment) = text.split_once('#').ok_or(LinkError::NotALink)?;
        let hex = fragment
            .strip_prefix("invite=")
            .ok_or(LinkError::NotALink)?;
        // A hash is 32 bytes as 64 digits, and reads the same way.
        let token = *hex
            .parse::<crate::types::Blake3Hash>()
            .map_err(|_| LinkError::NotALink)?
            .as_bytes();
        match text.parse()? {
            Link::Origin(origin) => Ok(Self { origin, token }),
            Link::Release { .. } => Err(LinkError::NotALink),
        }
    }
}

impl fmt::Display for InviteLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let token = crate::types::Blake3Hash::from_bytes(self.token);
        write!(f, "{}#invite={token}", Link::Origin(self.origin.clone()))
    }
}

fn port(text: &str) -> Result<u16, LinkError> {
    // Digits only: `u16::from_str` would take a sign.
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err(LinkError::BadPort);
    }
    match text.parse::<u16>() {
        Ok(port) if port != 0 => Ok(port),
        _ => Err(LinkError::BadPort),
    }
}

fn host(text: &str) -> Result<String, LinkError> {
    let valid = if let Some(inner) = text.strip_prefix('[') {
        // An IPv6 address: only its shape is checked here.
        inner.strip_suffix(']').is_some_and(|address| {
            address.len() >= 2
                && address.len() <= 45
                && address.contains(':')
                && address
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() || b == b':' || b == b'.')
        })
    } else {
        !text.is_empty()
            && text.len() <= 253
            && text.split('.').all(|label| {
                !label.is_empty()
                    && label.len() <= 63
                    && !label.starts_with('-')
                    && !label.ends_with('-')
                    && label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
    };
    if valid {
        Ok(text.to_ascii_lowercase())
    } else {
        Err(LinkError::BadHost)
    }
}

impl FromStr for Link {
    type Err = LinkError;

    fn from_str(text: &str) -> Result<Self, LinkError> {
        let text = text.trim();
        if text.len() > MAX_LINK_BYTES {
            return Err(LinkError::TooLong);
        }
        // The scheme, in any case, as browsers take it.
        let rest = match text.get(..8) {
            Some(scheme) if scheme.eq_ignore_ascii_case("https://") => &text[8..],
            _ => return Err(LinkError::NotHttps),
        };
        // A fragment says nothing to anyone but a page.
        let rest = rest.split('#').next().unwrap_or_default();
        let (rest, query) = match rest.split_once('?') {
            Some((rest, query)) => (rest, query),
            None => (rest, ""),
        };
        let (authority, path) = match rest.find('/') {
            Some(at) => (&rest[..at], &rest[at..]),
            None => (rest, ""),
        };
        // No user name or password: a link that carries one is a trick.
        if authority.contains('@') {
            return Err(LinkError::BadHost);
        }
        let (host_text, https_port) = match authority.rfind(':') {
            Some(at) if !authority[at..].contains(']') => {
                (&authority[..at], Some(port(&authority[at + 1..])?))
            }
            _ => (authority, None),
        };
        let host = host(host_text)?;

        let mut udp_port = DEFAULT_UDP_PORT;
        for pair in query.split('&') {
            // The first `udp` counts; what else is there is not ours.
            if let Some(value) = pair.strip_prefix("udp=") {
                udp_port = port(value)?;
                break;
            }
        }

        let path = path.strip_suffix('/').unwrap_or(path);
        let mut parts = path.split('/');
        if parts.next() != Some("") || parts.next() != Some("s") {
            return Err(LinkError::NotALink);
        }
        let key: PublicKey = parts
            .next()
            .and_then(|part| part.parse().ok())
            .ok_or(LinkError::NotALink)?;
        let origin = OriginLink {
            host,
            https_port,
            key,
            udp_port,
        };
        let link = match (parts.next(), parts.next()) {
            (None, _) => Link::Origin(origin),
            (Some(artist), Some(release)) => Link::Release {
                origin,
                artist: artist.parse().map_err(|_| LinkError::NotALink)?,
                release: release.parse().map_err(|_| LinkError::NotALink)?,
            },
            (Some(_), None) => return Err(LinkError::NotALink),
        };
        if parts.next().is_some() {
            return Err(LinkError::NotALink);
        }
        Ok(link)
    }
}

impl fmt::Display for Link {
    /// The canonical form: lower case, no trailing slash, the UDP port
    /// only if it is not the default.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let origin = self.origin();
        write!(f, "https://{}", origin.host)?;
        if let Some(port) = origin.https_port {
            write!(f, ":{port}")?;
        }
        write!(f, "/s/{}", origin.key)?;
        if let Link::Release {
            artist, release, ..
        } = self
        {
            write!(f, "/{artist}/{release}")?;
        }
        if origin.udp_port != DEFAULT_UDP_PORT {
            write!(f, "?udp={}", origin.udp_port)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const KEY: &str = "91b9d7d897e2a9d3f97935c7ee2dca8df4d60e5ed81c284bea2dcbc32df0f814";
    const ARTIST: &str = "666345791cc46c7bd56eaf5973603d6718270158caa1f7caa9496b930a9c9ad6";
    const RELEASE: &str = "e88e11717fdc7801e30c2ebba790fe39";

    #[test]
    fn an_invite_is_a_servers_link_with_a_token_after_the_hash_sign() {
        let token = "ab".repeat(32);
        let text = format!("https://music.example/s/{KEY}?udp=5000#invite={token}");
        let invite: InviteLink = text.parse().unwrap();
        assert_eq!(invite.token, [0xab; 32]);
        assert_eq!(invite.origin.udp_port, 5000);
        assert_eq!(invite.to_string(), text);
        // Read as an ordinary link, it is the server's, without the token.
        let link: Link = text.parse().unwrap();
        assert_eq!(link, Link::Origin(invite.origin.clone()));
        assert!(!link.to_string().contains("invite"));
        for bad in [
            format!("https://music.example/s/{KEY}"),
            format!("https://music.example/s/{KEY}#invite="),
            format!("https://music.example/s/{KEY}#invite={}", "ab".repeat(31)),
            format!("https://music.example/s/{KEY}#token={token}"),
            format!("https://music.example/s/{KEY}/{ARTIST}/{RELEASE}#invite={token}"),
            format!("http://music.example/s/{KEY}#invite={token}"),
        ] {
            assert!(bad.parse::<InviteLink>().is_err(), "{bad}");
        }
    }

    #[test]
    fn the_two_kinds_of_link_are_read_and_written() {
        let text = format!("https://music.example/s/{KEY}");
        let link: Link = text.parse().unwrap();
        let Link::Origin(origin) = &link else {
            panic!("{link:?}")
        };
        assert_eq!(origin.host, "music.example");
        assert_eq!(origin.https_port, None);
        assert_eq!(origin.udp_port, DEFAULT_UDP_PORT);
        assert_eq!(origin.key.to_string(), KEY);
        assert_eq!(link.to_string(), text);

        let text = format!("https://music.example:8443/s/{KEY}/{ARTIST}/{RELEASE}?udp=5000");
        let link: Link = text.parse().unwrap();
        let Link::Release {
            origin,
            artist,
            release,
        } = &link
        else {
            panic!("{link:?}")
        };
        assert_eq!((origin.https_port, origin.udp_port), (Some(8443), 5000));
        assert_eq!(artist.to_string(), ARTIST);
        assert_eq!(release.to_string(), RELEASE);
        assert_eq!(link.to_string(), text);
    }

    #[test]
    fn what_a_person_pastes_is_read_and_tidied() {
        let canonical = format!("https://music.example/s/{KEY}");
        for pasted in [
            format!("  https://music.example/s/{KEY}/\n"),
            format!("HTTPS://Music.Example/s/{}", KEY.to_uppercase()),
            format!("https://music.example/s/{KEY}#listen"),
            format!("https://music.example/s/{KEY}?utm_source=x&udp=47800"),
            format!("https://music.example/s/{KEY}/?ref=a"),
        ] {
            let link: Link = pasted.parse().unwrap_or_else(|e| panic!("{pasted}: {e}"));
            assert_eq!(link.to_string(), canonical, "{pasted}");
        }
        // Addresses as hosts.
        for host in ["192.0.2.7", "[2001:db8::7]"] {
            let text = format!("https://{host}/s/{KEY}");
            assert_eq!(text.parse::<Link>().unwrap().to_string(), text);
            let text = format!("https://{host}:444/s/{KEY}?udp=9");
            assert_eq!(text.parse::<Link>().unwrap().to_string(), text);
        }
    }

    #[test]
    fn what_is_not_a_link_is_refused() {
        let cases = [
            (format!("http://music.example/s/{KEY}"), LinkError::NotHttps),
            (
                format!("supersonic://music.example/s/{KEY}"),
                LinkError::NotHttps,
            ),
            ("https://".to_owned(), LinkError::BadHost),
            (format!("https:///s/{KEY}"), LinkError::BadHost),
            (
                format!("https://user@music.example/s/{KEY}"),
                LinkError::BadHost,
            ),
            (
                format!("https://music.example@evil.example/s/{KEY}"),
                LinkError::BadHost,
            ),
            (
                format!("https://mu sic.example/s/{KEY}"),
                LinkError::BadHost,
            ),
            (
                format!("https://-music.example/s/{KEY}"),
                LinkError::BadHost,
            ),
            (
                format!("https://music..example/s/{KEY}"),
                LinkError::BadHost,
            ),
            (
                format!("https://music.example:0/s/{KEY}"),
                LinkError::BadPort,
            ),
            (
                format!("https://music.example:99999/s/{KEY}"),
                LinkError::BadPort,
            ),
            (
                format!("https://music.example:+80/s/{KEY}"),
                LinkError::BadPort,
            ),
            (
                format!("https://music.example/s/{KEY}?udp=0"),
                LinkError::BadPort,
            ),
            (
                format!("https://music.example/s/{KEY}?udp=x"),
                LinkError::BadPort,
            ),
            ("https://music.example".to_owned(), LinkError::NotALink),
            ("https://music.example/".to_owned(), LinkError::NotALink),
            (format!("https://music.example/{KEY}"), LinkError::NotALink),
            (
                format!("https://music.example/x/{KEY}"),
                LinkError::NotALink,
            ),
            (
                "https://music.example/s/abc".to_owned(),
                LinkError::NotALink,
            ),
            (
                format!("https://music.example/s/{KEY}/{ARTIST}"),
                LinkError::NotALink,
            ),
            (
                format!("https://music.example/s/{KEY}/{ARTIST}/xyz"),
                LinkError::NotALink,
            ),
            (
                format!("https://music.example/s/{KEY}/{ARTIST}/{RELEASE}/more"),
                LinkError::NotALink,
            ),
            (
                format!("https://music.example/s/{KEY}//"),
                LinkError::NotALink,
            ),
        ];
        for (text, expected) in cases {
            assert_eq!(text.parse::<Link>(), Err(expected), "{text}");
        }
        let long = format!(
            "https://music.example/s/{KEY}?{}",
            "a".repeat(MAX_LINK_BYTES)
        );
        assert_eq!(long.parse::<Link>(), Err(LinkError::TooLong));
    }

    proptest! {
        /// Whatever is pasted, reading it does not panic, and what is read
        /// writes and reads back as itself.
        #[test]
        fn reading_never_panics_and_the_canonical_form_is_stable(text in "\\PC{0,200}") {
            if let Ok(link) = text.parse::<Link>() {
                let written = link.to_string();
                prop_assert_eq!(written.parse::<Link>(), Ok(link));
            }
        }

        #[test]
        fn links_round_trip(
            key in any::<[u8; 32]>(),
            artist in any::<[u8; 32]>(),
            release in any::<[u8; 16]>(),
            host in "[a-z0-9]{1,12}(\\.[a-z0-9]{1,12}){0,3}",
            https_port in proptest::option::of(1u16..),
            udp_port in 1u16..,
            whole in any::<bool>(),
        ) {
            let origin = OriginLink { host, https_port, key: PublicKey::from_bytes(key), udp_port };
            let link = if whole {
                Link::Origin(origin)
            } else {
                Link::Release {
                    origin,
                    artist: ArtistId::from_bytes(artist),
                    release: ReleaseId::from_bytes(release),
                }
            };
            prop_assert_eq!(link.to_string().parse::<Link>(), Ok(link));
        }
    }
}

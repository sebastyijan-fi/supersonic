//! The artist's side of the real node: an identity made here, with
//! twelve words to write down; joining a server by invite.
//!
//! Nothing here sends a key or a word anywhere. The signing key is kept
//! by the node (`artist-keys/`, owner-readable). The recovery words are
//! kept in `recovery-pending` (owner-readable) only until the person
//! has shown they wrote them down, and are then deleted: after that
//! they exist on paper and nowhere else.

use std::path::PathBuf;

use supersonic_core::identity::Genesis;
use supersonic_core::keys::SecretKey;
use supersonic_core::link::{InviteLink, Link, OriginLink};
use supersonic_core::recovery_words::RecoveryWords;
use supersonic_core::types::{ArtistId, Blake3Hash};
use zeroize::Zeroizing;

use super::{addr_of, locked, now, operator_error, shown_gig, shown_link, RealNode};
use crate::contract::*;

/// How many of the twelve words are asked back.
const CHECKED: usize = 3;

/// What is known of the artist's own server, from the last time it was
/// asked.
#[derive(Clone, Default)]
pub(super) struct OriginSeen {
    pub(super) online: bool,
    pub(super) last_seen: Option<u64>,
    pub(super) releases: u32,
}

fn busy(what: impl Into<String>) -> NodeError {
    NodeError::Busy { what: what.into() }
}

fn write_private(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Which words are asked back: three places, the same each time for the
/// same words, so that looking again does not change the question.
fn check_positions(entropy: &[u8; 16]) -> Vec<u32> {
    let hash = Blake3Hash::of(entropy);
    let mut places: Vec<u32> = Vec::new();
    for byte in hash.as_bytes() {
        let place = u32::from(byte % 12) + 1;
        if !places.contains(&place) {
            places.push(place);
        }
        if places.len() == CHECKED {
            break;
        }
    }
    // 32 bytes that fall on fewer than three places: not in this world,
    // and still an answer.
    for place in 1..=12 {
        if places.len() < CHECKED && !places.contains(&place) {
            places.push(place);
        }
    }
    places.sort_unstable();
    places
}

impl RealNode {
    fn pending_file(&self) -> PathBuf {
        self.common.data_dir.join("recovery-pending")
    }

    /// The words not yet shown to be written down.
    fn pending(&self) -> Option<Zeroizing<[u8; 16]>> {
        let bytes = Zeroizing::new(std::fs::read(self.pending_file()).ok()?);
        let entropy: [u8; 16] = bytes.as_slice().try_into().ok()?;
        Some(Zeroizing::new(entropy))
    }

    /// The artist this app is: the one whose signing key it holds. The
    /// first by id if there are several (the app makes only one).
    pub(super) fn own_artist(&self) -> Option<ArtistId> {
        self.common.own_artist()
    }

    /// What the artist says of themselves, from their latest profile.
    pub(super) fn page(&self) -> Result<ArtistPage, NodeError> {
        let artist = self.own_artist().ok_or(NodeError::NoIdentity)?;
        let record = self
            .common
            .peer
            .artist(&artist)
            .ok_or(NodeError::NoIdentity)?;
        Ok(record
            .head()
            .map(|head| ArtistPage {
                about: head.profile().about.clone(),
                links: head.profile().links.iter().map(shown_link).collect(),
                gigs: head.profile().gigs.iter().map(shown_gig).collect(),
            })
            .unwrap_or_default())
    }

    /// Signs a profile that says `page`, and sends it to the artist's
    /// servers. A server that is away gets it when the app next reaches
    /// it.
    pub(super) fn set_page(&mut self, page: ArtistPage) -> Result<ArtistPage, NodeError> {
        use supersonic_core::identity::{Gig as SignedGig, LinkKind as Signed, ProfileLink};
        let artist = self.own_artist().ok_or(NodeError::NoIdentity)?;
        let page = tidy_page(page);
        let problems = check_page(&page);
        if !problems.is_empty() {
            return Err(NodeError::Invalid { problems });
        }
        let links = page
            .links
            .iter()
            .map(|link| ProfileLink {
                label: link.label.clone(),
                url: link.url.clone(),
                kind: match link.kind {
                    LinkKind::Support => Signed::Support,
                    LinkKind::Social => Signed::Social,
                    LinkKind::Other => Signed::Other,
                },
            })
            .collect();
        let gigs = page
            .gigs
            .iter()
            .map(|gig| SignedGig {
                date: gig.date.clone(),
                venue: gig.venue.clone(),
                city: gig.city.clone(),
                url: gig.url.clone(),
            })
            .collect();
        self.wait(async {
            self.common
                .peer
                .set_presentation(artist, page.about.clone(), links, gigs)
                .await
                .map_err(|error| busy(format!("the page could not be signed: {error}")))
        })?;
        self.page()
    }
}

impl super::Common {
    pub(super) fn own_artist(&self) -> Option<ArtistId> {
        let keys = self.peer.artist_keys().ok()?;
        let mut own: Vec<ArtistId> = self
            .peer
            .artists()
            .into_iter()
            .filter(|artist| keys.iter().any(|key| key.public() == artist.signing_key()))
            .map(|artist| artist.artist_id())
            .collect();
        own.sort();
        own.into_iter().next()
    }
}

impl RealNode {
    pub(super) fn identity_status(&self) -> IdentityStatus {
        let Some(artist) = self.own_artist() else {
            return IdentityStatus {
                exists: false,
                artist_id: None,
                name: None,
                backup_confirmed: false,
            };
        };
        IdentityStatus {
            exists: true,
            artist_id: Some(artist.to_string()),
            name: Some(self.artist_name(&artist)),
            backup_confirmed: !self.pending_file().exists(),
        }
    }

    pub(super) fn make_identity(&mut self, name: &str) -> Result<IdentityStatus, NodeError> {
        if self.own_artist().is_some() {
            return Err(NodeError::IdentityExists);
        }
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
            return Err(NodeError::Invalid {
                problems: vec![Problem {
                    field: "name".to_owned(),
                    message: "An artist name has 1 to 80 characters.".to_owned(),
                    severity: Severity::Error,
                }],
            });
        }
        let signing_seed = Zeroizing::new(supersonic_node::random_seed());
        let mut entropy = Zeroizing::new([0u8; 16]);
        entropy.copy_from_slice(&Zeroizing::new(supersonic_node::random_seed())[..16]);
        let words = RecoveryWords::from_entropy(*entropy);
        let signing = SecretKey::from_seed(*signing_seed);
        let recovery = SecretKey::from_seed(*words.seed());
        let mut nonce = [0u8; 16];
        nonce.copy_from_slice(&supersonic_node::random_seed()[..16]);
        let genesis = Genesis {
            signing_key: signing.public(),
            recovery_key: recovery.public(),
            created_at: self.common.peer.now(),
            nonce,
        }
        .sign(&signing, &recovery)
        .map_err(|error| busy(format!("the identity could not be signed: {error}")))?;
        // The words are on disk before the identity exists: an identity
        // whose words were never seen could never be taken back. A file
        // left by a try that failed is of no identity, and goes.
        std::fs::remove_file(self.pending_file()).ok();
        write_private(&self.pending_file(), entropy.as_slice())
            .map_err(|error| busy(format!("the backup words could not be kept: {error}")))?;
        let made = self.wait(async {
            let peer = &self.common.peer;
            peer.add_artist_key(*signing_seed)
                .map_err(|error| busy(format!("the signing key could not be kept: {error}")))?;
            let artist = peer
                .add_artist(genesis)
                .await
                .map_err(|error| busy(format!("the identity was not taken: {error}")))?;
            peer.set_name(artist, name)
                .await
                .map_err(|error| busy(format!("the name was not accepted: {error}")))
        });
        if let Err(error) = made {
            if self.own_artist().is_none() {
                std::fs::remove_file(self.pending_file()).ok();
            }
            return Err(error);
        }
        self.events.push(NodeEvent::LibraryChanged);
        Ok(self.identity_status())
    }

    pub(super) fn backup(&self) -> Result<RecoveryBackup, NodeError> {
        let artist = self.own_artist().ok_or(NodeError::NoIdentity)?;
        let entropy = self
            .pending()
            .ok_or_else(|| busy("the backup words were written down and are not shown again"))?;
        let words = RecoveryWords::from_entropy(*entropy);
        let text = words.words();
        let created_at = self
            .common
            .peer
            .artist(&artist)
            .map_or(0, |record| record.genesis().genesis().created_at.0);
        Ok(RecoveryBackup {
            artist_id: artist.to_string(),
            name: self.artist_name(&artist),
            created_at,
            words: text.split(' ').map(str::to_owned).collect(),
            // The words themselves: what any reader of the code can
            // type in. No format of our own to go stale.
            qr_payload: text.to_string(),
            check_positions: check_positions(&entropy),
        })
    }

    pub(super) fn confirm_backup(&mut self, given: &[String]) -> Result<IdentityStatus, NodeError> {
        if self.own_artist().is_none() {
            return Err(NodeError::NoIdentity);
        }
        let Some(entropy) = self.pending() else {
            // Confirmed before: nothing to do, and nothing to check against.
            return Ok(self.identity_status());
        };
        let words = RecoveryWords::from_entropy(*entropy);
        let text = words.words();
        let all: Vec<&str> = text.split(' ').collect();
        let asked = check_positions(&entropy);
        let right = given.len() == asked.len()
            && given
                .iter()
                .zip(&asked)
                .all(|(word, place)| word.trim().eq_ignore_ascii_case(all[*place as usize - 1]));
        if !right {
            return Err(NodeError::BackupCheckFailed);
        }
        // From here the words are on paper and nowhere else.
        std::fs::remove_file(self.pending_file())
            .map_err(|error| busy(format!("the kept copy could not be deleted: {error}")))?;
        Ok(self.identity_status())
    }

    /// The servers the artist joined, as links (never with a token).
    pub(super) fn joined(&self) -> Vec<OriginLink> {
        std::fs::read_to_string(self.common.data_dir.join("joined"))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| match line.trim().parse::<Link>() {
                Ok(Link::Origin(link)) => Some(link),
                _ => None,
            })
            .collect()
    }

    pub(super) fn join(&mut self, invite: &str) -> Result<OriginStatus, NodeError> {
        let artist = self.own_artist().ok_or(NodeError::NoIdentity)?;
        if self.pending_file().exists() {
            return Err(NodeError::BackupRequired);
        }
        let invite: InviteLink =
            invite
                .parse()
                .map_err(
                    |error: supersonic_core::link::LinkError| NodeError::NotALink {
                        message: match error {
                            supersonic_core::link::LinkError::NotALink => {
                                "this is not an invite link".to_owned()
                            }
                            other => other.to_string(),
                        },
                    },
                )?;
        let addr = addr_of(&invite.origin)?;
        self.wait(async {
            let peer = &self.common.peer;
            peer.redeem_invite(&addr, &invite.token, artist)
                .await
                .map_err(operator_error)?;
            // Listeners find the server through the artist's profile.
            let mut origins = peer
                .artist(&artist)
                .and_then(|record| record.head().map(|head| head.profile().origins.clone()))
                .unwrap_or_default();
            let listed = origins.iter().any(|text| {
                text.parse::<supersonic_net::PeerAddr>()
                    .is_ok_and(|known| known.id() == addr.id())
            });
            if !listed && origins.len() < 8 {
                origins.push(addr.to_string());
                peer.set_origins(artist, origins)
                    .await
                    .map_err(|error| busy(format!("the profile could not be signed: {error}")))?;
            }
            peer.sync_origins(artist).await.ok();
            Ok(())
        })?;
        let mut links = self.joined();
        links.retain(|known| known.key != invite.origin.key);
        links.push(invite.origin.clone());
        let text: String = links
            .iter()
            .map(|link| format!("{}\n", Link::Origin(link.clone())))
            .collect();
        std::fs::write(self.common.data_dir.join("joined"), text)
            .map_err(|error| busy(format!("the server could not be written down: {error}")))?;
        // The artist's own server is one they follow: what they publish
        // shows where everything else does. It lists nothing yet, which
        // is no reason not to.
        let link = Link::Origin(invite.origin).to_string();
        if self.add_server(&link).is_err() {
            self.remember_server(&link);
        }
        self.wait(async {
            self.common.check_origin(artist).await;
            Ok(())
        })?;
        Ok(self.origin())
    }

    pub(super) fn origin(&self) -> OriginStatus {
        let joined = self.joined();
        let Some(first) = joined.first() else {
            return OriginStatus {
                paired: false,
                name: None,
                online: false,
                last_seen: None,
                releases_served: 0,
                traffic_bytes_this_month: 0,
            };
        };
        let known = locked(&self.common.known);
        let name = known
            .servers
            .get(&first.key.to_string())
            .and_then(|server| server.catalogue.profile.as_ref())
            .map_or_else(|| first.host.clone(), |profile| profile.name.clone());
        OriginStatus {
            paired: true,
            name: Some(name),
            online: known.own_origin.online,
            last_seen: known.own_origin.last_seen,
            releases_served: known.own_origin.releases,
            // Servers do not count traffic yet.
            traffic_bytes_this_month: 0,
        }
    }
}

impl super::Common {
    /// Asks the artist's servers how they are, and notes the answer.
    pub(super) async fn check_origin(&self, artist: ArtistId) {
        let answers = self.peer.origin_health(&artist).await;
        if answers.is_empty() {
            return;
        }
        let best = answers
            .iter()
            .filter_map(|(_, health)| health.as_ref())
            .next();
        let mut known = locked(&self.known);
        let before = known.own_origin.online;
        match best {
            Some(health) => {
                known.own_origin = OriginSeen {
                    online: true,
                    last_seen: Some(now()),
                    releases: health.complete.min(u64::from(u32::MAX)) as u32,
                };
            }
            None => known.own_origin.online = false,
        }
        if before != known.own_origin.online {
            self.origin_changed
                .store(true, std::sync::atomic::Ordering::Release);
        }
    }
}

//! Changing what an artist's profile says, from the node that holds the
//! key to sign with: a new signing key (rotation with the old signing key,
//! recovery with the recovery key) and the list of origins.
//!
//! The rules are core's (`supersonic_core::identity`, ADR 0017). What is
//! here is the order of doing things so that nothing is lost half-way: the
//! new key is on disk before any profile names it.

use supersonic_core::identity::{
    EndorsementList, Gig, KeyState, PreviousKey, Profile, ProfileLink,
};
use supersonic_core::keys::SecretKey;
use supersonic_core::types::{ArtistId, Blake3Hash, PublicKey, ReleaseKey};
use supersonic_net::BlobTransport;

use crate::{storage, Node, NodeError};

/// Something signed in an artist's name that this node holds, which the
/// artist may stand by when the signing key changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endorsable {
    /// Its hash: what an endorsement list names.
    pub hash: Blake3Hash,
    /// The release it is a manifest or a revocation of.
    pub release: ReleaseKey,
    /// What it is.
    pub kind: EndorsableKind,
    /// The key that signed it.
    pub signer: PublicKey,
}

/// What an [`Endorsable`] is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EndorsableKind {
    /// A manifest.
    Manifest {
        /// The release's title.
        title: String,
        /// The manifest's version.
        version: u64,
    },
    /// A revocation.
    Revocation,
}

impl<T: BlobTransport> Node<T> {
    /// Everything this node holds that is signed in the artist's name:
    /// what an endorsement list made here can name.
    pub fn endorsable(&self, artist: &ArtistId) -> Vec<Endorsable> {
        let (manifests, revocations) = self.state().signed_of(artist);
        let mut all: Vec<Endorsable> = manifests
            .iter()
            .map(|manifest| Endorsable {
                hash: manifest.hash(),
                release: manifest.key(),
                kind: EndorsableKind::Manifest {
                    title: manifest.manifest().title.clone(),
                    version: manifest.manifest().version,
                },
                signer: manifest.signer(),
            })
            .collect();
        all.extend(revocations.iter().map(|revocation| Endorsable {
            hash: revocation.hash(),
            release: revocation.key(),
            kind: EndorsableKind::Revocation,
            signer: revocation.signer(),
        }));
        all.sort_by_key(|item| *item.hash.as_bytes());
        all
    }

    /// The hashes the artist's current endorsement list names. Empty if
    /// the profile names none; an error if it names one this node does
    /// not hold, since a new list made without it would drop what it
    /// endorsed.
    pub fn endorsed(&self, artist: &ArtistId) -> Result<Vec<Blake3Hash>, NodeError> {
        let record = self
            .artist(artist)
            .ok_or(NodeError::UnknownArtist(*artist))?;
        match (record.endorsed(), record.endorsements()) {
            (None, _) => Ok(Vec::new()),
            (Some(_), Some(list)) => Ok(list
                .as_bytes()
                .as_chunks::<32>()
                .0
                .iter()
                .map(|hash| Blake3Hash::from_bytes(*hash))
                .collect()),
            (Some(_), None) => Err(NodeError::NeedsEndorsements),
        }
    }

    /// Gives the artist a new signing key, made here, and returns its
    /// public half.
    ///
    /// `signer` is the key that signs the new profile: the current
    /// signing key (a rotation) or the recovery key (a recovery, when the
    /// signing key is lost or stolen). The key being replaced is recorded
    /// as `old_key`: retired, or compromised. `endorse` is the whole of
    /// the new endorsement list: after this, a manifest signed by any
    /// earlier key counts only if it is named there, and so does a
    /// revocation signed by a key marked compromised.
    ///
    /// `name` replaces the artist's name; it is needed only when the
    /// artist has no profile yet, since every profile has a name.
    ///
    /// The new key is stored before the profile that names it is signed.
    /// The paired origins are told, as far as they can be reached.
    pub async fn change_signing_key(
        &self,
        artist: ArtistId,
        signer: &SecretKey,
        old_key: KeyState,
        endorse: &[Blake3Hash],
        name: Option<&str>,
    ) -> Result<PublicKey, NodeError> {
        let record = self
            .artist(&artist)
            .ok_or(NodeError::UnknownArtist(artist))?;
        let old = record.signing_key();
        if signer.public() != old && signer.public() != record.recovery_key() {
            return Err(NodeError::NotAuthorized);
        }
        let seed = zeroize::Zeroizing::new(storage::random_seed());
        let new = SecretKey::from_seed(*seed).public();
        let list = EndorsementList::build(endorse.iter().copied())?;

        let mut profile: Profile = record.next_profile(self.now());
        profile.signing_key = new;
        if let Some(name) = name {
            name.clone_into(&mut profile.name);
        }
        profile.previous_keys.retain(|previous| previous.key != old);
        profile.previous_keys.push(PreviousKey {
            key: old,
            state: old_key,
        });
        profile
            .previous_keys
            .sort_by_key(|previous| *previous.key.as_bytes());
        profile.endorsed = Some(list.named());
        let signed = profile.sign(signer)?;
        let mut next = record.clone();
        let mut chain = record.chain().to_vec();
        chain.push(signed);
        next.offer(&chain)?;

        self.add_artist_key(*seed)?;
        self.adopt_artist(&next).await?;
        self.set_endorsements(artist, list).await?;
        self.sync_origins(artist).await.ok();
        Ok(new)
    }

    /// Replaces the list of origins in the artist's profile, signing with
    /// the artist's signing key held here. The paired origins are told.
    pub async fn set_origins(
        &self,
        artist: ArtistId,
        origins: Vec<String>,
    ) -> Result<(), NodeError> {
        self.edit_profile(artist, |profile| profile.origins = origins)
            .await
    }

    /// Replaces what the artist says of themselves: the text, the links
    /// and the gigs, signing with the artist's signing key held here.
    /// The photo is left as it is.
    pub async fn set_presentation(
        &self,
        artist: ArtistId,
        about: String,
        links: Vec<ProfileLink>,
        gigs: Vec<Gig>,
    ) -> Result<(), NodeError> {
        self.edit_profile(artist, |profile| {
            profile.about = about;
            profile.links = links;
            profile.gigs = gigs;
        })
        .await
    }

    /// Sets what the artist is called, signing with the artist's signing
    /// key held here. An artist's first profile is made this way: no
    /// other profile can be signed before the artist has a name.
    pub async fn set_name(&self, artist: ArtistId, name: &str) -> Result<(), NodeError> {
        self.edit_profile(artist, |profile| profile.name = name.to_owned())
            .await
    }

    /// Signs the artist's next profile, changed by `edit`, with the
    /// signing key held here, and takes it in. Nothing is signed if
    /// `edit` changes nothing.
    async fn edit_profile(
        &self,
        artist: ArtistId,
        edit: impl FnOnce(&mut Profile),
    ) -> Result<(), NodeError> {
        let record = self
            .artist(&artist)
            .ok_or(NodeError::UnknownArtist(artist))?;
        let signing_key = record.signing_key();
        let key = self
            .artist_keys()?
            .into_iter()
            .find(|key| key.public() == signing_key)
            .ok_or(NodeError::NoArtistKey(artist))?;
        let mut profile = record.next_profile(self.now());
        let before = profile.clone();
        edit(&mut profile);
        if profile == before {
            return Ok(());
        }
        let signed = profile.sign(&key)?;
        let mut next = record.clone();
        let mut chain = record.chain().to_vec();
        chain.push(signed);
        next.offer(&chain)?;
        self.adopt_artist(&next).await?;
        // The endorsement list is the same one; the new record has to be
        // handed it again.
        if let Some(list) = record.endorsements() {
            self.set_endorsements(artist, list.clone()).await?;
        }
        self.sync_origins(artist).await.ok();
        Ok(())
    }
}

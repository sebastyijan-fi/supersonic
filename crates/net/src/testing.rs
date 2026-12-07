//! Misbehaving peers for tests. Enabled by the `test-util` feature only.
//!
//! [`RawPeer`] speaks the real wire protocol by hand, with no store and no
//! serve gate, so that it can do what an honest node never would.

use std::collections::HashMap;
use std::sync::Arc;

use bao_tree::io::outboard::PreOrderMemOutboard;
use bao_tree::io::sync::encode_ranges;
use bao_tree::{BlockSize, ChunkRanges};
use iroh::endpoint::{presets, Connection};
use iroh::protocol::{AcceptError, ProtocolHandler, Router};
use iroh::{Endpoint, RelayMode};
use iroh_blobs::protocol::Request;
use iroh_blobs::Hash;
use supersonic_core::types::Blake3Hash;

use crate::PeerAddr;

/// What a [`RawPeer`] does wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Misbehaviour {
    /// Nothing: serves every blob it has to anyone, faithfully. (Still not
    /// an honest node: it has no serve gate.)
    None,
    /// Serves the blob with this root with one bit flipped at `offset`, and
    /// the genuine hash tree. Everything else is served faithfully.
    FlipBit {
        /// The blob to corrupt.
        root: Blake3Hash,
        /// Byte offset of the flipped bit.
        offset: usize,
    },
    /// Accepts connections and requests and then never answers.
    Stall,
}

#[derive(Debug, Clone)]
struct Handler {
    blobs: Arc<HashMap<Hash, Vec<u8>>>,
    misbehaviour: Misbehaviour,
}

impl ProtocolHandler for Handler {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        while let Ok((mut send, mut recv)) = connection.accept_bi().await {
            let Ok((Request::Get(request), _)) = Request::read_async(&mut recv).await else {
                continue;
            };
            if self.misbehaviour == Misbehaviour::Stall {
                // Keep the stream open and say nothing, for good.
                std::future::pending::<()>().await;
            }
            let Some(honest) = self.blobs.get(&request.hash) else {
                send.reset(0u32.into()).ok();
                continue;
            };
            let ranges = match request.ranges.as_single() {
                Some((0, ranges)) => ranges.clone(),
                _ => ChunkRanges::all(),
            };
            // The hash tree is always the honest one; only the data lies.
            let outboard = PreOrderMemOutboard::create(honest, BlockSize::from_chunk_log(4));
            let mut data = honest.clone();
            if let Misbehaviour::FlipBit { root, offset } = self.misbehaviour {
                if request.hash.as_bytes() == root.as_bytes() {
                    data[offset] ^= 0x01;
                }
            }
            let mut encoded = (honest.len() as u64).to_le_bytes().to_vec();
            if encode_ranges(&data[..], &outboard, &ranges, &mut encoded).is_err() {
                send.reset(0u32.into()).ok();
                continue;
            }
            send.write_all(&encoded).await.ok();
            send.finish().ok();
        }
        Ok(())
    }
}

/// A peer that serves the given blobs by hand, misbehaving as told.
pub struct RawPeer {
    router: Router,
}

impl RawPeer {
    /// Starts the peer on loopback.
    pub async fn start(blobs: Vec<Vec<u8>>, misbehaviour: Misbehaviour) -> Self {
        let blobs = blobs
            .into_iter()
            .map(|data| (Hash::new(&data), data))
            .collect();
        let endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .expect("binding a loopback endpoint");
        let handler = Handler {
            blobs: Arc::new(blobs),
            misbehaviour,
        };
        let router = Router::builder(endpoint)
            .accept(iroh_blobs::ALPN, handler)
            .spawn();
        Self { router }
    }

    /// The peer's address.
    pub fn addr(&self) -> PeerAddr {
        crate::iroh_backend::peer_addr(&self.router.endpoint().addr())
    }

    /// Stops the peer.
    pub async fn shutdown(self) {
        self.router.shutdown().await.ok();
    }
}

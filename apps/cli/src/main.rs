//! `supersonic` developer CLI.
//!
//! Exercises the whole path on real nodes: create an artist identity, ingest
//! masters into Opus renditions, sign and publish a release, seed it, fetch
//! it on another node with verified streaming, and write playable Ogg files.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use supersonic_core::extensions::Extensions;
use supersonic_core::identity::{Genesis, KeyState};
use supersonic_core::keys::SecretKey;
use supersonic_core::manifest::{Artwork, Credit, Manifest, ReleaseKind, Track};
use supersonic_core::pairing::PushState;
use supersonic_core::recovery_words::RecoveryWords;
use supersonic_core::release::Anomaly;
use supersonic_core::types::{ArtistId, Blake3Hash, ReleaseId, ReleaseKey, Timestamp, TrackId};
use supersonic_net::{PeerAddr, Reachability};
use supersonic_node::{
    EndorsableKind, FetchEvent, Node, NodeConfig, SourceOutcome, KEY_FILES_ARE_PRIVATE,
};

#[derive(Parser)]
#[command(name = "supersonic", version, about = "Supersonic developer tool")]
struct Cli {
    /// The node's data directory (identity, keys, manifests, blob store).
    #[arg(long, global = true, default_value = "./supersonic-data")]
    data_dir: PathBuf,
    /// Use the public iroh relay and address-lookup servers for NAT
    /// traversal. Off by default: the node then contacts no third party and
    /// is reachable on the local machine or network only.
    #[arg(long, global = true)]
    public_relays: bool,
    /// The UDP port to listen on. Default: any free port. A server sets
    /// one and opens it in its firewall.
    #[arg(long, global = true)]
    port: Option<u16>,
    /// An address (IP:port) to give out as this node's own, in place of
    /// the addresses found on its interfaces. May be repeated. For a
    /// server with a public address.
    #[arg(long = "public-address", global = true)]
    public_address: Vec<std::net::SocketAddr>,
    /// Days after which this node replaces its network identity with a
    /// new one, when it next starts. 0: never. A node that holds an
    /// artist's key keeps its identity whatever this says.
    #[arg(long, global = true, default_value_t = 7)]
    key_rotation_days: u64,
    #[command(subcommand)]
    command: Command,
}

#[derive(clap::Args)]
struct PublishArgs {
    /// Release title.
    #[arg(long)]
    title: String,
    /// Artwork image file.
    #[arg(long)]
    artwork: PathBuf,
    /// single, ep or album.
    #[arg(long, default_value = "single")]
    kind: String,
    /// Release date as Unix seconds. Defaults to now.
    #[arg(long)]
    release_at: Option<u64>,
    /// The artist to publish as, as printed by `keygen`. Required when
    /// the data directory holds the signing key of more than one artist.
    #[arg(long)]
    artist: Option<ArtistId>,
    /// Credit as "Name:role". May be repeated.
    #[arg(long = "credit")]
    credits: Vec<String>,
    /// The lossless masters, in track order. Track titles are taken from
    /// the file names.
    #[arg(required = true)]
    tracks: Vec<PathBuf>,
}

#[derive(Subcommand)]
enum Command {
    /// Create an artist identity: a signing key, stored in the data
    /// directory, and a recovery key, shown once and stored nowhere.
    Keygen {
        /// What the artist is called. It can be changed later with
        /// `rename`; it is a label, and the artist id is the identity.
        #[arg(long)]
        name: String,
    },
    /// Change what an artist is called.
    Rename {
        /// The new name.
        name: String,
        /// The artist. Required when the data directory holds the signing
        /// key of more than one artist.
        #[arg(long)]
        artist: Option<ArtistId>,
    },
    /// Encode one lossless file (WAV, FLAC) to Opus 64k and 128k and report
    /// its loudness. Needs ffmpeg with libopus.
    Ingest {
        /// The lossless master.
        input: PathBuf,
        /// Where to write the Ogg Opus files.
        #[arg(long, default_value = "./ingested")]
        out: PathBuf,
    },
    /// Ingest masters, build and sign the manifest, and store the release on
    /// this node, ready to seed. Needs ffmpeg with libopus.
    Publish(PublishArgs),
    /// Revoke a release for good. It is taken down everywhere it can be
    /// reached, its audio is deleted here, and it can never be published
    /// again under the same release id.
    Revoke {
        /// The release id, as printed by `publish` and `list`.
        release: ReleaseId,
        /// The artist whose release it is. Required when the data directory
        /// holds the signing key of more than one artist.
        #[arg(long)]
        artist: Option<ArtistId>,
    },
    /// List the releases held by this node.
    List,
    /// Serve this node's releases until interrupted.
    Seed {
        /// A peer to ask, on a schedule, whether the releases held here
        /// have been revoked (normally the artist's origin). May be
        /// repeated. A node that is not the origin of a release serves it
        /// only for a day after it last heard that it is not revoked.
        #[arg(long = "refresh-from")]
        refresh_from: Vec<PeerAddr>,
        /// Seconds between refreshes. Each wait is varied by up to a tenth.
        #[arg(long, default_value_t = supersonic_node::DEFAULT_REFRESH_INTERVAL_SECS)]
        refresh_every: u64,
        /// Make this node a mirror: a server that artists may list in
        /// their profiles. It keeps its key on the network for good, from
        /// now on, since profiles name it by that key. Needed once; the
        /// data directory remembers.
        #[arg(long)]
        mirror: bool,
    },
    /// Run this node as an artist's origin: a server that holds none of
    /// the artist's keys, takes releases from the artist's own machine
    /// once paired with it, and serves them from their release date on.
    /// Prints a one-time code to pair with.
    Origin {
        /// Show a pairing code even if an artist is already paired.
        #[arg(long)]
        pair: bool,
        /// What the server is called, in its catalogue. Also read from
        /// SUPERSONIC_SERVER_NAME.
        #[arg(long)]
        name: Option<String>,
        /// Where the operator receives notices about what is hosted: an
        /// email address or an https:// URL. PUBLIC: it is in the
        /// catalogue. Also read from SUPERSONIC_CONTACT.
        #[arg(long)]
        contact: Option<String>,
        /// A few words about the server, in its catalogue.
        #[arg(long)]
        description: Option<String>,
    },
    /// Give an artist a new signing key, signed for by the current one.
    /// Everything this node holds of the artist is endorsed, so that it
    /// keeps counting. Do this from time to time, and whenever the
    /// machine that held the key changes hands.
    Rotate {
        /// The artist. Required when the data directory holds the signing
        /// key of more than one artist.
        #[arg(long)]
        artist: Option<ArtistId>,
    },
    /// Take an artist's identity back with the recovery key, when the
    /// signing key is lost or stolen: a new signing key is made here.
    /// Without --yes it only shows what would be endorsed. With --yes it
    /// reads the twelve recovery words from standard input, on one line.
    Recover {
        /// The artist. Required when this node knows more than one.
        #[arg(long)]
        artist: Option<ArtistId>,
        /// The old signing key was stolen, not only lost: what it signed
        /// counts from now on only if it is endorsed here, revocations
        /// included.
        #[arg(long)]
        stolen: bool,
        /// A manifest or revocation, by hash, NOT to endorse: something
        /// the thief signed. May be repeated.
        #[arg(long = "except")]
        except: Vec<Blake3Hash>,
        /// Do it.
        #[arg(long)]
        yes: bool,
        /// The artist's name, if the artist has never had a profile (an
        /// identity made by an early version of this tool).
        #[arg(long)]
        name: Option<String>,
    },
    /// Ask the servers paired for an artist how they are doing.
    Server {
        /// The artist. Required when the data directory holds the signing
        /// key of more than one artist.
        #[arg(long)]
        artist: Option<ArtistId>,
        /// Print one JSON object per server, for a program to read.
        #[arg(long)]
        json: bool,
    },
    /// Pair this node, which holds an artist's signing key, with an
    /// origin: the address and the code are what `supersonic origin`
    /// printed on the server.
    Pair {
        /// The origin's address.
        origin: PeerAddr,
        /// The one-time code.
        code: String,
        /// The artist to pair for. Required when the data directory holds
        /// the signing key of more than one artist.
        #[arg(long)]
        artist: Option<ArtistId>,
    },
    /// Send a release to the origins paired for its artist, also ahead of
    /// its release date, and wait until they hold it.
    Push {
        /// Hash of the signed manifest, as printed by `publish`.
        manifest: Blake3Hash,
        /// Seconds to wait for the origins before giving up.
        #[arg(long, default_value_t = 600)]
        wait: u64,
    },
    /// Fetch a release from one or more peers, verify it, and write playable
    /// Ogg files.
    Fetch {
        /// Hash of the signed manifest, as printed by `publish` and `seed`.
        manifest: Blake3Hash,
        /// A peer to fetch from, as printed by `seed`. May be repeated;
        /// peers are tried in the order given.
        #[arg(long = "from", required = true)]
        from: Vec<PeerAddr>,
        /// Rendition to fetch, in bits per second.
        #[arg(long, default_value_t = 128_000)]
        bitrate: u32,
        /// Where to write the Ogg files.
        #[arg(long, default_value = "./fetched")]
        out: PathBuf,
    },
    /// Run a server from another machine, or, on the server, reset who
    /// does.
    Operator {
        #[command(subcommand)]
        action: OperatorAction,
    },
    /// Join a server as an artist, with an invite from its operator.
    Join {
        /// The server, as printed by `origin`.
        server: PeerAddr,
        /// The invite: the 64 digits after `#invite=` in its link.
        token: Blake3Hash,
        /// The artist to join as. Required when the data directory holds
        /// the signing key of more than one artist.
        #[arg(long)]
        artist: Option<ArtistId>,
    },
    /// Ask a server what it lists: its catalogue, signed by the server
    /// and checked here. What it says of each release is a hint until
    /// the release is fetched and verified.
    Catalogue {
        /// The server, as printed by `origin`.
        server: PeerAddr,
    },
    /// Write the Ogg files of a release already held by this node.
    PlayToFile {
        /// Hash of the signed manifest.
        manifest: Blake3Hash,
        /// Rendition, in bits per second.
        #[arg(long, default_value_t = 128_000)]
        bitrate: u32,
        /// Where to write the Ogg files.
        #[arg(long, default_value = "./played")]
        out: PathBuf,
    },
}

#[derive(Subcommand, Debug)]
enum OperatorAction {
    /// On the server, with the service's data directory: nobody runs
    /// the server any more, and a new operator code is printed. Artists,
    /// invites and music stay.
    Reset,
    /// Become the server's operator, with the code it printed.
    Pair {
        /// The server, as printed by `origin`.
        server: PeerAddr,
        /// The operator code.
        code: String,
    },
    /// Make an invite for one artist.
    Invite {
        /// The server.
        server: PeerAddr,
        /// A note for yourself: whom it is for.
        #[arg(long, default_value = "")]
        note: String,
        /// How many days it is good for.
        #[arg(long, default_value_t = 14)]
        days: u64,
    },
    /// List the invites.
    Invites {
        /// The server.
        server: PeerAddr,
    },
    /// Void an invite nobody has used.
    Revoke {
        /// The server.
        server: PeerAddr,
        /// The invite's id, as `invites` lists it.
        id: String,
    },
    /// How the server is doing, and whom it hosts.
    Overview {
        /// The server.
        server: PeerAddr,
    },
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `supersonic operator reset`: leaves a request in the data directory
/// for the running service, and prints the code the service answers
/// with. The service holds the data directory, so this command does not
/// open it.
fn operator_reset(data_dir: &Path) -> Result<()> {
    let asked = data_dir.join("operator-reset");
    let answer = data_dir.join("operator-code");
    std::fs::remove_file(&answer).ok();
    std::fs::write(&asked, b"").with_context(|| {
        format!(
            "writing to {}: run this as the user the service runs as",
            data_dir.display()
        )
    })?;
    for _ in 0..100 {
        std::thread::sleep(Duration::from_millis(100));
        if let Ok(code) = std::fs::read_to_string(&answer) {
            if code.ends_with('\n') {
                std::fs::remove_file(&answer).ok();
                println!("nobody runs this server now. The new operator code:");
                println!("  {}", code.trim());
                println!("good for one app, for a day, and for five wrong tries");
                return Ok(());
            }
        }
    }
    std::fs::remove_file(&asked).ok();
    bail!(
        "no answer from the service in {}: is `supersonic origin` running there?",
        data_dir.display()
    )
}

async fn operator(node: &Node, action: &OperatorAction) -> Result<()> {
    use supersonic_core::operator::{self, Answer, Request};
    match action {
        OperatorAction::Reset => unreachable!("handled before a node is opened"),
        OperatorAction::Pair { server, code } => {
            node.pair_operator(server, code).await?;
            println!("this node now runs the server {}", server.id());
        }
        OperatorAction::Invite { server, note, days } => {
            let request = Request::CreateInvite {
                note: note.clone(),
                quota_bytes: 0,
                ttl_secs: days.saturating_mul(24 * 60 * 60),
            };
            let Answer::Invite { token, expires_at } = node.ask_server(server, request).await?
            else {
                bail!("the server's answer is not an invite");
            };
            println!("invite {}", hex(&operator::invite_id(&token)));
            println!(
                "good until {} (seconds since 1970), for one artist",
                expires_at.0
            );
            println!("SECRET until used. The artist runs:");
            println!("  supersonic join {server} {}", hex(&token));
        }
        OperatorAction::Invites { server } => {
            let Answer::Invites(invites) = node.ask_server(server, Request::Invites).await? else {
                bail!("the server's answer is not a list of invites");
            };
            for invite in invites {
                let state = match invite.redeemed_by {
                    Some(artist) => format!("used by {artist}"),
                    None => format!("open until {}", invite.expires_at.0),
                };
                println!("{}  {state}  {}", hex(&invite.id), invite.note);
            }
        }
        OperatorAction::Revoke { server, id } => {
            let bytes: Vec<u8> = (0..id.len())
                .step_by(2)
                .filter_map(|at| id.get(at..at + 2))
                .filter_map(|pair| u8::from_str_radix(pair, 16).ok())
                .collect();
            let id: operator::InviteId = bytes
                .try_into()
                .ok()
                .filter(|_| id.len() == 16)
                .context("an invite's id is 16 hexadecimal digits")?;
            node.ask_server(server, Request::RevokeInvite { id })
                .await?;
            println!("revoked");
        }
        OperatorAction::Overview { server } => {
            let Answer::Overview(overview) = node.ask_server(server, Request::Overview).await?
            else {
                bail!("the server's answer is not an overview");
            };
            println!(
                "version {}, up for {} s",
                overview.version,
                overview.now.0.saturating_sub(overview.started_at.0)
            );
            match &overview.profile {
                Some(profile) => {
                    println!(
                        "server \"{}\", notices to {}",
                        profile.name, profile.contact
                    );
                }
                None => println!("no name and no contact for notices are set"),
            }
            for artist in &overview.artists {
                println!(
                    "{}  {}  {} of {} releases whole, {} bytes",
                    artist.artist, artist.name, artist.complete, artist.releases, artist.bytes
                );
            }
        }
    }
    Ok(())
}

/// Writes a file only its owner can read.
fn write_private(path: &Path, text: &str) -> Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .with_context(|| format!("writing {}", path.display()))?;
    file.write_all(text.as_bytes())?;
    Ok(())
}

/// What `origin` prints so that an app can become the operator.
/// The server's link, as people are given it: where it is and its key.
/// `None` if the node has no address to be reached at.
fn server_link(node: &Node) -> Option<String> {
    use supersonic_core::link::{Link, OriginLink};
    let addr = node.addr();
    let at = addr.direct().first()?;
    let origin = OriginLink {
        host: match at.ip() {
            std::net::IpAddr::V4(ip) => ip.to_string(),
            std::net::IpAddr::V6(ip) => format!("[{ip}]"),
        },
        https_port: None,
        key: addr.id(),
        udp_port: at.port(),
    };
    Some(Link::Origin(origin).to_string())
}

fn print_operator_code(node: &Node) {
    println!("to run this server from the app (Run a server, Pair as operator):");
    println!("  address  {}", node.addr());
    println!("  code     {}", node.offer_operator());
    println!("the code is good for one app, for a day, and for five wrong tries");
}

fn millis(duration: Duration) -> String {
    format!("{:.1} ms", duration.as_secs_f64() * 1000.0)
}

async fn open(cli: &Cli) -> Result<Node> {
    let mut config = NodeConfig::new(&cli.data_dir);
    config.key_rotation_secs = cli.key_rotation_days.saturating_mul(24 * 60 * 60);
    config.port = cli.port;
    // A server's role is set by the command that makes it one, and the
    // data directory remembers it: every later command, whatever it is,
    // then leaves the server's key alone.
    config.role = match &cli.command {
        Command::Origin { .. } => Some(supersonic_node::Role::Origin),
        Command::Seed { mirror: true, .. } => Some(supersonic_node::Role::Mirror),
        _ => None,
    };
    config.public_addresses.clone_from(&cli.public_address);
    if cli.public_relays {
        config.reachability = Reachability::PublicRelays;
    }
    Node::open(config)
        .await
        .with_context(|| format!("opening the node in {}", cli.data_dir.display()))
}

/// A stable id derived from the artist and a name, so that publishing the
/// same title again addresses the same release or track.
fn derive_id(artist: &ArtistId, kind: &str, name: &str) -> [u8; 16] {
    let mut input = artist.as_bytes().to_vec();
    input.extend_from_slice(kind.as_bytes());
    input.push(0);
    input.extend_from_slice(name.as_bytes());
    let hash = Blake3Hash::of(&input);
    hash.as_bytes()[..16].try_into().expect("16 of 32 bytes")
}

fn title_from(path: &Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Untitled".to_owned())
}

/// The artist to act as, with the key that signs for that artist now.
/// Never chosen silently: when the data directory holds the signing key of
/// several artists, the caller has to say which.
fn own_artist(node: &Node, wanted: Option<ArtistId>) -> Result<(ArtistId, SecretKey)> {
    let keys = node.artist_keys()?;
    let mut own: Vec<(ArtistId, SecretKey)> = node
        .artists()
        .into_iter()
        .filter_map(|artist| {
            let key = keys
                .iter()
                .find(|key| key.public() == artist.signing_key())?;
            Some((artist.artist_id(), key.clone()))
        })
        .collect();
    own.sort_by_key(|(artist, _)| *artist);
    if let Some(wanted) = wanted {
        return own
            .into_iter()
            .find(|(artist, _)| *artist == wanted)
            .with_context(|| {
                format!("the data directory does not hold the signing key of artist {wanted}")
            });
    }
    match own.len() {
        0 => bail!("no artist in the data directory; run `supersonic keygen` first"),
        1 => Ok(own.remove(0)),
        _ => {
            let list: Vec<String> = own
                .iter()
                .map(|(artist, _)| format!("  {artist}"))
                .collect();
            bail!(
                "the data directory holds several artists; pass --artist with one of:\n{}",
                list.join("\n")
            )
        }
    }
}

/// Creates an artist identity on the node. The signing key is stored in
/// the data directory. The recovery key is printed and stored nowhere.
async fn keygen(node: &Node, data_dir: &Path, name: &str) -> Result<()> {
    let signing_seed = zeroize::Zeroizing::new(supersonic_node::random_seed());
    // The recovery key is twelve words to write down: 128 random bits.
    let mut entropy = zeroize::Zeroizing::new([0u8; 16]);
    entropy.copy_from_slice(&zeroize::Zeroizing::new(supersonic_node::random_seed())[..16]);
    let words = RecoveryWords::from_entropy(*entropy);
    let recovery_seed = words.seed();
    let signing = SecretKey::from_seed(*signing_seed);
    let recovery = SecretKey::from_seed(*recovery_seed);
    let mut nonce = [0u8; 16];
    nonce.copy_from_slice(&supersonic_node::random_seed()[..16]);
    let genesis = Genesis {
        signing_key: signing.public(),
        recovery_key: recovery.public(),
        created_at: node.now(),
        nonce,
    }
    .sign(&signing, &recovery)?;
    node.add_artist_key(*signing_seed)?;
    let artist = node.add_artist(genesis).await?;
    // The artist's first profile: every profile has a name.
    node.set_name(artist, name)
        .await
        .context("the name was not accepted")?;
    println!("artist        {artist}");
    println!("name          {name}");
    println!("signing key   {}", signing.public());
    println!(
        "  stored in {}/artist-keys/ (owner-readable only).",
        data_dir.display()
    );
    println!("recovery words (twelve, in this order):");
    let shown = words.words();
    for (n, word) in shown.split(' ').enumerate() {
        println!("  {:>2}. {word}", n + 1);
    }
    println!(
        "  WRITE THESE DOWN NOW, on paper, in order. They are shown once and stored \
         nowhere. They are the only way to take the identity back if the signing key is \
         lost or stolen, and whoever has them has the last word on the identity. Keep \
         them off this machine. Nobody from Supersonic will ever ask for them. \
         These are not crypto wallet words: never enter them anywhere except Supersonic."
    );
    Ok(())
}

/// Things about the node that its user should not have to go looking for.
/// `seconds`, shortened by up to a tenth, so that nodes started together
/// do not all ask at the same moment. (Shortened, never lengthened: the
/// interval is a promise to stay inside the grace period.)
/// Resolves when the process is asked to stop: Ctrl-C, or (on Unix) the
/// SIGTERM a service manager sends. Either way the node is shut down
/// properly afterwards.
async fn stop_signal() -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let mut terminate = signal(SignalKind::terminate())?;
        tokio::select! {
            result = tokio::signal::ctrl_c() => result,
            _ = terminate.recv() => Ok(()),
        }
    }
    #[cfg(not(unix))]
    tokio::signal::ctrl_c().await
}

/// A request, from whoever administers the machine, for a new pairing
/// code: SIGUSR1 on Unix. Elsewhere it never comes; restart with
/// `origin --pair` instead.
struct NewCodeSignal {
    #[cfg(unix)]
    signal: tokio::signal::unix::Signal,
}

fn new_code_signal() -> std::io::Result<NewCodeSignal> {
    Ok(NewCodeSignal {
        #[cfg(unix)]
        signal: tokio::signal::unix::signal(tokio::signal::unix::SignalKind::user_defined1())?,
    })
}

impl NewCodeSignal {
    async fn asked(&mut self) {
        #[cfg(unix)]
        if self.signal.recv().await.is_some() {
            return;
        }
        std::future::pending::<()>().await;
    }
}

/// A 32-byte seed from 64 hex characters.
fn seed_from_hex(text: &str) -> Option<zeroize::Zeroizing<[u8; 32]>> {
    if text.len() != 64 || !text.is_ascii() {
        return None;
    }
    let mut seed = zeroize::Zeroizing::new([0u8; 32]);
    for (n, byte) in seed.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(2 * n..2 * n + 2)?, 16).ok()?;
    }
    Some(seed)
}

/// Says which paired servers took the artist's new profile.
async fn print_origin_sync(node: &Node, artist: ArtistId) {
    let paired = node.paired_origins(&artist).len();
    if paired == 0 {
        return;
    }
    match node.sync_origins(artist).await {
        Ok(reached) if reached == paired => println!("  told {reached} paired server(s)"),
        Ok(reached) => println!(
            "  told {reached} of {paired} paired servers; run `supersonic push` later to catch \
             the others up"
        ),
        Err(error) => println!("  could not tell the paired servers: {error}"),
    }
}

fn jittered(seconds: u64) -> Duration {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| u64::from(since.subsec_nanos()));
    let seconds = seconds.max(1);
    Duration::from_secs(seconds - (seconds / 10) * (nanos % 1000) / 1000)
}

fn print_warnings(node: &Node) {
    if !KEY_FILES_ARE_PRIVATE {
        eprintln!(
            "warning: on this platform key files are not restricted to your user account. \
             Keep the data directory somewhere only you can read."
        );
    }
    for path in node.quarantined() {
        eprintln!(
            "warning: {} could not be read or did not verify and was set aside",
            path.display()
        );
    }
}

fn print_release_lines(node: &Node) {
    for anomaly in node.anomalies() {
        match anomaly {
            Anomaly::ConflictingVersion {
                version,
                held,
                offered,
            } => println!(
                "  warning: two different manifests claim version {version} of one release \
                 ({held} and {offered}); the artist key may be compromised"
            ),
            Anomaly::DuplicateAudio {
                blake3_root,
                artists: [first, second],
            } => println!(
                "  warning: artists {first} and {second} both publish the audio {blake3_root}; \
                 one of them may not have the right to"
            ),
        }
    }
    for release in node.releases() {
        let copies: Vec<String> = release
            .copies
            .iter()
            .map(|(bitrate, state)| format!("{}k {state:?}", bitrate / 1000))
            .collect();
        println!(
            "  {}  release {}  \"{}\" v{}  {:?}  [{}]",
            release.manifest_hash,
            release.key.release_id,
            release.title,
            release.version,
            release.state,
            copies.join(", ")
        );
    }
}

async fn publish(node: &Node, data_dir: &Path, args: &PublishArgs) -> Result<()> {
    let title = args.title.clone();
    let (artwork, inputs) = (&args.artwork, &args.tracks);
    supersonic_ingest::check_tools()?;
    let (artist, key) = own_artist(node, args.artist)?;
    // Publishing a title again is a new version of the same release: one
    // above the latest known, superseding it. Starting again at version 1
    // would put two different manifests on the same version.
    let release = ReleaseKey {
        artist_id: artist,
        release_id: ReleaseId::from_bytes(derive_id(&artist, "release", &title)),
    };
    let previous = node.latest_manifest(&release);
    let (version, supersedes) = match &previous {
        Some(previous) => (
            previous
                .version()
                .checked_add(1)
                .context("the release has no versions left")?,
            Some(previous.hash()),
        ),
        None => (1, None),
    };
    let kind = match args.kind.as_str() {
        "single" => ReleaseKind::Single,
        "ep" => ReleaseKind::Ep,
        "album" => ReleaseKind::Album,
        other => bail!("unknown kind `{other}`; use single, ep or album"),
    };
    let credits = args
        .credits
        .iter()
        .map(|credit| {
            let (name, role) = credit
                .split_once(':')
                .with_context(|| format!("credit `{credit}` is not in the form Name:role"))?;
            Ok(Credit {
                name: name.trim().to_owned(),
                role: role.trim().to_owned(),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let artwork_bytes =
        std::fs::read(artwork).with_context(|| format!("reading artwork {}", artwork.display()))?;

    let work_dir = data_dir.join("ingest-work");
    let mut files = HashMap::new();
    let mut tracks = Vec::new();
    for (number, input) in inputs.iter().enumerate() {
        let track_title = title_from(input);
        println!("ingesting {} ...", input.display());
        let ingested =
            supersonic_ingest::ingest_track(input, &work_dir, &format!("{:02}", number + 1))?;
        println!(
            "  {:.1} s, {:.1} LUFS, gain {:+.2} dB, true peak {:+.2} dBTP",
            ingested.duration_ms as f64 / 1000.0,
            ingested.loudness_lufs,
            f64::from(ingested.gain_centi_db) / 100.0,
            f64::from(ingested.true_peak_centi_db) / 100.0
        );
        let mut renditions = Vec::new();
        for encoded in ingested.renditions {
            println!(
                "  {}k: {} bytes, root {}",
                encoded.rendition.bitrate / 1000,
                encoded.rendition.size,
                encoded.rendition.blake3_root
            );
            files.insert(encoded.rendition.blake3_root, encoded.path);
            renditions.push(encoded.rendition);
        }
        tracks.push(Track {
            track_id: TrackId::from_bytes(derive_id(
                &artist,
                "track",
                &format!("{title}\0{track_title}"),
            )),
            title: track_title,
            duration_ms: ingested.duration_ms,
            gain_centi_db: ingested.gain_centi_db,
            true_peak_centi_db: ingested.true_peak_centi_db,
            renditions,
            unknown_renditions: Vec::new(),
            extensions: Extensions::new(),
        });
    }
    // The album figures: the loudness of all tracks as one programme, and
    // the highest of their peaks.
    // Of a single track they are the track's own, exactly.
    let masters: Vec<&Path> = inputs.iter().map(PathBuf::as_path).collect();
    let album_gain_centi_db = match tracks.as_slice() {
        [only] => only.gain_centi_db,
        _ => supersonic_ingest::gain_for(supersonic_ingest::measure_album_loudness(&masters)?),
    };
    let album_true_peak_centi_db = tracks
        .iter()
        .map(|track| track.true_peak_centi_db)
        .max()
        .context("a release has at least one track")?;
    println!(
        "album gain {:+.2} dB, true peak {:+.2} dBTP",
        f64::from(album_gain_centi_db) / 100.0,
        f64::from(album_true_peak_centi_db) / 100.0
    );

    let manifest = Manifest {
        artist_id: artist,
        release_id: release.release_id,
        version,
        kind,
        title,
        release_at: Timestamp(args.release_at.unwrap_or(node.now().0)),
        artwork: Artwork {
            blake3_root: Blake3Hash::of(&artwork_bytes),
            size: artwork_bytes.len() as u64,
        },
        credits,
        tracks,
        supersedes,
        album_gain_centi_db,
        album_true_peak_centi_db,
        note: String::new(),
        extensions: Extensions::new(),
    }
    .sign(&key)?;
    node.publish(&manifest, &files, artwork).await?;
    std::fs::remove_dir_all(&work_dir).ok();

    println!(
        "published \"{}\", version {}",
        manifest.manifest().title,
        manifest.version()
    );
    if let Some(previous) = previous {
        println!("  replaces  {}", previous.hash());
    }
    println!("  artist    {}", manifest.manifest().artist_id);
    println!("  release   {}", manifest.manifest().release_id);
    println!("  manifest  {}", manifest.hash());
    if manifest.release_at() > node.now() {
        println!(
            "  scheduled: no audio is served or played before {}",
            manifest.release_at().0
        );
    }
    Ok(())
}

async fn fetch(
    node: &Node,
    manifest: Blake3Hash,
    from: &[PeerAddr],
    bitrate: u32,
    out: &Path,
) -> Result<()> {
    let report = node
        .fetch(manifest, from, bitrate, &mut |event| match event {
            FetchEvent::Manifest { title, tracks } => {
                println!("manifest verified: \"{title}\", {tracks} track(s)")
            }
            FetchEvent::FirstAudio => println!("first audio chunk verified"),
            FetchEvent::SourceRejected { peer, what } => {
                println!("REJECTED peer {peer}: sent data failing verification for {what}")
            }
            FetchEvent::BlobDone { what } => println!("verified {what}"),
            FetchEvent::NotYetReleased => {
                println!("not released yet: audio is not served or played before the date")
            }
        })
        .await?;

    println!();
    println!("time to manifest     {}", millis(report.time_to_manifest));
    match report.time_to_first_audio {
        Some(time) => println!("time to first audio  {}", millis(time)),
        None => println!("time to first audio  n/a (no audio was fetched)"),
    }
    println!("total                {}", millis(report.elapsed));
    println!("hash failures        {}", report.hash_failures);
    println!(
        "revocation check     {}",
        if report.revocation_checked {
            "a source knows of no revocation"
        } else {
            "NOT checked: no source answered"
        }
    );
    for source in &report.sources {
        let outcome = match &source.outcome {
            SourceOutcome::Unused => "unused".to_owned(),
            SourceOutcome::Ok => "ok".to_owned(),
            SourceOutcome::Rejected(_) => "REJECTED (bad data)".to_owned(),
            SourceOutcome::Failed(reason) => format!("failed: {reason}"),
        };
        println!(
            "peer {}  {} verified bytes  {}",
            source.peer.short_id(),
            source.bytes,
            outcome
        );
    }
    println!("copy state           {:?}", report.state);

    if report.state.is_playable() {
        for path in node.export(manifest, bitrate, out).await? {
            println!("wrote {}", path.display());
        }
    } else {
        println!("nothing written: the copy is not playable");
    }
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    if let Command::Ingest { input, out } = &cli.command {
        supersonic_ingest::check_tools()?;
        let track = supersonic_ingest::ingest_track(input, out, &title_from(input))?;
        println!(
            "{:.1} s, {:.1} LUFS, gain {:+.2} dB (to reach {} LUFS)",
            track.duration_ms as f64 / 1000.0,
            track.loudness_lufs,
            f64::from(track.gain_centi_db) / 100.0,
            supersonic_ingest::REFERENCE_LUFS
        );
        for encoded in &track.renditions {
            println!(
                "{}  {} bytes  root {}",
                encoded.path.display(),
                encoded.rendition.size,
                encoded.rendition.blake3_root
            );
        }
        return Ok(());
    }

    if let Command::Operator {
        action: OperatorAction::Reset,
    } = &cli.command
    {
        return operator_reset(&cli.data_dir);
    }

    let node = open(&cli).await?;
    print_warnings(&node);
    let result = async {
        match &cli.command {
            Command::Ingest { .. } => unreachable!("handled above"),
            Command::Keygen { name } => keygen(&node, &cli.data_dir, name).await?,
            Command::Rename { name, artist } => {
                let (artist, _) = own_artist(&node, *artist)?;
                node.set_name(artist, name).await?;
                println!("artist {artist} is now called \"{name}\"");
                print_origin_sync(&node, artist).await;
            }
            Command::Publish(args) => publish(&node, &cli.data_dir, args).await?,
            Command::Revoke { release, artist } => {
                let (artist, _) = own_artist(&node, *artist)?;
                let release = ReleaseKey {
                    artist_id: artist,
                    release_id: *release,
                };
                let revocation = node.revoke(release).await?;
                println!("revoked release {}", release.release_id);
                println!("  revocation  {}", revocation.hash());
                println!(
                    "  this node no longer serves it and has deleted its files. Other peers \
                     learn of it when they next ask this node about the release."
                );
            }
            Command::Rotate { artist } => {
                let (artist, key) = own_artist(&node, *artist)?;
                let mut endorse = node.endorsed(&artist)?;
                endorse.extend(node.endorsable(&artist).iter().map(|item| item.hash));
                let new = node
                    .change_signing_key(artist, &key, KeyState::Retired, &endorse, None)
                    .await?;
                println!("artist {artist}");
                println!("  new signing key  {new}");
                println!("  old signing key  {} (retired)", key.public());
                println!("  endorsed         {} manifests and revocations", endorse.len());
                println!(
                    "  the old key's file stays in {}/artist-keys/; delete it once you are \
                     sure nothing else uses it.",
                    cli.data_dir.display()
                );
                print_origin_sync(&node, artist).await;
            }
            Command::Recover {
                artist,
                stolen,
                except,
                yes,
                name,
            } => {
                let artist = match artist {
                    Some(artist) => *artist,
                    None => match node.artists().as_slice() {
                        [only] => only.artist_id(),
                        [] => bail!("this node knows no artist; fetch one of the artist's releases first"),
                        _ => bail!("this node knows several artists; say which with --artist"),
                    },
                };
                let held = node.endorsable(&artist);
                println!("artist {artist}");
                println!("to be endorsed (everything else signed by earlier keys stops counting):");
                let mut endorse = Vec::new();
                for item in &held {
                    let what = match &item.kind {
                        EndorsableKind::Manifest { title, version } => {
                            format!("manifest   \"{title}\" v{version}")
                        }
                        EndorsableKind::Revocation => {
                            format!("revocation of release {}", item.release.release_id)
                        }
                    };
                    let keep = !except.contains(&item.hash);
                    println!(
                        "  {} {}  {what}  signed by {}",
                        if keep { "+" } else { "-" },
                        item.hash,
                        item.signer
                    );
                    if keep {
                        endorse.push(item.hash);
                    }
                }
                if held.is_empty() {
                    println!("  (this node holds nothing of the artist)");
                }
                if !*yes {
                    println!("nothing was changed. Check the list; leave out what is not yours with");
                    println!("--except <hash>; then run again with --yes and the twelve recovery words on");
                    println!("standard input.");
                } else {
                    let mut line = zeroize::Zeroizing::new(String::new());
                    std::io::stdin().read_line(&mut line)?;
                    // Twelve words; or, for identities made before the
                    // words existed, the key as 64 hex characters.
                    let seed = match seed_from_hex(line.trim()) {
                        Some(seed) => seed,
                        None => RecoveryWords::parse(&line)
                            .context("those are not an artist's twelve recovery words")?
                            .seed(),
                    };
                    let recovery = SecretKey::from_seed(*seed);
                    let state = if *stolen {
                        KeyState::Compromised
                    } else {
                        KeyState::Retired
                    };
                    let new = node
                        .change_signing_key(artist, &recovery, state, &endorse, name.as_deref())
                        .await
                        .context("recovery failed (is that the artist's recovery key?)")?;
                    println!("recovered. new signing key  {new}");
                    println!(
                        "  stored in {}/artist-keys/. This node is now the artist's.",
                        cli.data_dir.display()
                    );
                    println!("  put the recovery words back where they were, off this machine.");
                    print_origin_sync(&node, artist).await;
                }
            }
            Command::Server { artist, json } => {
                let (artist, _) = own_artist(&node, *artist)?;
                let all = node.origin_health(&artist).await;
                if all.is_empty() && !*json {
                    println!("no server is paired for artist {artist}");
                }
                let now = node.now().0;
                for (origin, health) in all {
                    match (health, *json) {
                        (Some(h), true) => println!(
                            "{{\"server\":\"{}\",\"reachable\":true,\"version\":\"{}\",\
                             \"clock_offset_secs\":{},\"up_secs\":{},\"releases\":{},\
                             \"complete\":{},\"holders\":{},\"checks_waiting\":{}}}",
                            origin.id(),
                            h.version.replace(['"', '\\'], ""),
                            i128::from(h.now.0) - i128::from(now),
                            h.now.0.saturating_sub(h.started_at.0),
                            h.releases,
                            h.complete,
                            h.holders,
                            h.checks_waiting
                        ),
                        (None, true) => {
                            println!("{{\"server\":\"{}\",\"reachable\":false}}", origin.id());
                        }
                        (Some(h), false) => {
                            let offset = i128::from(h.now.0) - i128::from(now);
                            println!("server {}", origin.short_id());
                            println!("  reachable, version {}", h.version);
                            println!("  up for {} s", h.now.0.saturating_sub(h.started_at.0));
                            println!(
                                "  clock {}",
                                if offset.abs() <= 30 {
                                    "agrees with this machine's".to_owned()
                                } else {
                                    format!("is {offset} s off this machine's: releases will start at the wrong time")
                                }
                            );
                            println!(
                                "  holds {} of the artist's releases, {} of them complete",
                                h.releases, h.complete
                            );
                            println!(
                                "  lists {} holders; {} announcements wait to be checked",
                                h.holders, h.checks_waiting
                            );
                        }
                        (None, false) => {
                            println!("server {}", origin.short_id());
                            println!("  NOT REACHABLE, or it no longer knows this machine");
                        }
                    }
                }
            }
            Command::List => {
                if node.releases().is_empty() {
                    println!("no releases on this node");
                }
                print_release_lines(&node);
            }
            Command::Seed {
                refresh_from,
                refresh_every,
                mirror: _,
            } => {
                println!("seeding as peer ({}):", node.role().name());
                println!("  {}", node.addr());
                println!("releases (manifest hash, title, version, state, copies):");
                print_release_lines(&node);
                println!("fetch with: supersonic fetch <manifest hash> --from <peer>");
                println!("press Ctrl-C to stop");
                let stop = stop_signal();
                tokio::pin!(stop);
                loop {
                    if !refresh_from.is_empty() {
                        let report = node.refresh_revocation_checks(refresh_from).await?;
                        println!(
                            "revocation refresh: {} fresh, {} revoked, {} unanswered",
                            report.refreshed, report.revoked, report.unanswered
                        );
                    }
                    // Until the next refresh: check whoever announces that
                    // it holds a track of an artist this node answers for.
                    let wait = tokio::time::sleep(jittered(*refresh_every));
                    tokio::pin!(wait);
                    let stopped = loop {
                        node.check_announcers().await;
                        tokio::select! {
                            result = &mut stop => break Some(result),
                            () = &mut wait => break None,
                            () = tokio::time::sleep(Duration::from_secs(1)) => {}
                        }
                    };
                    if let Some(result) = stopped {
                        break result?;
                    }
                }
            }
            Command::Origin {
                pair,
                name,
                contact,
                description,
            } => {
                println!("origin at:");
                println!("  {}", node.addr());
                if let Some(link) = server_link(&node) {
                    println!("  link     {link}");
                }
                // What the server says of itself: as given now, over
                // what was kept.
                // A flag always counts. The environment (what the
                // installer was told) only until something is kept:
                // what the operator set from the app since is not
                // undone by a restart.
                let kept = node.server_profile();
                let first = kept.is_none();
                let given = |flag: &Option<String>, variable: &str| {
                    flag.clone()
                        .or_else(|| std::env::var(variable).ok().filter(|_| first))
                        .filter(|text| !text.trim().is_empty())
                };
                let name = given(name, "SUPERSONIC_SERVER_NAME")
                    .or(kept.as_ref().map(|profile| profile.name.clone()));
                let contact = match given(contact, "SUPERSONIC_CONTACT") {
                    Some(typed) => Some(supersonic_core::feed::contact_from(&typed).context(
                        "the contact for notices is an email address or an https:// URL",
                    )?),
                    None => kept.as_ref().map(|profile| profile.contact.clone()),
                };
                match (name, contact) {
                    (Some(name), Some(contact)) => {
                        let profile = supersonic_core::feed::ServerProfile {
                            name,
                            description: description
                                .clone()
                                .or(kept.map(|profile| profile.description))
                                .unwrap_or_default(),
                            contact,
                        };
                        node.set_server_profile(profile.clone())
                            .await
                            .context("the server's name, description or contact was refused")?;
                        println!("server \"{}\", notices to {} (public)", profile.name, profile.contact);
                    }
                    _ => println!(
                        "no name and contact for notices are set (--name, --contact): the \
                         server works, and no index will list it"
                    ),
                }
                let paired = node.paired_artists();
                for artist in &paired {
                    println!("paired for artist {artist}");
                }
                if *pair || paired.is_empty() {
                    let code = node.offer_pairing();
                    println!("to pair, on the machine that holds the artist's key, run:");
                    println!("  supersonic pair {} {code}", node.addr());
                    println!("the code can be used once, within 15 minutes");
                }
                if node.operators().is_empty() {
                    print_operator_code(&node);
                }
                println!("press Ctrl-C to stop; send SIGUSR1 for a new pairing code");
                let stop = stop_signal();
                tokio::pin!(stop);
                let mut new_code = new_code_signal()?;
                let mut known = paired.len();
                loop {
                    // `supersonic operator reset`, run beside the service.
                    let asked = cli.data_dir.join("operator-reset");
                    if asked.exists() {
                        std::fs::remove_file(&asked).ok();
                        let code = node.reset_operators()?;
                        println!("every operator was removed; a new operator code was made");
                        write_private(&cli.data_dir.join("operator-code"), &format!("{code}\n"))?;
                    }
                    node.check_announcers().await;
                    if node.process_origin_work().await? > 0 {
                        let paired = node.paired_artists();
                        if paired.len() != known {
                            known = paired.len();
                            for artist in &paired {
                                println!("paired for artist {artist}");
                            }
                        }
                        print_release_lines(&node);
                    }
                    tokio::select! {
                        result = &mut stop => break result?,
                        () = new_code.asked() => {
                            let code = node.offer_pairing();
                            println!("to pair, on the machine that holds the artist's key, run:");
                            println!("  supersonic pair {} {code}", node.addr());
                            println!("the code can be used once, within 15 minutes");
                        }
                        () = tokio::time::sleep(Duration::from_millis(250)) => {}
                    }
                }
            }
            Command::Pair {
                origin,
                code,
                artist,
            } => {
                let (artist, _) = own_artist(&node, *artist)?;
                node.pair(origin, code, artist).await?;
                println!("paired with the origin for artist {artist}");
                // Listeners find the server through the artist's profile.
                let listed = node
                    .artist(&artist)
                    .and_then(|record| record.head().map(|head| head.profile().origins.clone()))
                    .unwrap_or_default();
                let known = listed.iter().any(|text| {
                    text.parse::<PeerAddr>()
                        .is_ok_and(|peer| peer.id() == origin.id())
                });
                if known {
                    println!("the artist's profile already lists it");
                } else if listed.len() >= 8 {
                    println!("the artist's profile lists 8 origins already; this one was not added");
                } else {
                    let mut origins = listed;
                    origins.push(origin.to_string());
                    node.set_origins(artist, origins).await?;
                    println!("added to the origins in the artist's profile");
                }
                println!("send it a release with: supersonic push <manifest hash>");
            }
            Command::Push { manifest, wait } => {
                for (origin, result) in node.push(*manifest).await? {
                    match result {
                        Ok(()) => println!("asked {}", origin.short_id()),
                        Err(why) => println!("{} did not take it: {why}", origin.short_id()),
                    }
                }
                // The origins fetch from this node: stay until they are done.
                let deadline = std::time::Instant::now() + Duration::from_secs(*wait);
                loop {
                    let states = node.push_status(*manifest).await?;
                    let waiting = states
                        .iter()
                        .any(|(_, state)| *state == Some(PushState::Fetching));
                    if !waiting || std::time::Instant::now() >= deadline {
                        let mut held = 0;
                        for (origin, state) in &states {
                            let text = match state {
                                Some(PushState::Held) => "holds the release".to_owned(),
                                Some(PushState::Fetching) => "is still fetching".to_owned(),
                                Some(PushState::Failed(why)) => format!("failed: {why}"),
                                Some(PushState::Unknown) => "was not told".to_owned(),
                                None => "does not answer".to_owned(),
                            };
                            held += usize::from(*state == Some(PushState::Held));
                            println!("{} {text}", origin.short_id());
                        }
                        if held == 0 {
                            bail!("no origin holds the release");
                        }
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
            }
            Command::Fetch {
                manifest,
                from,
                bitrate,
                out,
            } => fetch(&node, *manifest, from, *bitrate, out).await?,
            Command::Operator { action } => operator(&node, action).await?,
            Command::Join {
                server,
                token,
                artist,
            } => {
                let (artist, _) = own_artist(&node, *artist)?;
                node.redeem_invite(server, token.as_bytes(), artist).await?;
                println!("joined the server for artist {artist}");
                println!("publish, then `supersonic push <manifest>` sends a release there");
            }
            Command::Catalogue { server } => {
                let (head, catalogue) = node.catalogue_of(server).await?;
                println!("catalogue {} of {}", head.sequence, head.key);
                match &catalogue.profile {
                    Some(profile) => {
                        println!("server \"{}\", notices to {}", profile.name, profile.contact);
                        for line in profile.description.lines() {
                            println!("  {line}");
                        }
                    }
                    None => println!("the server gives no name and no contact for notices"),
                }
                for artist in &catalogue.artists {
                    println!("{}  {}", artist.artist, artist.name);
                    for release in &artist.releases {
                        println!(
                            "  {}  manifest {}  v{}  {}",
                            release.release, release.manifest_hash, release.version, release.title
                        );
                    }
                }
            }
            Command::PlayToFile {
                manifest,
                bitrate,
                out,
            } => {
                for path in node.export(*manifest, *bitrate, out).await? {
                    println!("wrote {}", path.display());
                }
            }
        }
        anyhow::Ok(())
    }
    .await;
    node.shutdown().await;
    result
}

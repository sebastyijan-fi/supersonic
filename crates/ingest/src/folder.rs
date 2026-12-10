//! A folder of masters, read as a release to be: which files are the
//! tracks, in what order, what they are called, and what the cover is.
//!
//! Everything read here is a suggestion for the artist to correct. Tags
//! are text from files of unknown origin: they are cut to size and
//! stripped of control characters, and nothing in them is run or
//! followed.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{checked, IngestError};

/// The most files looked at in one folder.
pub const MAX_FOLDER_FILES: usize = 2000;
/// The most tracks taken from one folder.
pub const MAX_FOLDER_TRACKS: usize = 512;
/// The most bytes of a title taken from a tag.
const MAX_TITLE_BYTES: usize = 256;

/// A track found in a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderTrack {
    /// The file.
    pub path: PathBuf,
    /// From its title tag, or else from its name.
    pub title: String,
}

/// What a folder holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Folder {
    /// The album the tracks' tags name, if they agree on one.
    pub album: Option<String>,
    /// The cover: an image file in the folder, or else the picture
    /// embedded in the first track that has one, written to the work
    /// directory.
    pub artwork: Option<PathBuf>,
    /// The lossless files, in track order.
    pub tracks: Vec<FolderTrack>,
    /// Audio files left out because they are not lossless.
    pub lossy: Vec<PathBuf>,
}

fn extension(path: &Path) -> String {
    path.extension()
        .map(|extension| extension.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

fn is_lossless(path: &Path) -> bool {
    matches!(extension(path).as_str(), "wav" | "flac" | "aif" | "aiff")
}

fn is_lossy(path: &Path) -> bool {
    matches!(
        extension(path).as_str(),
        "mp3" | "ogg" | "opus" | "m4a" | "aac" | "wma"
    )
}

fn is_image(path: &Path) -> bool {
    matches!(extension(path).as_str(), "jpg" | "jpeg" | "png")
}

/// Text from a tag, made safe to show: no control characters, trimmed,
/// at most [`MAX_TITLE_BYTES`] bytes. `None` if nothing is left.
fn clean(text: &str) -> Option<String> {
    let mut clean: String = text.chars().filter(|c| !c.is_control()).collect();
    clean = clean.trim().to_owned();
    while clean.len() > MAX_TITLE_BYTES {
        clean.pop();
    }
    let clean = clean.trim_end().to_owned();
    (!clean.is_empty()).then_some(clean)
}

/// A title from a file's name: the stem, without a leading track number
/// ("03 - Tide", "03. Tide", "3_Tide").
fn title_from_name(path: &Path) -> String {
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    let digits = stem.chars().take_while(char::is_ascii_digit).count();
    let rest = &stem[digits..];
    let after = rest.trim_start_matches([' ', '-', '.', '_', ')']);
    // Only a number that is followed by a separator is a track number:
    // "1999" and "7empest" are titles.
    let numbered = (1..=3).contains(&digits) && after.len() < rest.len() && !after.is_empty();
    clean(if numbered { after } else { &stem }).unwrap_or_else(|| "Untitled".to_owned())
}

#[derive(Default)]
struct Tags {
    title: Option<String>,
    album: Option<String>,
    track: Option<u32>,
    disc: Option<u32>,
}

/// "3" or "3/12".
fn number(text: &str) -> Option<u32> {
    text.split('/').next()?.trim().parse().ok()
}

fn parse_tags(output: &str) -> Tags {
    let mut tags = Tags::default();
    for line in output.lines() {
        // `TAG:title=…`; the key's case is the file's.
        let Some((key, value)) = line
            .strip_prefix("TAG:")
            .and_then(|rest| rest.split_once('='))
        else {
            continue;
        };
        match key.to_ascii_lowercase().as_str() {
            "title" => tags.title = clean(value),
            "album" => tags.album = clean(value),
            "track" | "tracknumber" => tags.track = number(value),
            "disc" | "discnumber" => tags.disc = number(value),
            _ => {}
        }
    }
    tags
}

fn tags_of(file: &Path) -> Result<Tags, IngestError> {
    let output = checked(
        "ffprobe",
        file,
        Command::new("ffprobe")
            .args(["-v", "error", "-show_entries", "format_tags"])
            .args(["-of", "default=noprint_wrappers=1"])
            .arg(file),
    )?;
    Ok(parse_tags(&String::from_utf8_lossy(&output.stdout)))
}

/// Writes the picture embedded in `file` to `work`, if it has one that
/// is a JPEG or a PNG.
fn embedded_cover(file: &Path, work: &Path) -> Result<Option<PathBuf>, IngestError> {
    let output = checked(
        "ffprobe",
        file,
        Command::new("ffprobe")
            .args(["-v", "error", "-select_streams", "v:0"])
            .args(["-show_entries", "stream=codec_name"])
            .args(["-of", "default=noprint_wrappers=1:nokey=1"])
            .arg(file),
    )?;
    let extension = match String::from_utf8_lossy(&output.stdout).trim() {
        "mjpeg" => "jpg",
        "png" => "png",
        _ => return Ok(None),
    };
    std::fs::create_dir_all(work)?;
    let out = work.join(format!("embedded-cover.{extension}"));
    checked(
        "ffmpeg",
        file,
        Command::new("ffmpeg")
            .args(["-y", "-v", "error", "-i"])
            .arg(file)
            .args(["-an", "-map", "0:v:0", "-c:v", "copy", "-frames:v", "1"])
            .arg(&out),
    )?;
    Ok(Some(out))
}

/// The cover among a folder's image files: one called cover, folder,
/// front or artwork, or else the only one there is.
fn cover_file(images: &[PathBuf]) -> Option<PathBuf> {
    let named = |wanted: &str| {
        images.iter().find(|image| {
            image
                .file_stem()
                .is_some_and(|stem| stem.to_string_lossy().eq_ignore_ascii_case(wanted))
        })
    };
    ["cover", "folder", "front", "artwork"]
        .into_iter()
        .find_map(named)
        .or(match images {
            [only] => Some(only),
            _ => None,
        })
        .cloned()
}

/// Reads `dir` (not what is in folders inside it) as a release to be.
/// Needs ffprobe, and ffmpeg if a cover is embedded. `work` is where an
/// embedded cover is written.
pub fn read_folder(dir: &Path, work: &Path) -> Result<Folder, IngestError> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .take(MAX_FOLDER_FILES)
        .collect();
    files.sort();
    let images: Vec<PathBuf> = files.iter().filter(|p| is_image(p)).cloned().collect();
    let lossy: Vec<PathBuf> = files.iter().filter(|p| is_lossy(p)).cloned().collect();
    let mut tracks = Vec::new();
    for path in files
        .iter()
        .filter(|p| is_lossless(p))
        .take(MAX_FOLDER_TRACKS)
    {
        let tags = tags_of(path)?;
        tracks.push((path.clone(), tags));
    }
    // By disc and track number where the tags give them; a file without
    // comes after those with, in name order.
    tracks.sort_by(|(a_path, a), (b_path, b)| {
        let key = |tags: &Tags| (tags.track.is_none(), tags.disc.unwrap_or(1), tags.track);
        key(a).cmp(&key(b)).then_with(|| a_path.cmp(b_path))
    });
    let mut albums: Vec<&String> = tracks
        .iter()
        .filter_map(|(_, t)| t.album.as_ref())
        .collect();
    albums.dedup();
    let album = match albums.as_slice() {
        [one] => Some((*one).clone()),
        _ => None,
    };
    let mut artwork = cover_file(&images);
    if artwork.is_none() {
        for (path, _) in &tracks {
            // A file whose picture cannot be read still is a track.
            if let Ok(Some(found)) = embedded_cover(path, work) {
                artwork = Some(found);
                break;
            }
        }
    }
    Ok(Folder {
        album,
        artwork,
        tracks: tracks
            .into_iter()
            .map(|(path, tags)| FolderTrack {
                title: tags.title.unwrap_or_else(|| title_from_name(&path)),
                path,
            })
            .collect(),
        lossy,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_comes_from_a_name_without_its_track_number() {
        for (name, title) in [
            ("03 - Tide.flac", "Tide"),
            ("03. Tide.wav", "Tide"),
            ("3_Tide.wav", "Tide"),
            ("12) Low Water.flac", "Low Water"),
            ("Tide.flac", "Tide"),
            ("1999.flac", "1999"),
            ("7empest.flac", "7empest"),
            ("01.flac", "01"),
            (".flac", ".flac"),
        ] {
            assert_eq!(title_from_name(Path::new(name)), title, "{name}");
        }
    }

    #[test]
    fn tags_are_read_whatever_their_case_and_made_safe() {
        let tags = parse_tags(
            "TAG:TITLE=  Low\u{7} Water \nTAG:album=Harbour\nTAG:track=3/12\nTAG:DISCNUMBER=2\n\
             TAG:comment=x=y\nnot a tag\n",
        );
        assert_eq!(tags.title.as_deref(), Some("Low Water"));
        assert_eq!(tags.album.as_deref(), Some("Harbour"));
        assert_eq!((tags.track, tags.disc), (Some(3), Some(2)));
        assert_eq!(parse_tags("TAG:title=   \n").title, None);
        let long = format!("TAG:title={}\n", "é".repeat(400));
        let title = parse_tags(&long).title.unwrap();
        assert!(title.len() <= MAX_TITLE_BYTES && title.chars().all(|c| c == 'é'));
    }

    #[test]
    fn the_cover_is_the_file_called_so_or_the_only_image() {
        let paths = |names: &[&str]| names.iter().map(PathBuf::from).collect::<Vec<_>>();
        assert_eq!(
            cover_file(&paths(&["back.jpg", "Cover.PNG", "front.jpg"])),
            Some(PathBuf::from("Cover.PNG"))
        );
        assert_eq!(
            cover_file(&paths(&["scan.jpg"])),
            Some(PathBuf::from("scan.jpg"))
        );
        assert_eq!(cover_file(&paths(&["a.jpg", "b.jpg"])), None);
        assert_eq!(cover_file(&[]), None);
    }

    fn ffmpeg(args: &[&str]) {
        let status = Command::new("ffmpeg")
            .args(["-y", "-v", "error"])
            .args(args)
            .status()
            .expect("ffmpeg runs");
        assert!(status.success(), "{args:?}");
    }

    /// Needs ffmpeg, like the other tests of this crate that encode.
    #[test]
    fn a_folder_is_read_in_track_order_with_titles_album_and_cover() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("album");
        std::fs::create_dir_all(&dir).unwrap();
        let at = |name: &str| dir.join(name).to_string_lossy().into_owned();
        let tone = ["-f", "lavfi", "-i", "sine=frequency=440:duration=0.2"];
        // Named against their order, so that the tags decide it.
        ffmpeg(
            &[
                &tone[..],
                &[
                    "-metadata",
                    "title=Second",
                    "-metadata",
                    "track=2/3",
                    "-metadata",
                    "album=TEST Harbour",
                    &at("a.flac"),
                ],
            ]
            .concat(),
        );
        ffmpeg(
            &[
                &tone[..],
                &[
                    "-metadata",
                    "title=First",
                    "-metadata",
                    "track=1/3",
                    "-metadata",
                    "album=TEST Harbour",
                    &at("b.flac"),
                ],
            ]
            .concat(),
        );
        // No tags: after the tagged ones, titled from its name.
        ffmpeg(&[&tone[..], &[&at("09 - Third.wav")]].concat());
        ffmpeg(&[&tone[..], &["-c:a", "libopus", &at("lossy.ogg")]].concat());
        std::fs::write(dir.join("notes.txt"), b"not music").unwrap();
        std::fs::create_dir_all(dir.join("inner")).unwrap();

        // No image anywhere: no cover.
        let folder = read_folder(&dir, &tmp.path().join("work")).unwrap();
        let titles: Vec<&str> = folder.tracks.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["First", "Second", "Third"]);
        assert_eq!(folder.album.as_deref(), Some("TEST Harbour"));
        assert_eq!(folder.artwork, None);
        assert_eq!(folder.lossy, vec![dir.join("lossy.ogg")]);

        // A picture embedded in a track is written out and used.
        let png = tmp.path().join("red.png").to_string_lossy().into_owned();
        ffmpeg(&[
            "-f",
            "lavfi",
            "-i",
            "color=c=red:s=16x16",
            "-frames:v",
            "1",
            &png,
        ]);
        let with = at("c.flac");
        ffmpeg(&[
            "-i",
            &at("b.flac"),
            "-i",
            &png,
            "-map",
            "0:a",
            "-map",
            "1:v",
            "-c:a",
            "copy",
            "-c:v",
            "copy",
            "-disposition:v",
            "attached_pic",
            &with,
        ]);
        std::fs::remove_file(dir.join("b.flac")).unwrap();
        let folder = read_folder(&dir, &tmp.path().join("work")).unwrap();
        let cover = folder.artwork.expect("the embedded picture");
        assert!(cover.starts_with(tmp.path().join("work")));
        assert_eq!(&std::fs::read(&cover).unwrap()[1..4], b"PNG");
        assert_eq!(folder.tracks[0].title, "First");

        // A cover file in the folder wins over an embedded one.
        std::fs::copy(&png, dir.join("cover.png")).unwrap();
        let folder = read_folder(&dir, &tmp.path().join("work")).unwrap();
        assert_eq!(folder.artwork, Some(dir.join("cover.png")));

        // A folder with nothing in it is an empty release, not an error.
        let empty = tmp.path().join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        assert_eq!(read_folder(&empty, tmp.path()).unwrap(), Folder::default());
        assert!(read_folder(&tmp.path().join("none"), tmp.path()).is_err());
    }
}

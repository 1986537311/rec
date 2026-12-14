//! Persistent wallpaper copy, separate from credentials and source images,
//! and the PICTURE kept on /metadata; the built-in default stays in the UI.

use anyhow::{Context, Result, ensure};
use skyward_ui::wallpaper::{MAX_FILE, Wallpaper};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

const DIRECTORY: &str = "/metadata/skyward";
const FILE: &str = "/metadata/skyward/wallpaper.png";
const TEMP: &str = "/metadata/skyward/wallpaper.png.new";

/// Read the wallpaper kept at the next start, or the built-in one when no
/// picture is kept and reads.
pub fn load(screen: (u32, u32)) -> Result<Option<Wallpaper>> {
    let file = match OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(FILE) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Some(Wallpaper::default_for(screen)?)),
        Err(e) => return Err(e).context("open saved wallpaper"),
    };
    let metadata = file.metadata()?;
    ensure!(metadata.is_file() && metadata.len() <= MAX_FILE as u64, "invalid saved wallpaper");
    let mut bytes = Vec::new();
    file.take(MAX_FILE as u64 + 1).read_to_end(&mut bytes)?;
    Ok(Some(Wallpaper::decode(&bytes, screen)?))
}

/// Read one picture as a wallpaper for `screen`, bounded to a regular file
/// and not following a link.
pub fn read_image(path: &Path, screen: (u32, u32)) -> Result<Wallpaper> {
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path).context("open wallpaper")?;
    let metadata = file.metadata()?;
    ensure!(metadata.is_file() && metadata.len() <= MAX_FILE as u64, "wallpaper must be a bounded regular file");
    let mut bytes = Vec::new();
    file.take(MAX_FILE as u64 + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= MAX_FILE, "wallpaper too large");
    Wallpaper::decode(&bytes, screen)
}

/// Keep `image` as the wallpaper, or with none remove the saved picture and
/// fall back to the built-in default.
pub fn save(image: Option<&Wallpaper>) -> Result<()> {
    skyward_vab::metadata_writable(true).context("open wallpaper storage for writing")?;
    let written = (|| -> Result<()> {
        fs::create_dir_all(DIRECTORY)?;
        ensure!(!fs::symlink_metadata(DIRECTORY)?.file_type().is_symlink(), "wallpaper directory is a link");
        if let Some(image) = image {
            match fs::remove_file(TEMP) {
                Ok(()) => (),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(e) => return Err(e.into()),
            }
            let mut temp = OpenOptions::new().write(true).create_new(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(TEMP)?;
            image.write_png(&mut temp)?;
            temp.flush()?;
            temp.sync_all()?;
            fs::rename(TEMP, FILE)?;
        } else {
            match fs::remove_file(FILE) {
                Ok(()) => (),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(e) => return Err(e.into()),
            }
        }
        File::open(Path::new(DIRECTORY))?.sync_all()?;
        Ok(())
    })();
    if written.is_err() {
        let _ = fs::remove_file(TEMP);
    }
    let restored = skyward_vab::metadata_writable(false).context("restore wallpaper storage read-only");
    written?;
    restored
}

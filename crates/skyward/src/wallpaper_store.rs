//! Wallpaper persistence on /metadata, separate from the settings and the
//! saved networks: the picture chosen is decoded and scaled once, written
//! as a PNG, and read back at the next start without the source picture.

use anyhow::{Context, Result, ensure};
use skyward_ui::wallpaper::{MAX_FILE, Wallpaper};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

const DIRECTORY: &str = "/metadata/skyward";
const FILE: &str = "/metadata/skyward/wallpaper.png";
const TEMP: &str = "/metadata/skyward/wallpaper.png.new";

/// Read the wallpaper kept at the next start, or the built-in default one
/// when no picture is kept.
pub fn load(screen: (u32, u32)) -> Result<Wallpaper> {
    match fs::metadata(FILE) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Wallpaper::default_for(screen),
        Err(e) => Err(e).context("read saved wallpaper"),
        Ok(_) => read_image(Path::new(FILE), screen),
    }
}

/// Read one picture as a wallpaper for `screen`, bounded to a regular file
/// of at most MAX_FILE bytes and not following a link.
pub fn read_image(path: &Path, screen: (u32, u32)) -> Result<Wallpaper> {
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(path).context("open wallpaper")?;
    let metadata = file.metadata()?;
    ensure!(metadata.is_file() && metadata.len() <= MAX_FILE as u64, "wallpaper must be a bounded regular file");
    let mut bytes = Vec::new();
    file.take(MAX_FILE as u64 + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= MAX_FILE, "wallpaper too large");
    Wallpaper::decode(&bytes, screen)
}

/// Keep `source` as the wallpaper for `screen`, or with none remove the
/// saved wallpaper and restore the default background. The whole picture
/// is decoded before the last usable image is replaced; /metadata is
/// writable only while the file is written.
pub fn apply(source: Option<&Path>, screen: (u32, u32)) -> Result<Option<Wallpaper>> {
    let image = source.map(|path| read_image(path, screen)).transpose()?;
    skyward_vab::metadata_writable(true).context("make wallpaper storage writable")?;
    let wrote = (|| -> Result<()> {
        fs::create_dir_all(DIRECTORY)?;
        if let Some(image) = &image {
            let mut file = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .custom_flags(libc::O_NOFOLLOW)
                .open(TEMP)?;
            image.write_png(&mut file)?;
            file.flush()?;
            file.sync_all()?;
            fs::rename(TEMP, FILE)?;
        } else {
            match fs::remove_file(FILE) {
                Ok(()) => (),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(e) => return Err(e.into()),
            }
        }
        File::open(DIRECTORY)?.sync_all()?;
        Ok(())
    })();
    if wrote.is_err() {
        let _ = fs::remove_file(TEMP);
    }
    let restored = skyward_vab::metadata_writable(false).context("restore wallpaper storage read-only");
    wrote?;
    restored?;
    match image {
        Some(image) => Ok(Some(image)),
        None => Ok(Some(Wallpaper::default_for(screen)?)),
    }
}

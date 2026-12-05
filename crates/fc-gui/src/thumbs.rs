//! Screenshot thumbnails, decoded on a background thread.

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

pub struct Thumbnails {
    textures: HashMap<PathBuf, TextureHandle>,
    pending: HashSet<PathBuf>,
    failed: HashSet<PathBuf>,
    tx: Sender<PathBuf>,
    rx: Receiver<(PathBuf, Option<ColorImage>)>,
}

impl Default for Thumbnails {
    fn default() -> Self {
        Self::new()
    }
}

impl Thumbnails {
    pub fn new() -> Self {
        let (req_tx, req_rx) = channel::<PathBuf>();
        let (res_tx, res_rx) = channel();
        std::thread::Builder::new()
            .name("thumbnails".into())
            .spawn(move || {
                for path in req_rx {
                    let img = decode(&path);
                    if res_tx.send((path, img)).is_err() {
                        break;
                    }
                }
            })
            .ok();
        Self {
            textures: HashMap::new(),
            pending: HashSet::new(),
            failed: HashSet::new(),
            tx: req_tx,
            rx: res_rx,
        }
    }

    pub fn get(&self, path: &Path) -> Option<&TextureHandle> {
        self.textures.get(path)
    }

    pub fn request(&mut self, path: &Path) {
        if self.textures.contains_key(path)
            || self.pending.contains(path)
            || self.failed.contains(path)
        {
            return;
        }
        self.pending.insert(path.to_path_buf());
        let _ = self.tx.send(path.to_path_buf());
    }

    pub fn insert(&mut self, ctx: &egui::Context, path: PathBuf, image: ColorImage) {
        let tex = ctx.load_texture(path.to_string_lossy(), image, TextureOptions::LINEAR);
        self.textures.insert(path, tex);
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((path, img)) = self.rx.try_recv() {
            self.pending.remove(&path);
            match img {
                Some(img) => self.insert(ctx, path, img),
                None => {
                    self.failed.insert(path);
                }
            }
        }
        if !self.pending.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(80));
        }
    }
}

fn decode(path: &Path) -> Option<ColorImage> {
    // Opened without touching "last opened", so showing a thumbnail does not
    // make the file look recently used on the next scan.
    let file = fc_core::sys::open_quiet(path).ok()?;
    let img = image::ImageReader::new(std::io::BufReader::new(file))
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    let t = img.thumbnail(420, 420).to_rgba8();
    let size = [t.width() as usize, t.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, t.as_raw()))
}

//! The page stack, kept on disk while the app runs, so a crash or a window closed by mistake
//! loses nothing: the next start offers the pages again.
//!
//! A writer thread takes the stack as it is after each change and writes what is new: each
//! page image once as PNG, and a small manifest (order, resolution, brightness, contrast)
//! written whole and renamed into place, so a crash mid-write leaves the last good one. Files
//! no page uses any more are removed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;

use image::DynamicImage;
use serde::{Deserialize, Serialize};

const MANIFEST: &str = "session.json";

/// A page as the session keeps it.
#[derive(Clone)]
pub struct Page {
    pub id: u64,
    pub image: Arc<DynamicImage>,
    pub ink: f64,
    pub dpi: u32,
    pub brightness: i32,
    pub contrast: i32,
}

/// The stack at one moment.
#[derive(Clone, Default)]
pub struct Stack {
    pub pages: Vec<Page>,
    pub selected: Option<usize>,
    /// Changed since it was last saved as PDF (or sent on).
    pub unsaved: bool,
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    pages: Vec<ManifestPage>,
    selected: Option<usize>,
    unsaved: bool,
}

#[derive(Serialize, Deserialize)]
struct ManifestPage {
    file: String,
    id: u64,
    ink: f64,
    dpi: u32,
    brightness: i32,
    contrast: i32,
}

/// `~/.local/share/papercrab/session` (and the like on Windows and macOS).
pub fn default_dir() -> Option<PathBuf> {
    directories::BaseDirs::new().map(|b| {
        b.data_local_dir()
            .join(crate::config::APP_NAME)
            .join("session")
    })
}

/// The stack the last run left unsaved, if any. Pages whose image can't be read are left out.
pub fn load(dir: &Path) -> Option<Stack> {
    let manifest: Manifest =
        serde_json::from_str(&std::fs::read_to_string(dir.join(MANIFEST)).ok()?).ok()?;
    if !manifest.unsaved || manifest.pages.is_empty() {
        return None;
    }
    let pages: Vec<Page> = manifest
        .pages
        .into_iter()
        .filter_map(|p| {
            let image = image::open(dir.join(&p.file)).ok()?;
            Some(Page {
                id: p.id,
                image: Arc::new(image),
                ink: p.ink,
                dpi: p.dpi,
                brightness: p.brightness,
                contrast: p.contrast,
            })
        })
        .collect();
    (!pages.is_empty()).then(|| Stack {
        selected: manifest.selected.filter(|&s| s < pages.len()),
        pages,
        unsaved: true,
    })
}

/// Removes what the session holds.
pub fn clear(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir);
}

/// Writes each stack it is given to `dir`, in the background.
pub struct Writer {
    send: Option<Sender<Stack>>,
    thread: Option<JoinHandle<()>>,
}

impl Writer {
    pub fn start(dir: PathBuf) -> Self {
        let (send, stacks) = channel::<Stack>();
        let thread = std::thread::spawn(move || {
            // Images already on disk, held by the Arc so its address can't be reused for
            // another image while it is a key here.
            let mut written: HashMap<usize, (Arc<DynamicImage>, String)> = HashMap::new();
            let mut next_file = 0u64;
            while let Ok(mut stack) = stacks.recv() {
                // Only the newest matters when several came in meanwhile.
                while let Ok(newer) = stacks.try_recv() {
                    stack = newer;
                }
                if let Err(error) = write(&dir, &stack, &mut written, &mut next_file) {
                    eprintln!("papercrab: could not keep the pages on disk: {error}");
                }
            }
        });
        Self {
            send: Some(send),
            thread: Some(thread),
        }
    }

    pub fn save(&self, stack: Stack) {
        if let Some(send) = &self.send {
            let _ = send.send(stack);
        }
    }

    /// Waits until everything given has been written, for a clean exit.
    pub fn finish(mut self) {
        drop(self.send.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn write(
    dir: &Path,
    stack: &Stack,
    written: &mut HashMap<usize, (Arc<DynamicImage>, String)>,
    next_file: &mut u64,
) -> std::io::Result<()> {
    if stack.pages.is_empty() {
        written.clear();
        clear(dir);
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    let mut pages = Vec::with_capacity(stack.pages.len());
    for page in &stack.pages {
        let key = Arc::as_ptr(&page.image) as usize;
        let file = match written.get(&key) {
            Some((_, file)) => file.clone(),
            None => {
                *next_file += 1;
                let file = format!("page-{}-{}.png", page.id, next_file);
                page.image
                    .save(dir.join(&file))
                    .map_err(|e| std::io::Error::other(e.to_string()))?;
                written.insert(key, (page.image.clone(), file.clone()));
                file
            }
        };
        pages.push(ManifestPage {
            file,
            id: page.id,
            ink: page.ink,
            dpi: page.dpi,
            brightness: page.brightness,
            contrast: page.contrast,
        });
    }
    let manifest = Manifest {
        pages,
        selected: stack.selected,
        unsaved: stack.unsaved,
    };
    let temp = dir.join(format!("{MANIFEST}.new"));
    std::fs::write(&temp, serde_json::to_vec(&manifest)?)?;
    std::fs::rename(&temp, dir.join(MANIFEST))?;

    // Images no page uses any more.
    let used: Vec<&str> = manifest.pages.iter().map(|p| p.file.as_str()).collect();
    written.retain(|_, (_, file)| used.contains(&file.as_str()));
    for entry in std::fs::read_dir(dir)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".png") && !used.contains(&name.as_str()) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(id: u64, gray: u8) -> Page {
        Page {
            id,
            image: Arc::new(DynamicImage::ImageLuma8(image::GrayImage::from_pixel(
                20,
                30,
                image::Luma([gray]),
            ))),
            ink: gray as f64 / 255.0,
            dpi: 300,
            brightness: id as i32,
            contrast: -(id as i32),
        }
    }

    fn pngs(dir: &Path) -> usize {
        std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "png"))
            .count()
    }

    #[test]
    fn an_unsaved_stack_comes_back_as_it_was() {
        let dir = crate::scanner::scan::make_temp_dir()
            .unwrap()
            .join("session");
        let (a, b, c) = (page(1, 10), page(2, 120), page(3, 250));
        let writer = Writer::start(dir.clone());
        writer.save(Stack {
            pages: vec![a.clone(), b.clone(), c.clone()],
            selected: Some(1),
            unsaved: true,
        });
        // Reordered, one deleted, one turned (a new image): only that one is written again.
        let turned = Page {
            image: Arc::new(c.image.rotate90()),
            ..c.clone()
        };
        writer.save(Stack {
            pages: vec![turned, a.clone()],
            selected: Some(0),
            unsaved: true,
        });
        writer.finish();
        assert_eq!(
            pngs(&dir),
            2,
            "the deleted and the old turned image are gone"
        );

        let back = load(&dir).expect("offered again");
        assert_eq!(back.selected, Some(0));
        let ids: Vec<u64> = back.pages.iter().map(|p| p.id).collect();
        assert_eq!(ids, vec![3, 1]);
        assert_eq!(back.pages[0].image.width(), 30, "turned");
        assert_eq!(back.pages[0].brightness, 3);
        assert_eq!(back.pages[1].image.to_luma8(), a.image.to_luma8());
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn a_saved_or_empty_stack_is_not_offered() {
        let dir = crate::scanner::scan::make_temp_dir()
            .unwrap()
            .join("session");
        let writer = Writer::start(dir.clone());
        writer.save(Stack {
            pages: vec![page(1, 10)],
            selected: None,
            unsaved: false,
        });
        writer.finish();
        assert!(load(&dir).is_none(), "saved as PDF");

        let writer = Writer::start(dir.clone());
        writer.save(Stack {
            pages: vec![page(1, 10)],
            selected: None,
            unsaved: true,
        });
        writer.save(Stack::default());
        writer.finish();
        assert!(load(&dir).is_none(), "emptied");
        assert!(!dir.exists(), "nothing left behind");
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn a_broken_session_is_no_session() {
        let dir = crate::scanner::scan::make_temp_dir().unwrap();
        assert!(load(&dir).is_none(), "none there");
        std::fs::write(dir.join(MANIFEST), b"{ half a file").unwrap();
        assert!(load(&dir).is_none(), "cut off");
        let _ = std::fs::remove_dir_all(dir);
    }
}

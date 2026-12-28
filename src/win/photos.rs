//! The slideshow. Files are opened with the Windows imaging component, which
//! shrinks large photos cheaply and reads every format the PC has a codec for.

use super::{Courier, Update};
use nthing::photo::{cover, exif_orientation, find, shuffle, upright};
use nthing::widgets::Photo;
use std::fs::File;
use std::io::Read;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tiny_skia::Pixmap;
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::core::{HSTRING, Result};

const INTERVAL: Duration = Duration::from_secs(60);
/// Give up after this many files in a row that cannot be opened.
const MAX_FAILURES: usize = 20;

pub enum Request {
    /// `None` stops the slideshow.
    Folder(Option<PathBuf>),
    /// Side length of the widget in device pixels.
    Size(u32),
    Next,
}

pub fn start(courier: Courier) -> Sender<Request> {
    let (sender, receiver) = channel();
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let factory = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) };
        if let Ok(factory) = factory {
            Slideshow { factory, courier, folder: None, photos: vec![], next: 0, side: 0 }.run(&receiver);
        }
    });
    sender
}

struct Slideshow {
    factory: IWICImagingFactory,
    courier: Courier,
    folder: Option<PathBuf>,
    photos: Vec<PathBuf>,
    /// Index of the photo after the one on screen.
    next: usize,
    side: u32,
}

impl Slideshow {
    fn run(mut self, inbox: &Receiver<Request>) {
        loop {
            match inbox.recv_timeout(INTERVAL) {
                Ok(Request::Folder(folder)) if folder != self.folder => {
                    self.courier.send(Update::Photo(if folder.is_some() { Photo::Loading } else { Photo::NoFolder }));
                    self.folder = folder;
                    self.photos.clear();
                    self.next = 0;
                    self.show_next();
                }
                Ok(Request::Size(side)) if side != self.side => {
                    self.side = side;
                    // The same photo again, sharp at the new size.
                    self.next = self.next.saturating_sub(1);
                    self.show_next();
                }
                Ok(Request::Next) | Err(RecvTimeoutError::Timeout) => self.show_next(),
                Ok(_) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn show_next(&mut self) {
        let Some(folder) = self.folder.clone().filter(|_| self.side > 0) else { return };
        for _ in 0..MAX_FAILURES {
            if self.next >= self.photos.len() {
                // Start of a round: look again, so new photos join in.
                let last = self.photos.pop();
                self.photos = find(&folder, |entry| entry.metadata().is_ok_and(|m| is_on_this_pc(m.file_attributes())));
                let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
                shuffle(&mut self.photos, time.as_nanos() as u64);
                self.next = 0;
                // Do not open the round with the photo that ended the last one.
                if self.photos.len() > 1 && self.photos.first() == last.as_ref() {
                    self.photos.rotate_left(1);
                }
            }
            let Some(path) = self.photos.get(self.next) else { break };
            self.next += 1;
            if let Ok(Some(picture)) = self.open(path) {
                return self.courier.send(Update::Photo(Photo::Picture(Arc::new(picture))));
            }
        }
        self.courier.send(Update::Photo(Photo::Nothing));
    }

    fn open(&self, path: &Path) -> Result<Option<Pixmap>> {
        let side = self.side;
        unsafe {
            let file = HSTRING::from(path);
            let decoder =
                self.factory.CreateDecoderFromFilename(&file, None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
            let frame = decoder.GetFrame(0)?;
            let (mut width, mut height) = (0, 0);
            frame.GetSize(&mut width, &mut height)?;

            let (w, h) = cover(width, height, side);
            let scaled = self.factory.CreateBitmapScaler()?;
            scaled.Initialize(&frame, w, h, WICBitmapInterpolationModeFant)?;
            let middle = WICRect {
                X: ((w - side) / 2) as i32,
                Y: ((h - side) / 2) as i32,
                Width: side as i32,
                Height: side as i32,
            };
            let cropped = self.factory.CreateBitmapClipper()?;
            cropped.Initialize(&scaled, &middle)?;
            let converted = self.factory.CreateFormatConverter()?;
            converted.Initialize(
                &cropped,
                &GUID_WICPixelFormat32bppPRGBA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;
            let mut pixels = vec![0; (side * side * 4) as usize];
            converted.CopyPixels(std::ptr::null(), side * 4, &mut pixels)?;

            Ok(upright(&pixels, side, orientation(path).unwrap_or(1)))
        }
    }
}

/// Only JPEG files need this: Windows turns HEIC photos upright by itself.
fn orientation(path: &Path) -> Option<u16> {
    // The tag is in the first 64 KB segment, or right after a small one.
    let mut start = vec![];
    File::open(path).ok()?.take(128 * 1024).read_to_end(&mut start).ok()?;
    exif_orientation(&start)
}

/// False for OneDrive files that are only in the cloud: opening one would
/// download it, and a slideshow would end up fetching the whole collection.
fn is_on_this_pc(attributes: u32) -> bool {
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_OPEN: u32 = 0x4_0000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
    attributes & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) == 0
}

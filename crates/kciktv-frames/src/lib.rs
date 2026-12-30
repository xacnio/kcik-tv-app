//! CPU-side frames passed from the decoder to the renderer where a GPU texture cannot be shared.
//! Frames are looked up by id and live while any writer or reader holds them.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);
static FRAMES: Mutex<Option<HashMap<u64, Weak<Frame>>>> = Mutex::new(None);

/// A BGRA picture, rows packed `width * 4` bytes apart.
pub struct Frame {
    pub id: u64,
    pub width: u32,
    pub height: u32,
    pixels: Mutex<Vec<u8>>,
    /// Bumped on every write so readers upload only changed pictures.
    version: AtomicU64,
}

impl Frame {
    /// A black frame, registered under a new id.
    pub fn create(width: u32, height: u32) -> Arc<Frame> {
        let mut pixels = vec![0u8; width as usize * height as usize * 4];
        pixels.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
        let frame = Arc::new(Frame {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            width,
            height,
            pixels: Mutex::new(pixels),
            version: AtomicU64::new(1),
        });
        let mut frames = FRAMES.lock().unwrap_or_else(|e| e.into_inner());
        let frames = frames.get_or_insert_with(HashMap::new);
        frames.retain(|_, f| f.strong_count() > 0);
        frames.insert(frame.id, Arc::downgrade(&frame));
        frame
    }

    /// The frame with `id`, while anyone still holds it.
    pub fn find(id: u64) -> Option<Arc<Frame>> {
        FRAMES.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.get(&id)?.upgrade()
    }

    /// Runs `write` on the pixels and marks the frame new.
    pub fn write<T>(&self, write: impl FnOnce(&mut [u8]) -> T) -> T {
        let mut pixels = self.pixels();
        let result = write(&mut pixels);
        self.version.fetch_add(1, Ordering::Release);
        result
    }

    /// Locks the pixels until the guard is dropped.
    pub fn pixels(&self) -> MutexGuard<'_, Vec<u8>> {
        self.pixels.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn version(&self) -> u64 {
        self.version.load(Ordering::Acquire)
    }

    /// Snapshot copy under a new id.
    pub fn copy(&self) -> Arc<Frame> {
        let copy = Frame::create(self.width, self.height);
        copy.write(|into| into.copy_from_slice(&self.pixels()));
        copy
    }
}

#[cfg(test)]
mod tests {
    use super::Frame;

    #[test]
    fn a_frame_is_found_while_held() {
        let frame = Frame::create(2, 1);
        let id = frame.id;
        assert!(Frame::find(id).is_some());
        let before = frame.version();
        frame.write(|p| p[0] = 9);
        assert!(frame.version() > before);
        assert_eq!(frame.copy().pixels()[0], 9);
        drop(frame);
        assert!(Frame::find(id).is_none());
    }
}

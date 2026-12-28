// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Shared WASAPI packet reader. Audio never leaves the worker thread.

use crate::pcm::Format;
use windows::{
    Win32::{
        Foundation::E_UNEXPECTED,
        Media::Audio::{AUDCLNT_BUFFERFLAGS_SILENT, IAudioCaptureClient, IAudioClient},
    },
    core::Result,
};

// A delayed poll can drain several packets. Preserve the loudest for the
// display, but never confirm a trigger on an old click followed by silence.
#[derive(Clone, Copy, Debug)]
pub struct Reading {
    pub latest: f32,
    pub peak: f32,
}

impl Reading {
    pub fn single(value: f32) -> Self {
        Self {
            latest: value,
            peak: value,
        }
    }

    fn push(&mut self, value: f32) {
        self.latest = value;
        self.peak = self.peak.max(value);
    }
}

pub struct Stream {
    capture: IAudioCaptureClient,
    client: IAudioClient,
    format: Format,
}

impl Stream {
    pub fn start(client: IAudioClient, format: Format) -> Result<Self> {
        // SAFETY: The worker initialized this shared-mode capture client.
        unsafe {
            let capture = client.GetService()?;
            client.Start()?;
            Ok(Self {
                capture,
                client,
                format,
            })
        }
    }

    pub fn read(&self) -> Result<Option<Reading>> {
        let mut batch = None;
        // Bound the work even if a driver keeps delivering more packets.
        for _ in 0..32 {
            let mut data = std::ptr::null_mut();
            let (mut frames, mut flags) = (0, 0);
            // SAFETY: One reader on this thread. Borrow only the frames Windows
            // supplies, never dereference a silent packet, release every nonempty
            // buffer on this thread before propagating a decoding error.
            unsafe {
                if self.capture.GetNextPacketSize()? == 0 {
                    break;
                }
                self.capture
                    .GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                if frames == 0 {
                    break;
                }
                let len = (frames as usize).checked_mul(self.format.block_align());
                let value = if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                    Some(0.0)
                } else if let Some(len) =
                    len.filter(|&len| len <= isize::MAX as usize && !data.is_null())
                {
                    self.format.peak(std::slice::from_raw_parts(data, len))
                } else {
                    None
                };
                self.capture.ReleaseBuffer(frames)?;
                let value = value.ok_or(E_UNEXPECTED)?;
                batch
                    .get_or_insert_with(|| Reading::single(value))
                    .push(value);
            }
        }
        Ok(batch)
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: A Stream is constructed only after Start succeeds.
        let _ = unsafe { self.client.Stop() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_in_a_backlog_is_visible_but_the_latest_packet_is_quiet() {
        let mut batch = Reading::single(0.1);
        batch.push(0.9);
        batch.push(0.0);
        assert_eq!(batch.peak, 0.9);
        assert_eq!(batch.latest, 0.0);
    }
}

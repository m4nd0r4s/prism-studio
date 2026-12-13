//! The picture's way out of the GPU, without waiting for the main world (I3b).
//!
//! `embed::capture` (main world, `Last`) only *asks*: it queues a [`Request`]. In the render
//! world, right after the frame's commands were submitted ([`RenderSystems::Cleanup`]),
//! [`stream`] copies the offscreen picture into a buffer, submits that and maps it; a small thread
//! waits for the GPU (`Device::poll` with the submission's index) and, when the copy is done,
//! writes the pixels into the ring from the mapping callback. So the picture is in the ring about
//! when the GPU finished it: Bevy's own `Readback` instead hands the result to the main world at
//! the *next* extract, which is two frames of delay.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{
    Buffer, BufferDescriptor, BufferUsages, CommandEncoderDescriptor, MapMode, PollType,
    TexelCopyBufferInfo, TexelCopyBufferLayout,
};
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bevy::render::texture::GpuImage;
use prism_slp::frames::{FrameMeta, PixelFormat, Ring};

use crate::embed::write_frame;
use crate::headless::RenderVirtualSurface;

/// A picture the main world wants.
pub(crate) struct Request {
    pub ring: Arc<Ring>,
    pub meta: FrameMeta,
    pub in_flight: Arc<AtomicU32>,
}

static REQUESTS: Mutex<Vec<Request>> = Mutex::new(Vec::new());
/// Buffers a finished read gives back (all of one size at a time).
static POOL: Mutex<Vec<Buffer>> = Mutex::new(Vec::new());

pub(crate) fn request(r: Request) {
    REQUESTS.lock().unwrap_or_else(|e| e.into_inner()).push(r);
}

/// What the waiting thread is told: wait for this submission (the closure holds its index).
type Wait = Box<dyn FnOnce(&RenderDevice) + Send>;

/// The thread that waits for the GPU.
pub(crate) struct Waiter(Sender<Wait>);

/// Render world, `Render`, after the frame was submitted.
pub(crate) fn stream(
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    images: Res<RenderAssets<GpuImage>>,
    surface: Option<Res<RenderVirtualSurface>>,
    mut waiter: Local<Option<Waiter>>,
) {
    let requests: Vec<Request> =
        std::mem::take(&mut *REQUESTS.lock().unwrap_or_else(|e| e.into_inner()));
    if requests.is_empty() {
        return;
    }
    let gpu = surface.and_then(|s| images.get(&s.0));
    let Some(gpu) = gpu else {
        for r in requests {
            r.in_flight.fetch_sub(1, Ordering::SeqCst);
        }
        return;
    };
    let size = gpu.texture_descriptor.size;
    let stride = RenderDevice::align_copy_bytes_per_row(size.width as usize * 4);
    let bytes = (stride * size.height as usize) as u64;
    let waiter = waiter.get_or_insert_with(|| {
        let (tx, rx) = mpsc::channel::<Wait>();
        let device = device.clone();
        std::thread::Builder::new()
            .name("prism-frame-wait".into())
            .spawn(move || {
                while let Ok(wait) = rx.recv() {
                    wait(&device);
                }
            })
            .ok();
        Waiter(tx)
    });
    // only the newest picture is worth reading; the others would be the same frame
    let mut requests = requests;
    let newest = requests.pop().expect("not empty");
    for r in requests {
        r.in_flight.fetch_sub(1, Ordering::SeqCst);
    }
    let buffer = {
        let mut pool = POOL.lock().unwrap_or_else(|e| e.into_inner());
        pool.retain(|b| b.size() == bytes);
        pool.pop()
    }
    .unwrap_or_else(|| {
        device.create_buffer(&BufferDescriptor {
            label: Some("prism frame stream"),
            size: bytes,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        })
    });
    let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("prism frame stream"),
    });
    encoder.copy_texture_to_buffer(
        gpu.texture.as_image_copy(),
        TexelCopyBufferInfo {
            buffer: &buffer,
            layout: TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(stride as u32),
                rows_per_image: None,
            },
        },
        size,
    );
    let index = queue.submit([encoder.finish()]);
    let (sw, sh) = (size.width, size.height);
    let held = buffer.clone();
    buffer.slice(..).map_async(MapMode::Read, move |result| {
        if result.is_ok() {
            {
                let range = held.slice(..).get_mapped_range().expect("mapped");
                write_frame(
                    &newest.ring,
                    &range,
                    sw,
                    sh,
                    stride,
                    PixelFormat::Bgra8,
                    newest.meta,
                );
            }
            held.unmap();
            POOL.lock().unwrap_or_else(|e| e.into_inner()).push(held);
        }
        newest.in_flight.fetch_sub(1, Ordering::SeqCst);
    });
    let _ = waiter.0.send(Box::new(move |device: &RenderDevice| {
        let _ = device.poll(PollType::Wait {
            submission_index: Some(index),
            timeout: Some(Duration::from_secs(2)),
        });
    }));
}

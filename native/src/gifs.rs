use std::cell::RefCell;
use std::io::{Cursor, Read};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use gif::{ColorOutput, DecodeOptions, Decoder, DisposalMethod, MemoryLimit, Repeat};
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};

use crate::state::state;
use crate::{Moving, images};

const BIGGEST: usize = 64 << 20;

pub fn is_gif(bytes: &[u8]) -> bool {
    bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")
}

struct Film<R: Read> {
    decoder: Decoder<R>,
    size: (usize, usize),
    pixels: Vec<u8>,
    under: Vec<u8>,
    last: (DisposalMethod, [usize; 4]),
}

impl<R: Read> Film<R> {
    fn new(from: R) -> Option<Film<R>> {
        let mut options = DecodeOptions::new();
        options.set_color_output(ColorOutput::RGBA);
        options.set_memory_limit(MemoryLimit::Bytes((BIGGEST as u64).try_into().ok()?));
        let decoder = options.read_info(from).ok()?;
        let size = (usize::from(decoder.width()), usize::from(decoder.height()));
        let bytes = size.0 * size.1 * 4;
        (bytes > 0 && bytes <= BIGGEST).then(|| Film {
            decoder,
            size,
            pixels: vec![0; bytes],
            under: Vec::new(),
            last: (DisposalMethod::Keep, [0; 4]),
        })
    }

    fn next(&mut self) -> Option<(SharedPixelBuffer<Rgba8Pixel>, Duration)> {
        let wide = self.size.0;
        let (how, [x, y, w, h]) = self.last;
        match how {
            DisposalMethod::Background => (y..y + h)
                .for_each(|r| self.pixels[(r * wide + x) * 4..(r * wide + x + w) * 4].fill(0)),
            DisposalMethod::Previous => self.pixels.copy_from_slice(&self.under),
            _ => {}
        }
        let frame = self.decoder.read_next_frame().ok()??;
        let [x, y, w, h] = [frame.left, frame.top, frame.width, frame.height].map(usize::from);
        if frame.dispose == DisposalMethod::Previous {
            self.under.clone_from(&self.pixels);
        }
        let (x, y) = (x.min(wide), y.min(self.size.1));
        let (across, down) = (w.min(wide - x), h.min(self.size.1 - y));
        for r in 0..down {
            let to = &mut self.pixels[((y + r) * wide + x) * 4..][..across * 4];
            for (to, from) in to
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(frame.buffer[r * w * 4..].as_chunks::<4>().0)
            {
                if from[3] > 0 {
                    to.copy_from_slice(from);
                }
            }
        }
        self.last = (frame.dispose, [x, y, across, down]);
        let stays = Duration::from_millis(if frame.delay <= 1 {
            100
        } else {
            u64::from(frame.delay) * 10
        });
        Some((
            SharedPixelBuffer::clone_from_slice(&self.pixels, wide as u32, self.size.1 as u32),
            stays,
        ))
    }
}

pub fn first_frame(bytes: &[u8]) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    Film::new(Cursor::new(bytes))?.next().map(|(p, _)| p)
}

thread_local!(static ON: RefCell<String> = const { RefCell::new(String::new()) });

static TURN: AtomicU64 = AtomicU64::new(0);

fn play(url: &str, turn: u64) {
    let Some(bytes) = images::read(url).filter(|b| is_gif(b)) else {
        return;
    };
    let mut rounds = 0;
    loop {
        let Some(mut film) = Film::new(Cursor::new(&bytes[..])) else {
            return;
        };
        let mut frames = 0;
        while let Some((pixels, stays)) = film.next() {
            frames += 1;
            let url = url.to_string();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(s) = state().filter(|_| TURN.load(Ordering::Relaxed) == turn) {
                    let ui = s.ui.global::<Moving>();
                    ui.set_frame(Image::from_rgba8(pixels));
                    ui.set_url(url.into());
                }
            });
            std::thread::sleep(stays);
            if TURN.load(Ordering::Relaxed) != turn {
                return;
            }
        }
        rounds += 1;
        if frames < 2 || matches!(film.decoder.repeat(), Repeat::Finite(n) if rounds > u32::from(n))
        {
            return;
        }
    }
}

pub fn connect(ui: &crate::App) {
    let moving = ui.global::<Moving>();
    moving.on_over(|url| {
        let turn = TURN.fetch_add(1, Ordering::Relaxed) + 1;
        ON.set(url.to_string());
        std::thread::spawn(move || play(&url, turn));
    });
    moving.on_out(|url| {
        if ON.with_borrow(|on| *on != url.as_str()) {
            return;
        }
        TURN.fetch_add(1, Ordering::Relaxed);
        if let Some(s) = state() {
            let ui = s.ui.global::<Moving>();
            ui.set_url("".into());
            ui.set_frame(Image::default());
        }
    });
}

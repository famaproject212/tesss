//! Export: render di thread job, encode di thread penulis (pipeline 2 tahap, antrean terbatas ⇒ memori terkontrol).
//! Encoder dibungkus trait `FrameSink` — ganti FFmpeg dengan libav/VideoToolbox/MediaCodec tanpa menyentuh pipeline.
use crate::{
    model::Project,
    render::{render_frame, Providers, RenderOptions},
};
use serde::{Deserialize, Serialize};
use std::{
    io::{self, Read, Write},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc::sync_channel,
        Arc, Mutex,
    },
    thread,
};

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Codec {
    H264 {
        crf: u8,
        /// Opsional: `"ultrafast"`, `"fast"`, `"medium"`, `"slow"`. Default `"medium"`.
        #[serde(default)]
        preset: Option<String>,
    },
    ProRes4444,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ExportSpec {
    pub width: u32,
    pub height: u32,
    pub fps: f32,
    pub start_frame: u32,
    /// Eksklusif.
    pub end_frame: u32,
    pub output: String,
    pub codec: Codec,
}

impl ExportSpec {
    pub fn validate(&self) -> io::Result<()> {
        if self.width == 0 || self.height == 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "width and height must be > 0"));
        }
        if !self.fps.is_finite() || self.fps <= 0.0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "fps must be > 0"));
        }
        if self.end_frame <= self.start_frame {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "endFrame must be greater than startFrame"));
        }
        if self.output.trim().is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "output path must not be empty"));
        }
        if let Codec::H264 { crf, .. } = self.codec {
            if crf > 51 {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "H264 crf must be between 0 and 51"));
            }
        }
        Ok(())
    }

    pub fn expected_rgba_len(&self) -> Option<usize> {
        (self.width as usize)
            .checked_mul(self.height as usize)?
            .checked_mul(4)
    }
}

pub trait FrameSink: Send {
    fn begin(&mut self, spec: &ExportSpec) -> io::Result<()>;
    /// `rgba8` = sRGB 8-bit straight alpha, urut baris atas→bawah.
    fn write_frame(&mut self, index: u32, rgba8: &[u8]) -> io::Result<()>;
    fn finish(&mut self) -> io::Result<()>;
    fn abort(&mut self);
}

/// Pipa rawvideo ke proses `ffmpeg` (harus ada di PATH). Audio: roadmap (mux track audio terpisah).
#[derive(Default)]
pub struct FfmpegSink {
    child: Option<Child>,
    stdin: Option<ChildStdin>,
}

impl FfmpegSink {
    pub fn new() -> Self {
        Self::default()
    }

    /// Argumen ffmpeg: rawvideo dari stdin → codec pilihan → file output.
    fn args(spec: &ExportSpec) -> Vec<String> {
        let mut a: Vec<String> = ["-y", "-f", "rawvideo", "-pix_fmt", "rgba", "-s"]
            .map(String::from)
            .to_vec();
        a.push(format!("{}x{}", spec.width, spec.height));
        a.extend([
            "-r".into(),
            spec.fps.to_string(),
            "-i".into(),
            "-".into(),
            "-an".into(),
        ]);
        match &spec.codec {
            Codec::H264 { crf, preset } => {
                let preset_val = preset
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("medium");
                a.extend(
                    ["-c:v", "libx264", "-pix_fmt", "yuv420p", "-preset"]
                        .map(String::from),
                );
                a.push(preset_val.to_string());
                a.push("-crf".into());
                a.push(crf.to_string());
            }
            Codec::ProRes4444 => {
                a.extend(
                    ["-c:v", "prores_ks", "-profile:v", "4444", "-pix_fmt", "yuva444p10le"]
                        .map(String::from),
                );
            }
        }
        a.push(spec.output.clone());
        a
    }

    fn read_stderr_tail(child: &mut Child) -> String {
        let mut err = String::new();
        if let Some(mut stderr) = child.stderr.take() {
            let _ = stderr.read_to_string(&mut err);
        }
        let trimmed = err.trim();
        if trimmed.is_empty() {
            "ffmpeg exited with non-zero status".to_string()
        } else {
            // Ambil bagian akhir pesan agar tidak kepanjangan
            trimmed.chars().rev().take(400).collect::<String>().chars().rev().collect()
        }
    }
}

impl FrameSink for FfmpegSink {
    fn begin(&mut self, spec: &ExportSpec) -> io::Result<()> {
        let args = Self::args(spec);
        let mut child = Command::new("ffmpeg")
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        self.stdin = child.stdin.take();
        self.child = Some(child);
        Ok(())
    }

    fn write_frame(&mut self, _: u32, rgba8: &[u8]) -> io::Result<()> {
        self.stdin
            .as_mut()
            .ok_or_else(|| io::Error::new(io::ErrorKind::BrokenPipe, "ffmpeg not started"))?
            .write_all(rgba8)
    }

    fn finish(&mut self) -> io::Result<()> {
        // Tutup stdin lebih dulu agar FFmpeg menerima EOF dan menyelesaikan file output.
        drop(self.stdin.take());
        if let Some(mut c) = self.child.take() {
            let status = c.wait()?;
            if !status.success() {
                let detail = Self::read_stderr_tail(&mut c);
                return Err(io::Error::new(io::ErrorKind::Other, detail));
            }
        }
        Ok(())
    }

    fn abort(&mut self) {
        drop(self.stdin.take());
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "state", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ExportStatus {
    Running,
    Done,
    Cancelled,
    Failed { message: String },
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ExportProgress {
    pub written: u32,
    pub total: u32,
    pub status: ExportStatus,
}

pub struct ExportHandle {
    total: u32,
    written: Arc<AtomicU32>,
    cancel: Arc<AtomicBool>,
    status: Arc<Mutex<ExportStatus>>,
}

impl ExportHandle {
    pub fn progress(&self) -> ExportProgress {
        ExportProgress {
            written: self.written.load(Ordering::Relaxed),
            total: self.total,
            status: self.status.lock().unwrap().clone(),
        }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

struct FramePacket {
    index: u32,
    rgba8: Vec<u8>,
    /// Mengembalikan kapasitas `Vec<u8>` ke render thread agar tidak alokasi ulang tiap frame.
    recycle_tx: Option<std::sync::mpsc::SyncSender<Vec<u8>>>,
}

pub fn spawn_export(
    project: Arc<Project>,
    spec: ExportSpec,
    mut sink: Box<dyn FrameSink>,
    providers: Arc<Providers>,
) -> ExportHandle {
    let total = spec.end_frame.saturating_sub(spec.start_frame);
    let h = ExportHandle {
        total,
        written: Arc::new(AtomicU32::new(0)),
        cancel: Arc::new(AtomicBool::new(false)),
        status: Arc::new(Mutex::new(ExportStatus::Running)),
    };
    let (written, cancel, status) = (h.written.clone(), h.cancel.clone(), h.status.clone());

    thread::spawn(move || {
        let set = |s: ExportStatus| *status.lock().unwrap() = s;

        if let Err(e) = spec.validate() {
            return set(ExportStatus::Failed { message: e.to_string() });
        }
        let expected_len = match spec.expected_rgba_len() {
            Some(len) => len,
            None => {
                return set(ExportStatus::Failed {
                    message: "frame buffer size overflow".to_string(),
                });
            }
        };

        if let Err(e) = sink.begin(&spec) {
            return set(ExportStatus::Failed { message: e.to_string() });
        }

        // Kapasitas 3 = back-pressure agar memori terkontrol saat render lebih cepat dari encode.
        let (tx, rx) = sync_channel::<FramePacket>(3);
        let (recycle_tx, recycle_rx) = sync_channel::<Vec<u8>>(4);
        for _ in 0..4 {
            let _ = recycle_tx.try_send(Vec::with_capacity(expected_len));
        }

        let w2 = written.clone();
        let writer = thread::spawn(move || {
            let mut res = Ok(());
            for mut pkt in rx {
                if pkt.rgba8.len() != expected_len {
                    res = Err(format!(
                        "invalid frame buffer len: got {}, expected {}",
                        pkt.rgba8.len(),
                        expected_len
                    ));
                    break;
                }
                if let Err(e) = sink.write_frame(pkt.index, &pkt.rgba8) {
                    res = Err(e.to_string());
                    break;
                }
                w2.fetch_add(1, Ordering::Relaxed);
                if let Some(ret_tx) = pkt.recycle_tx.take() {
                    pkt.rgba8.clear();
                    let _ = ret_tx.try_send(pkt.rgba8);
                }
            }
            (sink, res)
        });

        let scale_x = spec.width as f32 / project.width.max(1) as f32;
        let scale_y = spec.height as f32 / project.height.max(1) as f32;
        let scale = scale_x.min(scale_y);

        for f in spec.start_frame..spec.end_frame {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let frame = render_frame(&project, f as f64, &providers, RenderOptions { scale });
            let mut buf = recycle_rx.try_recv().unwrap_or_else(|_| Vec::with_capacity(expected_len));
            buf.clear();
            buf.extend_from_slice(&frame.to_rgba8());

            let pkt = FramePacket {
                index: f - spec.start_frame,
                rgba8: buf,
                recycle_tx: Some(recycle_tx.clone()),
            };
            if tx.send(pkt).is_err() {
                break; // writer berhenti lebih awal (error atau channel ditutup)
            }
        }
        drop(tx);
        drop(recycle_tx);

        let (mut sink, res) = writer.join().expect("writer thread panicked");

        if cancel.load(Ordering::Relaxed) {
            sink.abort();
            set(ExportStatus::Cancelled);
        } else if let Err(message) = res {
            sink.abort();
            set(ExportStatus::Failed { message });
        } else {
            match sink.finish() {
                Ok(()) => set(ExportStatus::Done),
                Err(e) => set(ExportStatus::Failed { message: e.to_string() }),
            }
        }
    });
    h
}
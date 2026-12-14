// SPDX-License-Identifier: MIT OR Apache-2.0
//! Provides audio decoding and bus-based playback with silent simulation fallback.

use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use anyhow::{Context, Result};
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::codecs::CodecParameters;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

pub mod device;
pub use device::CpalBackend;

/// Samples advanced per poll step in simulation mode.
pub const POLL_CHUNK: usize = 4096;

#[derive(Debug, Clone)]
pub struct DecodedAudio {
    /// Interleaved samples normalized to `[-1.0, 1.0]`.
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    pub channels: u16,
}

impl DecodedAudio {
    pub fn len(&self) -> usize {
        self.samples.len()
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }
}

pub mod fixtures {
    pub const FIXTURE_OGG: &[u8] = include_bytes!("../fixtures/sine.ogg");
    pub const FIXTURE_MP3: &[u8] = include_bytes!("../fixtures/sine.mp3");
    pub const FIXTURE_FLAC: &[u8] = include_bytes!("../fixtures/sine.flac");
}

#[derive(Debug, Clone, Copy)]
pub struct BusState {
    pub volume: f32,
    pub muted: bool,
}

impl Default for BusState {
    fn default() -> Self {
        Self {
            volume: 1.0,
            muted: false,
        }
    }
}

impl BusState {
    pub fn effective_gain(self) -> f32 {
        if self.muted {
            0.0
        } else {
            self.volume.clamp(0.0, 1.0)
        }
    }
}

pub trait AudioBackend: Send {
    fn play(&mut self, audio: &DecodedAudio, volume: f32) -> u64;
    fn play_on_bus(&mut self, audio: &DecodedAudio, volume: f32, _bus_name: &str) -> u64 {
        self.play(audio, volume)
    }
    fn stop(&mut self, voice_id: u64);
    fn stop_bus(&mut self, _bus_name: &str) {}
    fn set_volume(&mut self, voice_id: u64, volume: f32);
    fn set_bus_state(&mut self, _bus_name: &str, _state: BusState) {}
    fn is_playing(&self, voice_id: u64) -> bool;
    fn poll(&mut self);
}

#[derive(Debug)]
struct Voice {
    len: usize,
    cursor: usize,
    volume: f32,
    bus: String,
}

#[derive(Debug, Default)]
pub struct WavBackend {
    next_id: u64,
    voices: HashMap<u64, Voice>,
}

impl WavBackend {
    pub fn new() -> Self {
        Self::default()
    }

    fn clamp_volume(volume: f32) -> f32 {
        volume.clamp(0.0, 1.0)
    }
}

impl AudioBackend for WavBackend {
    fn play(&mut self, audio: &DecodedAudio, volume: f32) -> u64 {
        self.play_on_bus(audio, volume, "master")
    }

    fn play_on_bus(&mut self, audio: &DecodedAudio, volume: f32, bus: &str) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.voices.insert(
            id,
            Voice {
                len: audio.len(),
                cursor: 0,
                volume: Self::clamp_volume(volume),
                bus: normalize_bus_name(bus).to_string(),
            },
        );
        id
    }

    fn stop(&mut self, id: u64) {
        self.voices.remove(&id);
    }

    fn stop_bus(&mut self, bus: &str) {
        let target = normalize_bus_name(bus);
        self.voices.retain(|_, v| v.bus != target);
    }

    fn set_volume(&mut self, id: u64, volume: f32) {
        if let Some(voice) = self.voices.get_mut(&id) {
            voice.volume = Self::clamp_volume(volume);
        }
    }

    fn is_playing(&self, id: u64) -> bool {
        self.voices.contains_key(&id)
    }

    fn poll(&mut self) {
        let finished: Vec<u64> = self
            .voices
            .iter_mut()
            .filter_map(|(id, voice)| {
                voice.cursor = (voice.cursor + POLL_CHUNK).min(voice.len);
                if voice.cursor >= voice.len {
                    Some(*id)
                } else {
                    None
                }
            })
            .collect();
        for id in finished {
            self.voices.remove(&id);
        }
    }
}

pub fn is_supported_audio_ext(extension: &str) -> bool {
    matches!(
        extension.to_ascii_lowercase().as_str(),
        "wav" | "ogg" | "mp3" | "flac"
    )
}

pub fn decode_audio(path: &Path) -> Result<DecodedAudio> {
    let source: Box<dyn symphonia::core::io::MediaSource> = if pite_core::vfs::strip_pack_rel(path)
        .is_some()
    {
        let bytes = pite_core::vfs::read_bytes(path)
            .with_context(|| format!("cannot open {}", path.display()))?;
        Box::new(std::io::Cursor::new(bytes))
    } else {
        let file = File::open(path).with_context(|| format!("cannot open {}", path.display()))?;
        Box::new(file)
    };
    let mss = MediaSourceStream::new(source, Default::default());

    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }

    let format_opts = FormatOptions::default();
    let metadata_opts = MetadataOptions::default();

    let mut format = symphonia::default::get_probe()
        .probe(&hint, mss, format_opts, metadata_opts)
        .with_context(|| format!("cannot probe audio format: {}", path.display()))?;

    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| anyhow::anyhow!("no audio track found in {}", path.display()))?;

    let track_id = track.id;
    let codec_params = match &track.codec_params {
        Some(CodecParameters::Audio(params)) => params,
        _ => anyhow::bail!(
            "audio track in {} has no audio codec parameters",
            path.display()
        ),
    };

    let decoder_opts = AudioDecoderOptions::default();
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(codec_params, &decoder_opts)
        .with_context(|| format!("cannot create audio decoder for {}", path.display()))?;

    let mut samples = Vec::new();
    let mut sample_rate = 0;
    let mut channels = 0;
    let mut byte_vec = Vec::new();

    loop {
        let packet = match format.next_packet() {
            Ok(Some(packet)) => packet,
            Ok(None) => break,
            Err(SymphoniaError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                break;
            }
            Err(SymphoniaError::ResetRequired) => continue,
            Err(e) => {
                return Err(anyhow::anyhow!(
                    "error reading audio stream {}: {e:#}",
                    path.display()
                ));
            }
        };

        if packet.track_id != track_id {
            continue;
        }

        match decoder.decode(&packet) {
            Ok(buf_ref) => {
                if sample_rate == 0 {
                    let spec = buf_ref.spec();
                    sample_rate = spec.rate();
                    channels = spec.channels().count() as u16;
                }

                byte_vec.clear();
                buf_ref.copy_bytes_to_vec_interleaved_as::<f32>(&mut byte_vec);
                for chunk in byte_vec.as_chunks::<4>().0 {
                    let sample = f32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
                    samples.push(sample);
                }
            }
            Err(SymphoniaError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                break;
            }
            Err(SymphoniaError::DecodeError(e)) => {
                tracing::warn!("decode warning in {}: {e}", path.display());
                continue;
            }
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(e) => {
                return Err(anyhow::anyhow!(
                    "error decoding audio packet in {}: {e:#}",
                    path.display()
                ));
            }
        }
    }

    if samples.is_empty() || sample_rate == 0 || channels == 0 {
        anyhow::bail!("{}: no audio samples decoded", path.display());
    }

    Ok(DecodedAudio {
        samples,
        sample_rate,
        channels,
    })
}

pub fn decode_wav(path: &Path) -> Result<DecodedAudio> {
    decode_audio(path)
}

pub struct AudioEngine {
    backend: Box<dyn AudioBackend>,
    project_dir: Option<PathBuf>,
    buses: HashMap<String, BusState>,
}

fn normalize_bus_name(bus: &str) -> &str {
    let trimmed = bus.trim();
    if trimmed.is_empty() {
        "master"
    } else {
        trimmed
    }
}

fn default_backend() -> Box<dyn AudioBackend> {
    match CpalBackend::new() {
        Ok(device) => {
            tracing::info!("audio: playing through the default output device");
            Box::new(device)
        }
        Err(e) => {
            tracing::warn!("audio: no output device ({e:#}); simulating playback");
            Box::new(WavBackend::new())
        }
    }
}

impl AudioEngine {
    fn new() -> Self {
        Self {
            backend: default_backend(),
            project_dir: None,
            buses: HashMap::new(),
        }
    }

    pub fn resolve(&self, asset_ref: &str) -> Result<PathBuf> {
        if asset_ref.starts_with("res://") {
            let root = match &self.project_dir {
                Some(dir) => dir.clone(),
                None => std::env::current_dir().context("cannot determine current directory")?,
            };
            pite_core::resolve_res_uri(&root, asset_ref).map_err(anyhow::Error::from)
        } else {
            let path = PathBuf::from(asset_ref);
            if path.is_absolute() {
                Ok(path)
            } else {
                Ok(std::env::current_dir()
                    .context("cannot determine current directory")?
                    .join(path))
            }
        }
    }
}

static ENGINE: LazyLock<Mutex<AudioEngine>> = LazyLock::new(|| Mutex::new(AudioEngine::new()));

pub(crate) fn lock_or_recover<'a, T>(mutex: &'a Mutex<T>) -> std::sync::MutexGuard<'a, T> {
    mutex.lock().unwrap_or_else(|poisoned| {
        tracing::error!("audio mutex poisoned; recovering");
        poisoned.into_inner()
    })
}

pub fn set_backend(backend: Box<dyn AudioBackend>) {
    lock_or_recover(&ENGINE).backend = backend;
}

pub fn set_project_dir(project_dir: Option<PathBuf>) {
    lock_or_recover(&ENGINE).project_dir = project_dir;
}

pub fn decode_asset(asset_ref: &str) -> Result<(PathBuf, DecodedAudio)> {
    let engine = lock_or_recover(&ENGINE);
    let path = engine.resolve(asset_ref)?;
    drop(engine);
    if !pite_core::vfs::is_file(&path) {
        anyhow::bail!("audio asset not found: {}", path.display());
    }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if !is_supported_audio_ext(ext) {
        anyhow::bail!(
            "{}: only .wav, .ogg, .mp3, .flac supported, got .{ext}",
            path.display()
        );
    }
    let audio = decode_audio(&path)?;
    Ok((path, audio))
}

pub fn play_file(asset_ref: &str, volume: f32) -> Result<u64> {
    play_file_on_bus(asset_ref, volume, "master")
}

pub fn play_file_on_bus(asset_ref: &str, volume: f32, bus_name: &str) -> Result<u64> {
    let (_, audio) = decode_asset(asset_ref)?;
    let bus_name = normalize_bus_name(bus_name);
    let mut engine = lock_or_recover(&ENGINE);
    let state = *engine.buses.entry(bus_name.to_string()).or_default();
    engine.backend.set_bus_state(bus_name, state);
    Ok(engine.backend.play_on_bus(&audio, volume, bus_name))
}

fn update_bus_state(bus_name: &str, update: impl FnOnce(&mut BusState)) {
    let bus_name = normalize_bus_name(bus_name).to_string();
    let mut engine = lock_or_recover(&ENGINE);
    let state = {
        let entry = engine.buses.entry(bus_name.clone()).or_default();
        update(entry);
        *entry
    };
    engine.backend.set_bus_state(&bus_name, state);
}

/// Clamped to `0.0..=1.0`.
pub fn set_bus_volume(bus_name: &str, volume: f32) {
    update_bus_state(bus_name, |state| state.volume = volume.clamp(0.0, 1.0));
}

pub fn bus_volume(bus_name: &str) -> f32 {
    let bus_name = normalize_bus_name(bus_name);
    lock_or_recover(&ENGINE)
        .buses
        .get(bus_name)
        .map(|b| b.volume)
        .unwrap_or(1.0)
}

pub fn set_bus_muted(bus_name: &str, muted: bool) {
    update_bus_state(bus_name, |state| state.muted = muted);
}

pub fn is_bus_muted(bus_name: &str) -> bool {
    let bus_name = normalize_bus_name(bus_name);
    lock_or_recover(&ENGINE)
        .buses
        .get(bus_name)
        .map(|b| b.muted)
        .unwrap_or(false)
}

pub fn stop_bus(bus_name: &str) {
    let bus_name = normalize_bus_name(bus_name);
    lock_or_recover(&ENGINE).backend.stop_bus(bus_name);
}

pub fn stop_voice(voice_id: u64) {
    lock_or_recover(&ENGINE).backend.stop(voice_id);
}

pub fn set_voice_volume(voice_id: u64, volume: f32) {
    lock_or_recover(&ENGINE)
        .backend
        .set_volume(voice_id, volume);
}

pub fn voice_playing(voice_id: u64) -> bool {
    lock_or_recover(&ENGINE).backend.is_playing(voice_id)
}

pub fn poll_audio() {
    lock_or_recover(&ENGINE).backend.poll();
}

#[cfg(test)]
mod tests {
    use super::*;

    static SERIAL: Mutex<()> = Mutex::new(());

    struct MockBackend {
        pub plays: Vec<(usize, f32)>,
        pub stops: Vec<u64>,
        pub volumes: Vec<(u64, f32)>,
        pub live: HashMap<u64, bool>,
        next: u64,
    }

    impl MockBackend {
        fn new() -> Self {
            Self {
                plays: Vec::new(),
                stops: Vec::new(),
                volumes: Vec::new(),
                live: HashMap::new(),
                next: 0,
            }
        }
    }

    impl AudioBackend for MockBackend {
        fn play(&mut self, audio: &DecodedAudio, volume: f32) -> u64 {
            self.next += 1;
            self.plays.push((audio.len(), volume));
            self.live.insert(self.next, true);
            self.next
        }

        fn stop(&mut self, id: u64) {
            self.stops.push(id);
            self.live.remove(&id);
        }

        fn set_volume(&mut self, id: u64, volume: f32) {
            self.volumes.push((id, volume));
        }

        fn is_playing(&self, id: u64) -> bool {
            self.live.contains_key(&id)
        }

        fn poll(&mut self) {}
    }

    fn write_wav(path: &Path, samples: &[i16]) {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 22050,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(path, spec).unwrap();
        for sample in samples {
            writer.write_sample(*sample).unwrap();
        }
        writer.finalize().unwrap();
    }

    fn fixture_wav(tag: &str, len: usize) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("pite-aud-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("blip.wav");
        let samples: Vec<i16> = (0..len)
            .map(|i| (i as f64 * 0.1).sin() as i16 * 1000)
            .collect();
        write_wav(&path, &samples);
        (dir, path)
    }

    #[test]
    fn backend_voice_lifecycle() {
        let mut backend = WavBackend::new();
        let audio = DecodedAudio {
            samples: vec![0.0; POLL_CHUNK * 2 + 10],
            sample_rate: 22050,
            channels: 1,
        };
        let id = backend.play(&audio, 1.5);
        assert!(backend.is_playing(id));
        backend.set_volume(id, 2.0);
        backend.poll();
        assert!(backend.is_playing(id));
        backend.poll();
        assert!(backend.is_playing(id));
        backend.stop(id);
        assert!(!backend.is_playing(id));
        assert!(!backend.is_playing(999));
    }

    #[test]
    fn play_stop_state_through_mock() {
        let _guard = SERIAL.lock().unwrap();
        set_backend(Box::new(MockBackend::new()));
        let (dir, _) = fixture_wav("mock", 100);
        set_project_dir(Some(dir.clone()));
        let id = play_file("res://blip.wav", 0.8).unwrap();
        assert!(voice_playing(id));
        set_voice_volume(id, 0.5);
        stop_voice(id);
        assert!(!voice_playing(id));
        assert!(!voice_playing(4242));
        set_backend(Box::new(WavBackend::new()));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn missing_file_fails_loudly() {
        let _guard = SERIAL.lock().unwrap();
        set_backend(Box::new(MockBackend::new()));
        let dir = std::env::temp_dir().join(format!("pite-aud-missing-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        set_project_dir(Some(dir.clone()));
        let err = play_file("res://nope.wav", 1.0).unwrap_err();
        assert!(err.to_string().contains("not found"), "got: {err:#}");
        let err = play_file("res://", 1.0).unwrap_err();
        assert!(!err.to_string().is_empty());
        set_backend(Box::new(WavBackend::new()));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn unsupported_extension_fails_loudly() {
        let _guard = SERIAL.lock().unwrap();
        set_backend(Box::new(MockBackend::new()));
        let dir = std::env::temp_dir().join(format!("pite-aud-ext-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("song.aac"), b"AAC").unwrap();
        set_project_dir(Some(dir.clone()));
        let err = play_file("res://song.aac", 1.0).unwrap_err();
        assert!(
            err.to_string().contains("only .wav, .ogg, .mp3, .flac"),
            "got: {err:#}"
        );
        set_backend(Box::new(WavBackend::new()));
        std::fs::remove_dir_all(&dir).ok();
    }

    const FIXTURE_OGG: &[u8] = include_bytes!("../fixtures/sine.ogg");
    const FIXTURE_MP3: &[u8] = include_bytes!("../fixtures/sine.mp3");
    const FIXTURE_FLAC: &[u8] = include_bytes!("../fixtures/sine.flac");

    #[test]
    fn decode_and_play_multiformat() {
        let _guard = SERIAL.lock().unwrap();
        set_backend(Box::new(MockBackend::new()));
        let dir = std::env::temp_dir().join(format!("pite-aud-formats-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("tone.ogg"), FIXTURE_OGG).unwrap();
        std::fs::write(dir.join("tone.mp3"), FIXTURE_MP3).unwrap();
        std::fs::write(dir.join("tone.flac"), FIXTURE_FLAC).unwrap();
        set_project_dir(Some(dir.clone()));

        for (asset_ref, volume) in [
            ("res://tone.ogg", 0.7),
            ("res://tone.mp3", 0.8),
            ("res://tone.flac", 0.9),
        ] {
            let id = play_file(asset_ref, volume).unwrap();
            assert!(voice_playing(id));
            let (_, audio) = decode_asset(asset_ref).unwrap();
            assert!(!audio.is_empty());
            assert_eq!(audio.sample_rate, 44100);
        }

        set_backend(Box::new(WavBackend::new()));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn decode_wav_float_and_various_bitdepths() {
        let dir = std::env::temp_dir().join(format!("pite-aud-wav-depth-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("float.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 44100,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut writer = hound::WavWriter::create(&path, spec).unwrap();
        for i in 0..100 {
            writer.write_sample((i as f32 * 0.1).sin()).unwrap();
        }
        writer.finalize().unwrap();

        let decoded = decode_audio(&path).unwrap();
        assert_eq!(decoded.len(), 100);
        assert_eq!(decoded.sample_rate, 44100);
        assert_eq!(decoded.channels, 1);

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn decode_asset_reads_from_vfs_pack_root() {
        struct MemVfs(&'static [u8]);
        impl pite_core::vfs::VfsProvider for MemVfs {
            fn read_bytes(&self, rel_path: &str) -> Option<Vec<u8>> {
                (rel_path == "sfx/tone.ogg").then(|| self.0.to_vec())
            }
            fn exists(&self, rel_path: &str) -> bool {
                rel_path == "sfx/tone.ogg"
            }
        }

        let _guard = SERIAL.lock().unwrap();
        pite_core::vfs::set_vfs(Some(std::sync::Arc::new(MemVfs(FIXTURE_OGG))));
        set_project_dir(Some(pite_core::vfs::pack_root()));
        let result = decode_asset("res://sfx/tone.ogg");
        pite_core::vfs::set_vfs(None);
        set_project_dir(None);

        let (resolved, audio) = result.expect("decode_asset must read from active VFS");
        assert_eq!(resolved, pite_core::vfs::pack_root().join("sfx/tone.ogg"));
        assert!(!audio.is_empty());
        assert_eq!(audio.sample_rate, 44100);
    }
}

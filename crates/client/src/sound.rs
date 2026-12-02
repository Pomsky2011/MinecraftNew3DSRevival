//! Sound through the DSP (DESIGN.md §8.3). One thread owns everything `ndsp`: the game sends it
//! requests and never waits. Effects are DSPADPCM, read from `effects.bin` into a cache in linear
//! memory on first use, each on DSP channels of its own; when those run out, the rest are decoded
//! and mixed here into one more channel (`lcer_assets::mixer`), so as many can play as in Java.
//! Streamed sounds are Vorbis, decoded here a packet at a time.

use std::collections::HashMap;
use std::ffi::c_void;
use std::fs::{self, File};
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};

use ctru::linear::LinearAllocator;
use ctru_sys::{ndspAdpcmData, ndspWaveBuf};
use lcer_assets::mixer::{self, Listener, MAX_SOUNDS, Placement, Source, Voice, gains};
use lcer_assets::resample::DSP_RATE;
use lcer_assets::sound::{Bank, Clip, Effect, Picked};
use lcer_core::random::JavaRandom;
use lewton::inside_ogg::OggStreamReader;

use crate::data;

type Linear<T> = Vec<T, LinearAllocator>;

/// The DSP's channels, of 24: streams, then the software mix, then one effect channel each.
/// Streams: music, the underwater loop and a biome's loop.
const STREAMS: usize = 3;
/// Slots for held sounds: ones the game changes the volume of, stops, or asks after.
pub const HELD_SLOTS: usize = 8;
/// The music's slot.
pub const MUSIC: u8 = 7;
const SOFTWARE_CHANNEL: i32 = STREAMS as i32;
const FIRST_EFFECT_CHANNEL: usize = STREAMS + 1;
const CHANNELS: usize = 24;

/// Effects kept in memory; what's least recently used goes first.
const CACHE_BYTES: usize = 8 * 1024 * 1024;

/// Software mix blocks, stereo frames: about 31 ms each, three of them queued.
const MIX_FRAMES: usize = 1024;
const MIX_BLOCKS: usize = 3;
/// Stream blocks, frames: about 85 ms each at 48 kHz, four of them queued.
const STREAM_FRAMES: usize = 4096;
const STREAM_BLOCKS: usize = 4;

/// Core 3, not the client's: mixing mustn't take from the frame. Above the background work there.
const CORE: i32 = 3;
const PRIORITY: i32 = 0x28;
const STACK: usize = 256 * 1024;
/// Between looks at the buffers. Shorter than a Vorbis packet, far shorter than a mix block.
const NAP_NANOS: i64 = 2_000_000;

const TICKS_PER_SECOND: u64 = 268_111_856;

/// A sound held in a slot: whether it loops (streams only), and which request it answers.
#[derive(Clone, Copy)]
struct Held {
    slot: u8,
    looping: bool,
    sequence: u32,
    /// The event's own volume, which a new volume is multiplied by.
    scale: f32,
}

enum Command {
    SetVolume {
        slot: u8,
        volume: f32,
    },
    Stop {
        slot: u8,
    },
    Play {
        picked: Picked,
        volume: f32,
        pitch: f32,
        placement: Placement,
        held: Option<Held>,
    },
    Listener(Listener),
    StopAll,
    Quit,
}

/// What the thread reports, for the bottom screen.
#[derive(Default)]
struct Stats {
    effects: AtomicU32,
    mixed: AtomicU32,
    streams: AtomicU32,
    dropped: AtomicU32,
    underruns: AtomicU32,
    /// Of the audio thread's core, per mille, over the last second.
    load: AtomicU32,
    cached_kb: AtomicU32,
    /// A bit for each held slot with a sound playing.
    held: AtomicU32,
    /// For each held slot, the last request the thread has seen.
    seen: [AtomicU32; HELD_SLOTS],
}

/// A copy of `Stats`.
#[derive(Clone, Copy, Debug)]
pub struct Report {
    pub effects: u32,
    pub mixed: u32,
    pub streams: u32,
    pub dropped: u32,
    pub underruns: u32,
    pub load: u32,
    pub cached_kb: u32,
}

/// The game's end of it.
pub struct Sound {
    bank: Arc<Bank>,
    random: JavaRandom,
    send: Sender<Command>,
    stats: Arc<Stats>,
    thread: ctru_sys::Thread,
    /// For each held slot, the last request sent.
    sent: [u32; HELD_SLOTS],
}

impl Sound {
    pub fn start() -> Result<Self, String> {
        let path = format!("{}sounds.bin", data::root());
        let bytes = fs::read(&path).map_err(|e| format!("{path}: {e}"))?;
        let bank: Bank = postcard::from_bytes(&bytes).map_err(|e| format!("{path}: {e}"))?;
        let bank = Arc::new(bank);
        let path = format!("{}effects.bin", data::root());
        let effects = File::open(&path).map_err(|e| format!("{path}: {e}"))?;

        // SAFETY: a plain service call; undone by `ndspExit` in `drop` or below.
        let result = unsafe { ctru_sys::ndspInit() };
        if result < 0 {
            return Err(format!(
                "the DSP didn't start ({result:#x}); is sdmc:/3ds/dspfirm.cdc there?"
            ));
        }
        // SAFETY: the DSP is up.
        unsafe { ctru_sys::ndspSetOutputMode(ctru_sys::NDSP_OUTPUT_STEREO) };

        let (send, receive) = mpsc::channel();
        let stats = Arc::new(Stats::default());
        let engine = Box::into_raw(Box::new(Engine::new(
            bank.clone(),
            effects,
            receive,
            stats.clone(),
        )));
        // SAFETY: `run` takes the box back; if the thread can't be made, nothing else had it.
        let thread = unsafe {
            let thread =
                ctru_sys::threadCreate(Some(run), engine.cast(), STACK, PRIORITY, CORE, false);
            if thread.is_null() {
                drop(Box::from_raw(engine));
                ctru_sys::ndspExit();
                return Err("no sound thread".to_owned());
            }
            thread
        };
        // Java's sound manager takes its seed from the clock too.
        // SAFETY: a plain system call.
        let seed = unsafe { ctru_sys::osGetTime() } as i64;
        Ok(Self {
            bank,
            random: JavaRandom::new(seed),
            send,
            stats,
            thread,
            sent: [0; HELD_SLOTS],
        })
    }

    pub fn bank(&self) -> &Bank {
        &self.bank
    }

    /// What a sound's random numbers come from, for the callers that vary pitch.
    pub fn random(&mut self) -> &mut JavaRandom {
        &mut self.random
    }

    /// Plays a sound event. `volume` and `pitch` are the caller's, `SoundInstance`'s; the event's
    /// own are multiplied in. Unknown and empty events play nothing, as Java (it logs them).
    pub fn play(&mut self, event: &str, volume: f32, pitch: f32, position: Option<[f32; 3]>) {
        self.send_play(event, volume, pitch, position, None);
    }

    /// Plays a sound in a held slot, in place of what was there: the music, a loop. It plays
    /// everywhere (the game's relative sounds).
    pub fn play_held(&mut self, slot: u8, event: &str, volume: f32, pitch: f32, looping: bool) {
        let s = usize::from(slot);
        self.sent[s] = self.sent[s].wrapping_add(1);
        let held = Held {
            slot,
            looping,
            sequence: self.sent[s],
            scale: 1.0,
        };
        self.send_play(event, volume, pitch, None, Some(held));
    }

    /// A new volume for a held sound (as given to `play_held`).
    pub fn set_held_volume(&self, slot: u8, volume: f32) {
        let _ = self.send.send(Command::SetVolume { slot, volume });
    }

    pub fn stop_held(&self, slot: u8) {
        let _ = self.send.send(Command::Stop { slot });
    }

    /// Whether a held slot's sound is playing, or asked for and not yet started.
    pub fn held_playing(&self, slot: u8) -> bool {
        let s = usize::from(slot);
        let playing = self.stats.held.load(Ordering::Relaxed) >> slot & 1 != 0;
        playing || self.stats.seen[s].load(Ordering::Relaxed) != self.sent[s]
    }

    fn send_play(
        &mut self,
        event: &str,
        volume: f32,
        pitch: f32,
        position: Option<[f32; 3]>,
        held: Option<Held>,
    ) {
        let Some(index) = self.bank.find(event) else {
            if let Some(held) = held {
                // Nothing will play: the slot is answered at once.
                self.stats.seen[usize::from(held.slot)].store(held.sequence, Ordering::Relaxed);
            }
            return;
        };
        let Some(picked) = self.bank.pick(index, &mut self.random) else {
            if let Some(held) = held {
                self.stats.seen[usize::from(held.slot)].store(held.sequence, Ordering::Relaxed);
            }
            return;
        };
        let volume = volume * picked.volume;
        let held = held.map(|h| Held {
            scale: picked.volume,
            ..h
        });
        let placement = match position {
            Some(position) => Placement::At {
                position,
                reach: mixer::reach(volume, picked.attenuation_distance),
            },
            None => Placement::Everywhere,
        };
        let _ = self.send.send(Command::Play {
            picked,
            volume,
            pitch: mixer::final_pitch(pitch * picked.pitch),
            placement,
            held,
        });
    }

    pub fn set_listener(&self, listener: Listener) {
        let _ = self.send.send(Command::Listener(listener));
    }

    pub fn stop_all(&self) {
        let _ = self.send.send(Command::StopAll);
    }

    pub fn report(&self) -> Report {
        let get = |value: &AtomicU32| value.load(Ordering::Relaxed);
        Report {
            effects: get(&self.stats.effects),
            mixed: get(&self.stats.mixed),
            streams: get(&self.stats.streams),
            dropped: get(&self.stats.dropped),
            underruns: get(&self.stats.underruns),
            load: get(&self.stats.load),
            cached_kb: get(&self.stats.cached_kb),
        }
    }
}

impl Drop for Sound {
    fn drop(&mut self) {
        let _ = self.send.send(Command::Quit);
        // SAFETY: `thread` is ours, joined once, and the DSP goes down after its last user.
        unsafe {
            let _ = ctru_sys::threadJoin(self.thread, u64::MAX);
            ctru_sys::threadFree(self.thread);
            ctru_sys::ndspExit();
        }
    }
}

unsafe extern "C" fn run(engine: *mut c_void) {
    crate::crash::install_on_thread();
    // SAFETY: `Sound::start` hands over a box from `Box::into_raw`.
    let mut engine = unsafe { Box::from_raw(engine.cast::<Engine>()) };
    let mut window_start = now();
    let mut busy = 0u64;
    loop {
        let start = now();
        if !engine.step() {
            break;
        }
        let end = now();
        busy += end - start;
        if end - window_start >= TICKS_PER_SECOND {
            let load = busy * 1000 / (end - window_start);
            engine.stats.load.store(load as u32, Ordering::Relaxed);
            window_start = end;
            busy = 0;
        }
        // SAFETY: a plain system call.
        unsafe { ctru_sys::svcSleepThread(NAP_NANOS) };
    }
    engine.stop_all();
}

fn now() -> u64 {
    // SAFETY: a plain system call.
    unsafe { ctru_sys::svcGetSystemTick() }
}

/// A DSP buffer free for the taking.
fn finished(wave: &ndspWaveBuf) -> bool {
    // SAFETY: a valid reference; `status` changes behind our back, as `ndsp` works through it.
    let status = unsafe { ptr::read_volatile(&wave.status) };
    status == ctru_sys::NDSP_WBUF_FREE as u8 || status == ctru_sys::NDSP_WBUF_DONE as u8
}

fn empty_wave() -> ndspWaveBuf {
    // SAFETY: all of it is plain data, and all-zero is `NDSP_WBUF_FREE` with null pointers.
    unsafe { std::mem::zeroed() }
}

fn set_mix(channel: i32, [left, right]: [f32; 2]) {
    let mut mix = [0.0f32; 12];
    mix[0] = left;
    mix[1] = right;
    // SAFETY: `ndsp` copies the 12 floats it's given.
    unsafe { ctru_sys::ndspChnSetMix(channel, mix.as_mut_ptr()) };
}

/// Effects in linear memory, as `ndsp` needs them. One in use can't be evicted.
#[derive(Default)]
struct Cache {
    slots: HashMap<u32, Slot>,
    bytes: usize,
    clock: u64,
}

struct Slot {
    data: Linear<u8>,
    users: u32,
    used: u64,
}

impl Cache {
    fn evict(&mut self, wanted: usize) -> bool {
        while self.bytes + wanted > CACHE_BYTES {
            let oldest = self
                .slots
                .iter()
                .filter(|(_, slot)| slot.users == 0)
                .min_by_key(|(_, slot)| slot.used)
                .map(|(&clip, _)| clip);
            let Some(clip) = oldest else {
                return false;
            };
            if let Some(slot) = self.slots.remove(&clip) {
                self.bytes -= slot.data.len();
            }
        }
        true
    }

    /// Pins `clip`, reading it in if need be. False if there's no room, or it can't be read.
    fn acquire(&mut self, clip: u32, effect: &Effect, file: &mut File) -> bool {
        self.clock += 1;
        if let Some(slot) = self.slots.get_mut(&clip) {
            slot.users += 1;
            slot.used = self.clock;
            return true;
        }
        let size = effect.bytes();
        if !self.evict(size) {
            return false;
        }
        let mut data = Vec::new_in(LinearAllocator);
        if data.try_reserve_exact(size).is_err() {
            return false;
        }
        data.resize(size, 0);
        if file.seek(SeekFrom::Start(effect.offset.into())).is_err()
            || file.read_exact(&mut data).is_err()
        {
            return false;
        }
        // SAFETY: flushes memory we own, for the DSP to read.
        unsafe { ctru_sys::DSP_FlushDataCache(data.as_ptr().cast(), size as u32) };
        self.bytes += size;
        self.slots.insert(
            clip,
            Slot {
                data,
                users: 1,
                used: self.clock,
            },
        );
        true
    }

    fn release(&mut self, clip: u32) {
        if let Some(slot) = self.slots.get_mut(&clip) {
            slot.users -= 1;
        }
    }
}

/// An effect's own state for one DSP channel. Kept at a fixed place while it plays.
struct DspChannel {
    wave: ndspWaveBuf,
    adpcm: ndspAdpcmData,
    taken: bool,
}

/// An effect on DSP channels.
struct Hardware {
    held: Option<Held>,
    clip: u32,
    channels: [usize; 2],
    count: usize,
    volume: f32,
    placement: Placement,
}

/// An effect in the software mix.
struct Software {
    held: Option<Held>,
    clip: u32,
    voice: Voice,
    volume: f32,
    placement: Placement,
}

/// A Vorbis file playing on its own DSP channel.
struct Stream {
    held: Option<Held>,
    /// What it was opened with, to open it again when it loops.
    clip: String,
    pitch: f32,
    volume: f32,
    placement: Placement,
    reader: OggStreamReader<BufReader<File>>,
    channels: usize,
    /// Decoded, interleaved, waiting for a block.
    pending: Vec<i16>,
    blocks: Vec<StreamBlock>,
    next: usize,
    ended: bool,
}

struct StreamBlock {
    wave: ndspWaveBuf,
    samples: Linear<i16>,
}

impl Stream {
    fn open(clip: &str, channel: i32, pitch: f32, gains: [f32; 2]) -> Option<Self> {
        let path = format!("{}music/{clip}", data::root());
        let reader = OggStreamReader::new(BufReader::new(File::open(path).ok()?)).ok()?;
        let channels = usize::from(reader.ident_hdr.audio_channels);
        if !matches!(channels, 1 | 2) {
            return None;
        }
        let rate = reader.ident_hdr.audio_sample_rate as f32 * pitch;
        let format = if channels == 2 {
            ctru_sys::NDSP_FORMAT_STEREO_PCM16
        } else {
            ctru_sys::NDSP_FORMAT_MONO_PCM16
        };
        // SAFETY: plain settings on a channel of ours.
        unsafe {
            ctru_sys::ndspChnReset(channel);
            ctru_sys::ndspChnSetInterp(channel, ctru_sys::NDSP_INTERP_POLYPHASE);
            ctru_sys::ndspChnSetRate(channel, rate);
            ctru_sys::ndspChnSetFormat(channel, format as u16);
        }
        set_mix(channel, gains);
        let blocks = (0..STREAM_BLOCKS)
            .map(|_| {
                let mut samples = Vec::with_capacity_in(STREAM_FRAMES * channels, LinearAllocator);
                samples.resize(STREAM_FRAMES * channels, 0);
                StreamBlock {
                    wave: empty_wave(),
                    samples,
                }
            })
            .collect();
        Some(Self {
            held: None,
            clip: clip.to_string(),
            pitch,
            volume: 0.0,
            placement: Placement::Everywhere,
            reader,
            channels,
            pending: Vec::with_capacity(STREAM_FRAMES * channels * 2),
            blocks,
            next: 0,
            ended: false,
        })
    }

    /// One packet decoded, one block queued. False once it has all played.
    fn step(&mut self, channel: i32, stats: &Stats) -> bool {
        let block_samples = STREAM_FRAMES * self.channels;
        if !self.ended && self.pending.len() < block_samples {
            match self.reader.read_dec_packet_itl() {
                Ok(Some(packet)) => self.pending.extend(packet),
                Ok(None) | Err(_) => self.ended = true,
            }
        }
        let block = &mut self.blocks[self.next];
        if finished(&block.wave) && (self.pending.len() >= block_samples || self.ended) {
            let count = self.pending.len().min(block_samples);
            if count > 0 {
                if self.blocks.iter().all(|block| finished(&block.wave))
                    && self.blocks.iter().any(|block| block.wave.nsamples > 0)
                {
                    stats.underruns.fetch_add(1, Ordering::Relaxed);
                }
                let block = &mut self.blocks[self.next];
                block.samples[..count].copy_from_slice(&self.pending[..count]);
                self.pending.drain(..count);
                let bytes = count * size_of::<i16>();
                block.wave.__bindgen_anon_1.data_pcm16 = block.samples.as_mut_ptr();
                block.wave.nsamples = (count / self.channels) as u32;
                // SAFETY: the block is ours until `ndsp` marks it done, and stays where it is.
                unsafe {
                    ctru_sys::DSP_FlushDataCache(block.samples.as_ptr().cast(), bytes as u32);
                    ctru_sys::ndspChnWaveBufAdd(channel, &mut block.wave);
                }
                self.next = (self.next + 1) % STREAM_BLOCKS;
            }
        }
        !(self.ended
            && self.pending.is_empty()
            && self.blocks.iter().all(|block| finished(&block.wave)))
    }
}

struct MixBlock {
    wave: ndspWaveBuf,
    samples: Linear<i16>,
}

/// Everything the thread owns. Moved in once, then never again: `ndsp` keeps pointers into the
/// `Box`es and `Vec`s here.
struct Engine {
    bank: Arc<Bank>,
    effects: File,
    receive: Receiver<Command>,
    stats: Arc<Stats>,
    listener: Listener,
    cache: Cache,
    channels: Box<[DspChannel]>,
    hardware: Vec<Hardware>,
    software: Vec<Software>,
    streams: [Option<Box<Stream>>; STREAMS],
    mix_blocks: Box<[MixBlock]>,
    next_mix: usize,
    accumulator: Vec<[i32; 2]>,
    dropped: u32,
}

impl Engine {
    fn new(bank: Arc<Bank>, effects: File, receive: Receiver<Command>, stats: Arc<Stats>) -> Self {
        let channels = (FIRST_EFFECT_CHANNEL..CHANNELS)
            .map(|_| DspChannel {
                wave: empty_wave(),
                // SAFETY: plain integers.
                adpcm: unsafe { std::mem::zeroed() },
                taken: false,
            })
            .collect();
        let mix_blocks = (0..MIX_BLOCKS)
            .map(|_| {
                let mut samples = Vec::with_capacity_in(MIX_FRAMES * 2, LinearAllocator);
                samples.resize(MIX_FRAMES * 2, 0);
                MixBlock {
                    wave: empty_wave(),
                    samples,
                }
            })
            .collect();
        // SAFETY: plain settings on a channel of ours.
        unsafe {
            ctru_sys::ndspChnReset(SOFTWARE_CHANNEL);
            ctru_sys::ndspChnSetInterp(SOFTWARE_CHANNEL, ctru_sys::NDSP_INTERP_NONE);
            ctru_sys::ndspChnSetRate(SOFTWARE_CHANNEL, DSP_RATE as f32);
            ctru_sys::ndspChnSetFormat(SOFTWARE_CHANNEL, ctru_sys::NDSP_FORMAT_STEREO_PCM16 as u16);
        }
        set_mix(SOFTWARE_CHANNEL, [1.0, 1.0]);
        Self {
            bank,
            effects,
            receive,
            stats,
            listener: Listener::default(),
            cache: Cache::default(),
            channels,
            hardware: Vec::with_capacity(CHANNELS),
            software: Vec::with_capacity(MAX_SOUNDS),
            streams: [const { None }; STREAMS],
            mix_blocks,
            next_mix: 0,
            accumulator: vec![[0; 2]; MIX_FRAMES],
            dropped: 0,
        }
    }

    /// False to quit.
    fn step(&mut self) -> bool {
        while let Ok(command) = self.receive.try_recv() {
            match command {
                Command::Play {
                    picked,
                    volume,
                    pitch,
                    placement,
                    held,
                } => {
                    if let Some(held) = held {
                        self.stop_slot(held.slot);
                        self.stats.seen[usize::from(held.slot)]
                            .store(held.sequence, Ordering::Relaxed);
                    }
                    self.play(picked, volume, pitch, placement, held);
                }
                Command::SetVolume { slot, volume } => self.set_volume(slot, volume),
                Command::Stop { slot } => self.stop_slot(slot),
                Command::Listener(listener) => {
                    self.listener = listener;
                    self.place_all();
                }
                Command::StopAll => self.stop_all(),
                Command::Quit => return false,
            }
        }
        self.reap();
        self.mix();
        for (index, slot) in self.streams.iter_mut().enumerate() {
            if let Some(stream) = slot
                && !stream.step(index as i32, &self.stats)
            {
                // A loop starts again from the top.
                *slot = match stream.held {
                    Some(held) if held.looping => {
                        let gains = gains(stream.volume, stream.placement, &self.listener);
                        Stream::open(&stream.clip, index as i32, stream.pitch, gains).map(
                            |mut s| {
                                s.held = Some(held);
                                s.volume = stream.volume;
                                s.placement = stream.placement;
                                Box::new(s)
                            },
                        )
                    }
                    _ => None,
                };
            }
        }
        self.publish();
        true
    }

    fn play(
        &mut self,
        picked: Picked,
        volume: f32,
        pitch: f32,
        placement: Placement,
        held: Option<Held>,
    ) {
        let bank = self.bank.clone();
        match &bank.clips[picked.clip as usize] {
            Clip::Effect(effect) => {
                // Java skips what can't be heard at all; music is the exception and is a stream.
                if (volume <= 0.0 && held.is_none()) || effect.samples == 0 {
                    return;
                }
                self.play_effect(picked.clip, effect, volume, pitch, placement, held);
            }
            Clip::Stream(path) => {
                let gains = gains(volume, placement, &self.listener);
                let free = self.streams.iter().position(Option::is_none);
                let stream = free.and_then(|slot| {
                    Stream::open(path, slot as i32, pitch, gains).map(|mut s| {
                        s.held = held;
                        s.volume = volume;
                        s.placement = placement;
                        (slot, s)
                    })
                });
                match stream {
                    Some((slot, stream)) => self.streams[slot] = Some(Box::new(stream)),
                    None => self.dropped += 1,
                }
            }
        }
    }

    fn play_effect(
        &mut self,
        clip: u32,
        effect: &Effect,
        volume: f32,
        pitch: f32,
        placement: Placement,
        held: Option<Held>,
    ) {
        if self.hardware.len() + self.software.len() >= MAX_SOUNDS
            || !self.cache.acquire(clip, effect, &mut self.effects)
        {
            self.dropped += 1;
            return;
        }
        // Stereo isn't placed in the world, in OpenAL either.
        let placement = if effect.channels.len() == 2 {
            Placement::Everywhere
        } else {
            placement
        };
        let gains = gains(volume, placement, &self.listener);

        let wanted = effect.channels.len();
        let mut free = [0; 2];
        let mut found = 0;
        for (index, channel) in self.channels.iter().enumerate() {
            if found < wanted && !channel.taken {
                free[found] = index;
                found += 1;
            }
        }
        if found < wanted {
            let mut voice = Voice::new(effect.rate, pitch, DSP_RATE as f32);
            voice.set_gains(gains);
            self.software.push(Software {
                held,
                clip,
                voice,
                volume,
                placement,
            });
            return;
        }

        let Some(slot) = self.cache.slots.get_mut(&clip) else {
            return;
        };
        let rate = effect.rate * pitch;
        for (index, coefficients) in effect.channels.iter().enumerate() {
            let number = (free[index] + FIRST_EFFECT_CHANNEL) as i32;
            let channel = &mut self.channels[free[index]];
            let start = index * effect.channel_bytes();
            let data = slot.data[start..].as_mut_ptr();
            channel.taken = true;
            channel.wave = empty_wave();
            channel.wave.__bindgen_anon_1.data_adpcm = data;
            channel.wave.nsamples = effect.samples;
            channel.wave.adpcm_data = &mut channel.adpcm;
            // SAFETY: the first frame's header is within `slot.data`.
            channel.adpcm.index = u16::from(unsafe { *data });
            channel.adpcm.history0 = 0;
            channel.adpcm.history1 = 0;
            let mut coefficients = *coefficients;
            // SAFETY: plain settings on a channel of ours. The cache keeps the data pinned until
            // `reap`, and `channel` stays in its box, so what `ndsp` keeps pointing at stays.
            unsafe {
                ctru_sys::ndspChnReset(number);
                ctru_sys::ndspChnSetInterp(number, ctru_sys::NDSP_INTERP_POLYPHASE);
                ctru_sys::ndspChnSetRate(number, rate);
                ctru_sys::ndspChnSetFormat(number, ctru_sys::NDSP_FORMAT_MONO_ADPCM as u16);
                ctru_sys::ndspChnSetAdpcmCoefs(number, coefficients.as_mut_ptr().cast());
            }
            // Each of a pair to its own ear; a mono sound to both.
            let mix = match (wanted, index) {
                (2, 0) => [gains[0], 0.0],
                (2, _) => [0.0, gains[1]],
                _ => gains,
            };
            set_mix(number, mix);
            // SAFETY: as above.
            unsafe { ctru_sys::ndspChnWaveBufAdd(number, &mut channel.wave) };
        }
        self.hardware.push(Hardware {
            held,
            clip,
            channels: free,
            count: wanted,
            volume,
            placement,
        });
    }

    /// A held sound's new volume (times its event's own).
    fn set_volume(&mut self, slot: u8, volume: f32) {
        let ours = |held: &Option<Held>| held.filter(|h| h.slot == slot);
        for sound in &mut self.hardware {
            if let Some(held) = ours(&sound.held) {
                sound.volume = volume * held.scale;
                let gains = gains(sound.volume, sound.placement, &self.listener);
                for (index, &channel) in sound.channels[..sound.count].iter().enumerate() {
                    let mix = match (sound.count, index) {
                        (2, 0) => [gains[0], 0.0],
                        (2, _) => [0.0, gains[1]],
                        _ => gains,
                    };
                    set_mix((channel + FIRST_EFFECT_CHANNEL) as i32, mix);
                }
            }
        }
        for sound in &mut self.software {
            if let Some(held) = ours(&sound.held) {
                sound.volume = volume * held.scale;
                sound
                    .voice
                    .set_gains(gains(sound.volume, sound.placement, &self.listener));
            }
        }
        for (index, stream) in self.streams.iter_mut().enumerate() {
            if let Some(stream) = stream
                && let Some(held) = ours(&stream.held)
            {
                stream.volume = volume * held.scale;
                set_mix(
                    index as i32,
                    gains(stream.volume, stream.placement, &self.listener),
                );
            }
        }
    }

    /// Stops what is in a held slot.
    fn stop_slot(&mut self, slot: u8) {
        let ours = |held: &Option<Held>| held.is_some_and(|h| h.slot == slot);
        let channels = &mut self.channels;
        let cache = &mut self.cache;
        self.hardware.retain(|sound| {
            if !ours(&sound.held) {
                return true;
            }
            for &channel in &sound.channels[..sound.count] {
                // SAFETY: a plain call on a channel of ours; `ndsp` forgets its buffers.
                unsafe { ctru_sys::ndspChnReset((channel + FIRST_EFFECT_CHANNEL) as i32) };
                channels[channel].taken = false;
                channels[channel].wave = empty_wave();
            }
            cache.release(sound.clip);
            false
        });
        self.software.retain(|sound| {
            let keep = !ours(&sound.held);
            if !keep {
                cache.release(sound.clip);
            }
            keep
        });
        for (index, stream) in self.streams.iter_mut().enumerate() {
            if stream.as_ref().is_some_and(|s| ours(&s.held)) {
                // SAFETY: as above.
                unsafe { ctru_sys::ndspChnReset(index as i32) };
                *stream = None;
            }
        }
    }

    /// New gains for everything, the listener having moved.
    fn place_all(&mut self) {
        for sound in &self.hardware {
            let gains = gains(sound.volume, sound.placement, &self.listener);
            for &channel in &sound.channels[..sound.count] {
                let number = (channel + FIRST_EFFECT_CHANNEL) as i32;
                if sound.count == 1 {
                    set_mix(number, gains);
                }
            }
        }
        for sound in &mut self.software {
            sound
                .voice
                .set_gains(gains(sound.volume, sound.placement, &self.listener));
        }
    }

    /// Frees what has finished on the DSP.
    fn reap(&mut self) {
        let channels = &mut self.channels;
        let cache = &mut self.cache;
        self.hardware.retain(|sound| {
            let playing = sound.channels[..sound.count]
                .iter()
                .any(|&channel| !finished(&channels[channel].wave));
            if !playing {
                for &channel in &sound.channels[..sound.count] {
                    channels[channel].taken = false;
                }
                cache.release(sound.clip);
            }
            playing
        });
    }

    /// One more block of the software mix, if one's wanted.
    fn mix(&mut self) {
        if self.software.is_empty() {
            return;
        }
        let block = &mut self.mix_blocks[self.next_mix];
        if !finished(&block.wave) {
            return;
        }
        self.accumulator.fill([0; 2]);
        let bank = &self.bank;
        let cache = &mut self.cache;
        let accumulator = &mut self.accumulator;
        self.software.retain_mut(|sound| {
            let mut alive = false;
            if let (Clip::Effect(effect), Some(slot)) = (
                &bank.clips[sound.clip as usize],
                cache.slots.get(&sound.clip),
            ) {
                let source = Source {
                    bytes: &slot.data,
                    channel_bytes: effect.channel_bytes(),
                    coefficients: &effect.channels,
                    samples: effect.samples,
                };
                alive = sound.voice.mix(&source, accumulator);
            }
            if !alive {
                cache.release(sound.clip);
            }
            alive
        });
        for (frame, mixed) in block.samples.chunks_exact_mut(2).zip(accumulator.iter()) {
            frame[0] = mixed[0].clamp(-32768, 32767) as i16;
            frame[1] = mixed[1].clamp(-32768, 32767) as i16;
        }
        block.wave.__bindgen_anon_1.data_pcm16 = block.samples.as_mut_ptr();
        block.wave.nsamples = MIX_FRAMES as u32;
        // SAFETY: the block is ours until `ndsp` marks it done, and stays where it is.
        unsafe {
            ctru_sys::DSP_FlushDataCache(
                block.samples.as_ptr().cast(),
                (MIX_FRAMES * 2 * size_of::<i16>()) as u32,
            );
            ctru_sys::ndspChnWaveBufAdd(SOFTWARE_CHANNEL, &mut block.wave);
        }
        self.next_mix = (self.next_mix + 1) % MIX_BLOCKS;
    }

    fn stop_all(&mut self) {
        for number in 0..CHANNELS as i32 {
            // SAFETY: a plain call on a channel of ours; `ndsp` forgets the buffers it had.
            unsafe { ctru_sys::ndspChnReset(number) };
        }
        for sound in self.hardware.drain(..) {
            for &channel in &sound.channels[..sound.count] {
                let channel = &mut self.channels[channel];
                channel.taken = false;
                channel.wave = empty_wave();
            }
            self.cache.release(sound.clip);
        }
        for sound in self.software.drain(..) {
            self.cache.release(sound.clip);
        }
        self.streams = [const { None }; STREAMS];
        for block in &mut self.mix_blocks {
            block.wave = empty_wave();
        }
        // SAFETY: as in `new`; the reset cleared them.
        unsafe {
            ctru_sys::ndspChnSetInterp(SOFTWARE_CHANNEL, ctru_sys::NDSP_INTERP_NONE);
            ctru_sys::ndspChnSetRate(SOFTWARE_CHANNEL, DSP_RATE as f32);
            ctru_sys::ndspChnSetFormat(SOFTWARE_CHANNEL, ctru_sys::NDSP_FORMAT_STEREO_PCM16 as u16);
        }
        set_mix(SOFTWARE_CHANNEL, [1.0, 1.0]);
    }

    fn publish(&self) {
        let set = |to: &AtomicU32, value: usize| to.store(value as u32, Ordering::Relaxed);
        set(&self.stats.effects, self.hardware.len());
        set(&self.stats.mixed, self.software.len());
        let streams = self.streams.iter().flatten().count();
        set(&self.stats.streams, streams);
        set(&self.stats.dropped, self.dropped as usize);
        set(&self.stats.cached_kb, self.cache.bytes / 1024);
        let mut held = 0u32;
        let slots = self
            .hardware
            .iter()
            .map(|s| s.held)
            .chain(self.software.iter().map(|s| s.held))
            .chain(self.streams.iter().flatten().map(|s| s.held));
        for slot in slots.flatten() {
            held |= 1 << slot.slot;
        }
        self.stats.held.store(held, Ordering::Relaxed);
    }
}

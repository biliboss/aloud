//! The speaker, the voices of macOS and the microphone. Everything here is called from the main thread.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::Sender;

use anyhow::{Context, Result, anyhow, ensure};
use block2::RcBlock;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2_avf_audio::*;
use objc2_foundation::{NSError, NSString};

use crate::resample::{self, Resampler};

/// Frames per piece in the player: about 43 ms, how finely it knows what you heard.
const PIECE: usize = 2048;
/// Each voice has its own rate; all go to the player at this one.
const RATE: f64 = 48_000.0;

/// Sound made for one sentence; empty at its end.
pub struct Made {
    pub turn: u64,
    pub sentence: usize,
    pub sound: Vec<f32>,
}

pub struct Speaker {
    engine: Retained<AVAudioEngine>,
    player: Retained<AVAudioPlayerNode>,
    format: Retained<AVAudioFormat>,
    voice: Voice,
    /// Pieces of an old answer end too, when they are thrown away; only those of this one count.
    answer: Arc<AtomicU64>,
    played: Arc<AtomicUsize>,
}

fn why(what: &str, error: &NSError) -> anyhow::Error {
    anyhow!("{what}: {}", error.localizedDescription())
}

impl Speaker {
    /// `microphone`: where its 16 kHz goes; `None` never touches the microphone. `volume`: 0 plays in silence.
    pub fn open(
        voice: Retained<AVSpeechSynthesisVoice>,
        volume: f32,
        microphone: Option<Sender<Vec<f32>>>,
        made: impl Fn(Made) + Send + Sync + 'static,
    ) -> Result<Self> {
        // SAFETY: plain calls on objects of ours, from the main thread
        unsafe {
            let engine = AVAudioEngine::new();
            let mixer = engine.mainMixerNode();
            if let Some(send) = microphone {
                let rate = hear(&engine, send)?;
                // the echo canceller does not start unless both sides have the same rate
                let same =
                    AVAudioFormat::initStandardFormatWithSampleRate_channels(AVAudioFormat::alloc(), rate, 2);
                engine.connect_to_format(&mixer, &engine.outputNode(), same.as_deref());
            }
            let player = AVAudioPlayerNode::new();
            let format =
                AVAudioFormat::initStandardFormatWithSampleRate_channels(AVAudioFormat::alloc(), RATE, 1)
                    .context("macOS did not make the sound format")?;
            engine.attachNode(&player);
            engine.connect_to_format(&player, &mixer, Some(&format));
            mixer.setOutputVolume(volume);
            engine.prepare();
            engine.startAndReturnError().map_err(|error| why("the sound did not open", &error))?;
            player.play();
            Ok(Self {
                engine,
                player,
                format,
                voice: Voice {
                    voice,
                    synthesizer: AVSpeechSynthesizer::new(),
                    waiting: VecDeque::new(),
                    busy: false,
                    current: Default::default(),
                    made: Arc::new(made),
                },
                answer: Default::default(),
                played: Default::default(),
            })
        }
    }

    /// None while all is well; if not, what broke.
    pub fn broken(&self) -> Option<&'static str> {
        // SAFETY: reads a flag
        let running = unsafe { self.engine.isRunning() };
        (!running).then_some("the speaker or the microphone changed and the sound stopped: start again")
    }

    /// Makes the sound of a sentence, after those already asked. It comes back through `made`.
    pub fn say(&mut self, turn: u64, sentence: usize, text: &str) {
        self.voice.waiting.push_back((turn, sentence, text.into()));
        self.voice.next();
    }

    /// The sound of a sentence is all here: make the next.
    pub fn made_one(&mut self) {
        self.voice.busy = false;
        self.voice.next();
    }

    pub fn play(&self, turn: u64, sound: &[f32]) -> Result<()> {
        if self.answer.swap(turn, Relaxed) != turn {
            self.played.store(0, Relaxed);
        }
        for piece in sound.chunks(PIECE) {
            let (answer, played, count) = (self.answer.clone(), self.played.clone(), piece.len());
            let done = RcBlock::new(move |_: AVAudioPlayerNodeCompletionCallbackType| {
                if answer.load(Relaxed) == turn {
                    played.fetch_add(count, Relaxed);
                }
            });
            // SAFETY: the buffer has room for the piece, and the player keeps it and the block
            unsafe {
                let buffer = AVAudioPCMBuffer::initWithPCMFormat_frameCapacity(
                    AVAudioPCMBuffer::alloc(),
                    &self.format,
                    count as u32,
                )
                .context("no memory for the sound")?;
                buffer.setFrameLength(count as u32);
                let channel = buffer.floatChannelData();
                ensure!(!channel.is_null(), "the sound is not float");
                std::ptr::copy_nonoverlapping(piece.as_ptr(), (*channel).as_ptr(), count);
                self.player.scheduleBuffer_completionCallbackType_completionHandler(
                    &buffer,
                    AVAudioPlayerNodeCompletionCallbackType::DataPlayedBack,
                    RcBlock::as_ptr(&done),
                );
            }
        }
        Ok(())
    }

    /// Samples of this answer that were heard.
    pub fn played(&self, turn: u64) -> usize {
        if self.answer.load(Relaxed) == turn { self.played.load(Relaxed) } else { 0 }
    }

    pub fn volume(&self, volume: f32) {
        // SAFETY: a plain setter
        unsafe { self.player.setVolume(volume) };
    }

    /// Silence now, and nothing left to say.
    pub fn hush(&mut self) {
        self.voice.stop();
        self.answer.store(0, Relaxed);
        // SAFETY: plain calls, never from a callback of the player, where `stop` would wait for itself
        unsafe {
            self.player.stop();
            self.player.setVolume(1.0);
            self.player.play();
        }
    }
}

/// The microphone, with the echo canceller of macOS: it knows what this program plays and takes it out.
/// Gives its rate.
unsafe fn hear(engine: &AVAudioEngine, send: Sender<Vec<f32>>) -> Result<f64> {
    permission()?;
    // SAFETY: the caller is on the main thread, before the engine starts
    unsafe {
        let input = engine.inputNode();
        input.setVoiceProcessingEnabled_error(true).map_err(|error| why("no echo canceller", &error))?;
        // by default it lowers the sound of every other app
        input.setVoiceProcessingOtherAudioDuckingConfiguration(
            AVAudioVoiceProcessingOtherAudioDuckingConfiguration {
                enableAdvancedDucking: Bool::NO,
                duckingLevel: AVAudioVoiceProcessingOtherAudioDuckingLevel::Min,
            },
        );
        let format = input.outputFormatForBus(0);
        let rate = format.sampleRate();
        ensure!(rate > 0.0, "no microphone");
        let resampler = RefCell::new(Resampler::new(rate, resample::RATE));
        let tap = RcBlock::new(move |buffer: NonNull<AVAudioPCMBuffer>, _: NonNull<AVAudioTime>| {
            // valid for the length of the call; the first channel is the clean voice
            let sound = samples(buffer.as_ref());
            let _ = send.send(resampler.borrow_mut().push(&sound));
        });
        input.installTapOnBus_bufferSize_format_block(0, 1024, Some(&format), RcBlock::as_ptr(&tap));
        Ok(rate)
    }
}

/// Without it the microphone opens and gives only silence.
fn permission() -> Result<()> {
    let (send, answer) = std::sync::mpsc::channel();
    let block = RcBlock::new(move |yes: Bool| {
        let _ = send.send(yes.as_bool());
    });
    // SAFETY: the system copies the block and calls it from another thread
    unsafe { AVAudioApplication::requestRecordPermissionWithCompletionHandler(&block) };
    let yes = answer.recv_timeout(std::time::Duration::from_secs(120)).unwrap_or(false);
    ensure!(yes, "no microphone: allow it in System Settings > Privacy & Security > Microphone");
    Ok(())
}

/// The first channel.
fn samples(buffer: &AVAudioPCMBuffer) -> Vec<f32> {
    // SAFETY: a pointer that is not null has `frameLength` samples, `stride` apart
    unsafe {
        let (count, stride) = (buffer.frameLength() as usize, buffer.stride());
        let float = buffer.floatChannelData();
        let whole = buffer.int16ChannelData();
        if !float.is_null() {
            let from = (*float).as_ptr();
            (0..count).map(|i| *from.add(i * stride)).collect()
        } else if !whole.is_null() {
            let from = (*whole).as_ptr();
            (0..count).map(|i| f32::from(*from.add(i * stride)) / 32_768.0).collect()
        } else {
            Vec::new()
        }
    }
}

struct Voice {
    voice: Retained<AVSpeechSynthesisVoice>,
    synthesizer: Retained<AVSpeechSynthesizer>,
    waiting: VecDeque<(u64, usize, String)>,
    busy: bool,
    /// Changes at each sentence and each stop: sound of an old one is dropped.
    current: Arc<AtomicU64>,
    made: Arc<dyn Fn(Made) + Send + Sync>,
}

impl Voice {
    fn next(&mut self) {
        if self.busy {
            return;
        }
        let Some((turn, sentence, text)) = self.waiting.pop_front() else { return };
        self.busy = true;
        let mine = self.current.fetch_add(1, Relaxed) + 1;
        let (current, made) = (self.current.clone(), self.made.clone());
        let resampler: RefCell<Option<Resampler>> = RefCell::new(None);
        let ended = std::cell::Cell::new(false);
        let block = RcBlock::new(move |buffer: NonNull<AVAudioBuffer>| {
            // SAFETY: valid for the length of the call
            let buffer = unsafe { buffer.as_ref() };
            let sound = buffer.downcast_ref::<AVAudioPCMBuffer>().map(samples).unwrap_or_default();
            if ended.get() || current.load(Relaxed) != mine {
                return;
            }
            if sound.is_empty() {
                ended.set(true);
                return made(Made { turn, sentence, sound });
            }
            // SAFETY: reads a number
            let rate = unsafe { buffer.format().sampleRate() };
            let sound = resampler.borrow_mut().get_or_insert_with(|| Resampler::new(rate, RATE)).push(&sound);
            if !sound.is_empty() {
                made(Made { turn, sentence, sound });
            }
        });
        // SAFETY: the synthesizer copies the block; both objects are ours
        unsafe {
            let utterance = AVSpeechUtterance::speechUtteranceWithString(&NSString::from_str(&text));
            utterance.setVoice(Some(&self.voice));
            self.synthesizer.writeUtterance_toBufferCallback(&utterance, RcBlock::as_ptr(&block));
        }
    }

    fn stop(&mut self) {
        self.waiting.clear();
        self.current.fetch_add(1, Relaxed);
        if std::mem::take(&mut self.busy) {
            // SAFETY: plain calls; a new one, because a stopped one may still give sound
            unsafe {
                self.synthesizer.stopSpeakingAtBoundary(AVSpeechBoundary::Immediate);
                self.synthesizer = AVSpeechSynthesizer::new();
            }
        }
    }
}

/// A voice of macOS as (name, language, quality), the best first.
pub fn voices() -> Vec<(String, String, isize, Retained<AVSpeechSynthesisVoice>)> {
    // SAFETY: reads properties of objects that macOS gives
    let mut all: Vec<_> = unsafe {
        AVSpeechSynthesisVoice::speechVoices()
            .iter()
            .map(|voice| (voice.name().to_string(), voice.language().to_string(), voice.quality().0, voice))
            .collect()
    };
    all.sort_by_key(|(name, lang, quality, _)| (lang.clone(), -quality, name.clone()));
    all
}

/// By name, or the best that macOS has for the language.
pub fn voice(name: Option<&str>, lang: &str) -> Result<Retained<AVSpeechSynthesisVoice>> {
    let all = voices();
    if let Some(name) = name {
        let found = all.into_iter().find(|(known, ..)| {
            known.eq_ignore_ascii_case(name)
                || known.to_lowercase().starts_with(&format!("{} (", name.to_lowercase()))
        });
        return found.map(|voice| voice.3).with_context(|| format!("no voice {name}: see `aloud voices`"));
    }
    // SAFETY: the language of a voice of macOS
    let usual = unsafe { AVSpeechSynthesisVoice::voiceWithLanguage(Some(&NSString::from_str(region(lang)))) };
    // an enhanced voice that you downloaded wins over the usual one
    let better = all.into_iter().find(|(_, of, quality, _)| of.starts_with(lang) && *quality > 1);
    better.map(|voice| voice.3).or(usual).with_context(|| format!("macOS has no voice for {lang}"))
}

fn region(lang: &str) -> &str {
    match lang {
        "en" => "en-US",
        "pt" => "pt-BR",
        "es" => "es-ES",
        "it" => "it-IT",
        other => other,
    }
}

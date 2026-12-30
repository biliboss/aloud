//! Sound in, words out. One thread finds the voice, which is cheap and always on; another writes the words, and
//! gets sound only around a voice.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use tinyasr::{Event, Models, Options, Session, Vad, VadState, Word};

use crate::words::Words;

/// Samples the voice detector takes at once: 32 ms.
const BLOCK: usize = 512;
const ON: f32 = 0.6;
const OFF: f32 = 0.35;
/// Blocks of voice before it counts: 96 ms, longer than a click or a knock.
const TO_START: usize = 3;
/// Blocks of quiet before the voice is over: 380 ms.
const TO_STOP: usize = 12;
/// Blocks of quiet that may be the end, enough to ask the model: 160 ms.
const MAYBE: usize = 5;
/// Kept from before the voice, so that the first syllable is not lost: 480 ms.
const BEFORE: usize = 15;
/// Quiet sent to the recognizer after the voice, so that it can end the sentence (alone, after 1.6 s): 2.4 s.
const AFTER: usize = 75;
#[derive(Debug)]
pub enum Heard {
    /// `since`: when the change happened, before the time it took to be sure.
    Voice { on: bool, since: Instant },
    /// A short pause began, or ended: you may have finished.
    Quiet(bool),
    /// Words not final.
    Words(String),
    /// A finished sentence, and when the voice that said it stopped.
    Sentence { text: String, voice_end: Instant },
    /// One of the threads failed: nothing more will be heard.
    Deaf,
}

/// The recognizer and the voice detector are inside the program.
const MODEL: &[u8] = include_bytes!("../models/en-es-it-pt.tzf");
const VAD: &[u8] = include_bytes!("../models/silero_vad.onnx");

fn load() -> Result<Models> {
    Models::load(tinyasr::Files { asr: MODEL, vad: VAD }).map_err(|error| anyhow!(error))
}

/// Writes what a whole recording says, as fast as it can.
pub fn transcribe(lang: &str, sound: &[f32], mut tell: impl FnMut(String)) -> Result<()> {
    let (models, fixes) = (load()?, Words::load()?);
    let mut tell = |text: String| tell(fixes.fix(&text));
    let mut session = Session::new(&models, lang, Options::default()).map_err(|error| anyhow!(error))?;
    let quiet = vec![0.0; 32_000];
    for piece in sound.chunks(8000).chain([&quiet[..]]) {
        commits(session.push(piece), &mut tell);
    }
    commits(session.finish(), &mut tell);
    Ok(())
}

fn commits(events: Vec<Event>, tell: &mut impl FnMut(String)) {
    for event in events {
        if let Event::Commit(words) = event {
            tell(text(words.iter()));
        }
    }
}

/// Starts both threads. `sound` brings 16 kHz; they end when its sender goes away. `enough`: the longest it waits in
/// quiet before the sentence is over.
pub fn listen(
    lang: &str,
    enough: Duration,
    sound: Receiver<Vec<f32>>,
    tell: impl Fn(Heard) + Send + Clone + 'static,
) -> Result<()> {
    let detector = Vad::from_onnx(VAD).map_err(|error| anyhow!(error))?;
    let recognizer = load()?;
    let fixes = Words::load()?;
    let lang = lang.to_string();
    let (to_words, from_voice) = channel();
    let last_voice = Arc::new(Mutex::new(Instant::now()));
    let (seen, tell_voice) = (last_voice.clone(), tell.clone());
    let (deaf, also_deaf) = (tell.clone(), tell.clone());
    let voice = high_priority(
        "voice",
        move || deaf(Heard::Deaf),
        move || find_voice(&detector, &sound, &to_words, &seen, tell_voice),
    );
    voice?;
    high_priority(
        "words",
        move || also_deaf(Heard::Deaf),
        move || {
            write_words(&recognizer, &lang, enough, &from_voice, &last_voice, |heard| {
                tell(match heard {
                    Heard::Words(text) => Heard::Words(fixes.fix(&text)),
                    Heard::Sentence { text, voice_end } => {
                        Heard::Sentence { text: fixes.fix(&text), voice_end }
                    }
                    other => other,
                })
            })
        },
    )
}

/// `failed`: called if it panics, or the program would go on deaf. Without the priority macOS may leave the thread to the slow cores, and the answer waits.
fn high_priority(
    name: &str,
    failed: impl FnOnce() + Send + 'static,
    work: impl FnOnce() + Send + 'static,
) -> Result<()> {
    thread::Builder::new().name(name.into()).spawn(move || {
        // SAFETY: changes only this thread
        unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE, 0) };
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).is_err() {
            failed();
        }
    })?;
    Ok(())
}

fn find_voice(
    vad: &Vad,
    sound: &Receiver<Vec<f32>>,
    words: &Sender<Vec<f32>>,
    last_voice: &Mutex<Instant>,
    tell: impl Fn(Heard),
) {
    let mut state = VadState::new();
    let mut waiting: Vec<f32> = Vec::new();
    let mut before: std::collections::VecDeque<Vec<f32>> = Default::default();
    let (mut voice, mut run, mut after) = (false, 0, 0);
    while let Ok(piece) = sound.recv() {
        waiting.extend(piece);
        let whole = waiting.len() / BLOCK * BLOCK;
        let blocks: Vec<f32> = waiting.drain(..whole).collect();
        for block in blocks.as_chunks::<BLOCK>().0 {
            let p = vad.chunk(&mut state, block);
            if voice && p >= OFF && run >= MAYBE {
                tell(Heard::Quiet(false));
            }
            run = if (voice && p < OFF) || (!voice && p > ON) { run + 1 } else { 0 };
            if voice && run == MAYBE {
                tell(Heard::Quiet(true));
            }
            if run == if voice { TO_STOP } else { TO_START } {
                let since = Instant::now() - Duration::from_millis(32 * run as u64);
                (voice, run) = (!voice, 0);
                if voice {
                    tell(Heard::Quiet(false));
                }
                tell(Heard::Voice { on: voice, since });
            }
            if voice {
                after = AFTER;
                if p >= OFF {
                    *last_voice.lock().unwrap() = Instant::now();
                }
            }
            if after > 0 {
                after -= 1;
                let mut audio: Vec<f32> = before.drain(..).flatten().collect();
                audio.extend_from_slice(block);
                let _ = words.send(audio);
            } else {
                before.push_back(block.to_vec());
                if before.len() > BEFORE {
                    before.pop_front();
                }
            }
        }
    }
}

fn write_words(
    models: &Models,
    lang: &str,
    enough: Duration,
    sound: &Receiver<Vec<f32>>,
    last_voice: &Mutex<Instant>,
    tell: impl Fn(Heard),
) {
    let fresh = || {
        let start = Instant::now();
        let clock: Box<dyn Fn() -> f64> = Box::new(move || start.elapsed().as_secs_f64());
        Session::new(models, lang, Options { clock: Some(clock), ..Default::default() })
            .expect("main checked the language")
    };
    let mut session = fresh();
    let mut last = String::new();
    while let Ok(mut audio) = sound.recv() {
        // when it is late, it takes all that waits at once
        while let Ok(more) = sound.try_recv() {
            audio.extend(more);
        }
        let mut events = session.push(&audio);
        let quiet = last_voice.lock().unwrap().elapsed();
        // it may think that you will go on ("that is all..."), and wait for ever
        if quiet > enough && !last.is_empty() && !events.iter().any(|event| matches!(event, Event::Commit(_)))
        {
            events.extend(session.finish());
            session = fresh();
        }
        for event in events {
            match event {
                Event::Partial { open, tail } => {
                    let now = text(open.iter().chain(&tail));
                    if !now.is_empty() && now != last {
                        tell(Heard::Words(now.clone()));
                    }
                    last = now;
                }
                Event::Commit(words) => {
                    last.clear();
                    let text = text(words.iter()).trim_end_matches("...").to_string();
                    tell(Heard::Sentence { text, voice_end: *last_voice.lock().unwrap() });
                }
                Event::Replace(_) | Event::Eou { .. } => {}
            }
        }
    }
}

fn text<'a>(words: impl Iterator<Item = &'a Word>) -> String {
    let mut text = String::new();
    for word in words {
        if !text.is_empty() && !word.join {
            text.push(' ');
        }
        text.push_str(&word.text);
    }
    text
}

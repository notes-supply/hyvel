#![allow(unsafe_code)]

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::{CStr, c_char, c_int, c_void};

use crate::kernels::laid;
use crate::lid::{Mode, Model as Tongues};
use crate::{Event, Files, Models, Options, Session, Transcription, Word, par, pool};

const SECOND: usize = 16000;
const SURE: f32 = 0.9;
const BETTER: f32 = 0.6;
const ENOUGH: usize = SECOND / 2;
const PLENTY: usize = 4 * SECOND;
const HEARD: f32 = 0.1;
const MOST: usize = 128 << 20;
const HEAD: usize = 64;
const MAGIC: &[u8; 12] = b"hyvel tzf 1\n";

unsafe extern "C" {
    fn gzopen(path: *const c_char, mode: *const c_char) -> *mut c_void;
    fn gzread(file: *mut c_void, to: *mut u8, most: u32) -> c_int;
    fn gzclose(file: *mut c_void) -> c_int;
    fn crc32(sum: usize, of: *const u8, n: u32) -> usize;
    fn tiny_map(path: *const c_char, n: *mut usize) -> *const u8;
    fn tiny_unmap(at: *const u8, n: usize);
    fn tiny_keep(path: *const c_char, was: usize, head: *const u8, file: *const u8, n: usize);
    fn tiny_drop(path: *const c_char);
    fn tiny_now() -> f64;
    fn tiny_stopped(job: i64) -> bool;
}

struct Pack {
    path: Vec<u8>,
    languages: Vec<String>,
    open: Option<Open>,
}

struct Open {
    models: Box<Models>,
    _map: Option<Map>,
    file: Vec<u8>,
    was: usize,
}

struct Map(*const u8, usize);

impl Map {
    fn of(path: &[u8]) -> Option<Map> {
        let mut n = 0;
        let at = unsafe { tiny_map(path.as_ptr().cast(), &mut n) };
        (!at.is_null()).then_some(Map(at, n))
    }
    fn all(&self) -> &[u8] {
        unsafe { core::slice::from_raw_parts(self.0, self.1) }
    }
}

impl Drop for Map {
    fn drop(&mut self) {
        unsafe { tiny_unmap(self.0, self.1) }
    }
}

fn head(lay: u8, file: &[u8]) -> [u8; HEAD] {
    let mut h = [0; HEAD];
    h[..12].copy_from_slice(MAGIC);
    h[12] = lay;
    h[16..24].copy_from_slice(&(file.len() as u64).to_le_bytes());
    let sum = unsafe { crc32(crc32(0, h.as_ptr(), 24), file.as_ptr(), file.len() as u32) };
    h[24..28].copy_from_slice(&(sum as u32).to_le_bytes());
    h
}

struct Choice {
    pack: usize,
    language: String,
}

struct Guess {
    best: usize,
    lead: f32,
    known: f32,
    speech: usize,
}

impl Guess {
    fn counts(&self, sure: bool, last: bool) -> bool {
        if sure {
            self.known >= HEARD && (last || self.lead >= if self.speech >= PLENTY { BETTER } else { SURE })
        } else {
            last || self.speech >= PLENTY || self.lead >= SURE && self.speech >= ENOUGH
        }
    }
}

struct Run {
    choices: Vec<Choice>,
    hints: Vec<String>,
    sound: Vec<i16>,
    now: usize,
    sure: bool,
    look: usize,
    live: Option<Session<'static>>,
    whole: Option<Transcription<'static>>,
    stands: String,
    open: String,
    done: String,
}

pub struct Tiny {
    voice: Vec<u8>,
    names: Vec<u8>,
    tongues: Option<Tongues>,
    packs: Vec<Pack>,
    run: Option<Run>,
    out: Vec<u8>,
}

fn read(path: &[u8], room: usize, all: bool) -> Option<Vec<u8>> {
    let mut to: Vec<u8> = Vec::new();
    to.try_reserve_exact(room).ok()?;
    let file = unsafe { gzopen(path.as_ptr().cast(), c"rb".as_ptr()) };
    if file.is_null() {
        return None;
    }
    let mut ok = true;
    loop {
        if to.len() == to.capacity() && (!all || to.len() >= MOST || to.try_reserve(4 << 20).is_err()) {
            ok = !all;
            break;
        }
        let n = unsafe { gzread(file, to.as_mut_ptr().add(to.len()), (to.capacity() - to.len()).min(1 << 20) as u32) };
        if n <= 0 {
            ok = n == 0;
            break;
        }
        unsafe { to.set_len(to.len() + n as usize) };
    }
    let whole = unsafe { gzclose(file) } == 0;
    (ok && (whole || !all)).then_some(to)
}

struct Header<'a>(&'a [u8]);

impl<'a> Header<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }
    fn number(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn text(&mut self) -> Option<&'a str> {
        let n = u16::from_le_bytes(self.take(2)?.try_into().ok()?);
        core::str::from_utf8(self.take(n as usize)?).ok()
    }
}

fn languages(file: &[u8]) -> Option<Vec<String>> {
    let mut h = Header(file);
    if h.take(3)? != b"TZF" || !(b'3'..=b'7').contains(&h.take(1)?[0]) {
        return None;
    }
    for _ in 0..h.number()? {
        h.text()?;
        h.number()?;
    }
    let mut found = Vec::new();
    for _ in 0..h.number()? {
        let (name, value) = (h.text()?, h.text()?);
        if name.strip_prefix("lang.").is_some_and(|k| k.bytes().all(|b| b.is_ascii_digit())) {
            found.push(String::from(value));
        }
    }
    (!found.is_empty()).then_some(found)
}

fn base(code: &str) -> &str {
    code.split(['-', '_']).next().unwrap_or(code)
}

fn fits(wanted: &str, has: &str) -> bool {
    match wanted {
        "nb" => has.starts_with("no-Bok"),
        "nn" => has.starts_with("no-Nyn"),
        _ => wanted.eq_ignore_ascii_case(has) || base(wanted).eq_ignore_ascii_case(base(has)),
    }
}

fn add(to: &mut String, words: &[Word]) {
    for w in words {
        if !w.join && !to.is_empty() {
            to.push(' ');
        }
        to.push_str(&w.text);
    }
}

fn floats(sound: &[i16]) -> Vec<f32> {
    sound.iter().map(|&s| s as f32 / 32768.0).collect()
}

fn finished(text: &str) -> &str {
    text.strip_suffix("...").unwrap_or(text).trim_end()
}

impl Tiny {
    fn wanted(&self, list: &str) -> Vec<Choice> {
        let mut out: Vec<Choice> = Vec::new();
        let mut put = |pack: usize, language: &String| {
            if !out.iter().any(|c| c.language == *language) {
                out.push(Choice { pack, language: language.clone() });
            }
        };
        let all = || self.packs.iter().enumerate().flat_map(|(i, p)| p.languages.iter().map(move |l| (i, l)));
        for w in list.split(',').map(str::trim) {
            if w == "auto" {
                all().for_each(|(i, l)| put(i, l));
            } else if let Some((i, l)) = all().find(|(_, l)| w == l.as_str()).or_else(|| all().find(|(_, l)| fits(w, l))) {
                put(i, l);
            }
        }
        out
    }

    fn models(&mut self, pack: usize) -> Option<&'static Models> {
        let p = &mut self.packs[pack];
        if p.open.is_none() {
            p.open = Some(p.unpack(&self.voice)?);
        }
        let m: *const Models = &*p.open.as_ref()?.models;
        Some(unsafe { &*m })
    }

    fn guess(&mut self, sound: &[i16], choices: &[Choice]) -> Option<Guess> {
        if self.tongues.is_none() {
            let mut t = Tongues::from_bytes(&read(&self.names, 5 << 20, true)?).ok()?;
            t.set_vad(&self.voice).ok()?;
            self.tongues = Some(t);
        }
        let tongues = self.tongues.as_ref()?;
        let speech = tongues.speech(&floats(sound))?;
        if speech.is_empty() {
            return None;
        }
        let codes: Vec<&str> = choices.iter().map(|c| c.language.as_str()).collect();
        let odds = tongues.restrict(&tongues.predict(&speech, Mode::Fast), &codes);
        let mut each: Vec<f32> = choices.iter().map(|_| 0.0).collect();
        for (l, p) in tongues.languages().iter().zip(&odds) {
            if let Some(i) = codes.iter().position(|c| base(c).eq_ignore_ascii_case(base(l))) {
                each[i] += p;
            }
        }
        let best = (0..each.len()).max_by(|&a, &b| each[a].total_cmp(&each[b]).then(b.cmp(&a)))?;
        let known: f32 = each.iter().sum();
        Some(Guess { best, lead: each[best] / known.max(1e-9), known, speech: speech.len() })
    }

    fn whole(&mut self, c: &Choice, hints: &[String]) -> Option<(&'static Models, Transcription<'static>)> {
        let m = self.models(c.pack)?;
        let mut t = Transcription::new(m, &c.language, crate::DEFAULT_BEAM).ok()?;
        t.set_context_phrases(&hints.iter().map(String::as_str).collect::<Vec<_>>(), 0.0);
        Some((m, t))
    }

    fn decode(&mut self, sound: &[i16], languages: &str, hints: &[String], job: i64) -> Option<()> {
        let choices = self.wanted(languages);
        let i = if choices.len() > 1 { self.guess(sound, &choices).map_or(0, |g| g.best) } else { 0 };
        let choice = choices.get(i)?;
        if unsafe { tiny_stopped(job) } {
            return None;
        }
        let (_, mut whole) = self.whole(choice, hints)?;
        let mut said = String::new();
        for part in sound.chunks(5 * SECOND) {
            whole.push(&floats(part));
            for words in whole.by_ref() {
                add(&mut said, &words);
            }
            if unsafe { tiny_stopped(job) } {
                return None;
            }
        }
        whole.finish();
        for words in whole {
            add(&mut said, &words);
        }
        self.out.extend_from_slice(finished(&said).as_bytes());
        Some(())
    }

    fn begin(&mut self, languages: &str, hints: Vec<String>) -> Option<()> {
        self.run = None;
        let choices = self.wanted(languages);
        let mut run = Run {
            now: 0, sure: choices.len() < 2, look: SECOND / 2, choices, hints, sound: Vec::new(), live: None, whole: None,
            stands: String::new(), open: String::new(), done: String::new(),
        };
        self.turn(&mut run, 0, true)?;
        self.run = Some(run);
        Some(())
    }

    fn turn(&mut self, run: &mut Run, to: usize, live: bool) -> Option<()> {
        let c = run.choices.get(to)?;
        let (m, mut whole) = self.whole(c, &run.hints)?;
        run.done.clear();
        whole.push(&floats(&run.sound));
        for words in whole.by_ref() {
            add(&mut run.done, &words);
        }
        (run.stands, run.open) = (run.done.clone(), String::new());
        run.live = None;
        if live {
            let opt = Options { clock: Some(Box::new(|| unsafe { tiny_now() })), low_cpu: true, ..Options::default() };
            let mut s = Session::new(m, &c.language, opt).ok()?;
            s.set_context_phrases(&run.hints.iter().map(String::as_str).collect::<Vec<_>>(), 0.0);
            let from = ((whole.position() * SECOND as f32) as usize).min(run.sound.len());
            run.live = Some(s);
            run.hear(&floats(&run.sound[from..]));
        }
        run.whole = Some(whole);
        run.now = to;
        Some(())
    }

    fn feed(&mut self, sound: &[i16], last: bool) -> Option<()> {
        let mut run = self.run.take()?;
        run.sound.extend_from_slice(sound);
        if let Some(whole) = &mut run.whole {
            let pcm = floats(sound);
            whole.push(&pcm);
            for words in whole.by_ref() {
                add(&mut run.done, &words);
            }
            if !last {
                run.hear(&pcm);
            }
        }
        if run.choices.len() > 1 && (last || run.sound.len() >= run.look) {
            let to = self.guess(&run.sound, &run.choices).filter(|g| g.counts(run.sure, last)).map(|g| g.best);
            run.sure |= to.is_some();
            let step = run.sound.len() / if run.sure { 2 } else { 8 };
            run.look = run.sound.len() + step;
            if let Some(to) = to.filter(|&to| to != run.now) {
                self.turn(&mut run, to, !last)?;
            }
        }
        if last {
            let mut whole = run.whole.take()?;
            whole.finish();
            for words in whole {
                add(&mut run.done, &words);
            }
            self.out.extend_from_slice(finished(&run.done).as_bytes());
        } else {
            self.out.extend_from_slice(run.stands.as_bytes());
            self.out.push(0);
            self.out.extend_from_slice(finished(&run.open).as_bytes());
            self.run = Some(run);
        }
        Some(())
    }
}

impl Pack {
    fn unpack(&self, voice: &[u8]) -> Option<Open> {
        let map = Map::of(&self.path)?;
        let load = |lay: u8, file: &[u8]| {
            laid::expect(lay);
            let m = Models::load(Files { asr: file, vad: voice });
            laid::expect(0);
            m.ok().map(Box::new)
        };
        if map.all().starts_with(MAGIC) {
            let (h, file) = map.all().split_at_checked(HEAD)?;
            if !matches!(h[12], 1 | 2) || head(h[12], file) != h {
                unsafe { tiny_drop(self.path.as_ptr().cast()) };
                return None;
            }
            return Some(Open { models: load(h[12], file)?, _map: Some(map), file: Vec::new(), was: 0 });
        }
        let was = map.1;
        drop(map);
        let mut file = read(&self.path, 52 << 20, true)?;
        laid::lay_out(&mut file)?;
        Some(Open { models: load(laid::mine(), &file)?, _map: None, file, was })
    }
}

impl Run {
    fn hear(&mut self, pcm: &[f32]) {
        let Some(live) = &mut self.live else { return };
        for e in live.push(pcm) {
            match e {
                Event::Commit(words) => {
                    add(&mut self.stands, &words);
                    self.open.clear();
                }
                Event::Partial { open, tail } => {
                    self.open.clear();
                    add(&mut self.open, &open);
                    add(&mut self.open, &tail);
                }
                _ => {}
            }
        }
    }
}

unsafe fn bytes(s: *const c_char) -> Vec<u8> {
    unsafe { CStr::from_ptr(s) }.to_bytes_with_nul().to_vec()
}

unsafe fn text(s: *const c_char) -> String {
    String::from_utf8_lossy(unsafe { CStr::from_ptr(s) }.to_bytes()).into_owned()
}

unsafe fn hints(s: *const c_char) -> Vec<String> {
    unsafe { text(s) }.split(", ").map(str::trim).filter(|h| !h.is_empty()).map(String::from).collect()
}

unsafe fn samples<'a>(sound: *const i16, n: usize) -> &'a [i16] {
    if n == 0 { &[] } else { unsafe { core::slice::from_raw_parts(sound, n) } }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn tiny_load(voice: *const c_char, tongues: *const c_char, packs: *const *const c_char, n: usize, threads: usize) -> *mut Tiny {
    let load = || {
        let voice = read(&unsafe { bytes(voice) }, 3 << 20, true)?;
        let names = unsafe { bytes(tongues) };
        if !read(&names, 64, false)?.starts_with(b"TLID") {
            return None;
        }
        let packs = (0..n).map(|i| {
            let path = unsafe { bytes(*packs.add(i)) };
            let start = read(&path, 64 << 10, false)?;
            let Some(languages) = languages(if start.starts_with(MAGIC) { start.get(HEAD..)? } else { &start }) else {
                unsafe { tiny_drop(path.as_ptr().cast()) };
                return None;
            };
            Some(Pack { path, languages, open: None })
        });
        Some(Tiny { voice, names, tongues: None, packs: packs.collect::<Option<_>>()?, run: None, out: Vec::new() })
    };
    par::set_threads(threads);
    load().map_or(core::ptr::null_mut(), |t| Box::into_raw(Box::new(t)))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn tiny_free(t: *mut Tiny) {
    let mut t = unsafe { Box::from_raw(t) };
    t.run = None;
    for p in &t.packs {
        if let Some(Open { file, was, .. }) = p.open.as_ref().filter(|o| !o.file.is_empty()) {
            unsafe { tiny_keep(p.path.as_ptr().cast(), *was, head(laid::mine(), file).as_ptr(), file.as_ptr(), file.len()) }
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn tiny_decode(t: &mut Tiny, sound: *const i16, n: usize, languages: *const c_char, names: *const c_char, job: i64) -> bool {
    t.out.clear();
    unsafe { t.decode(samples(sound, n), &text(languages), &hints(names), job) }.is_some()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn tiny_begin(t: &mut Tiny, languages: *const c_char, names: *const c_char) -> bool {
    unsafe { t.begin(&text(languages), hints(names)) }.is_some()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn tiny_feed(t: &mut Tiny, sound: *const i16, n: usize, last: bool) -> bool {
    t.out.clear();
    t.feed(unsafe { samples(sound, n) }, last).is_some()
}

#[unsafe(no_mangle)]
extern "C" fn tiny_leave(t: &mut Tiny) {
    t.run = None;
}

#[unsafe(no_mangle)]
extern "C" fn tiny_said(t: &Tiny, n: &mut usize) -> *const u8 {
    *n = t.out.len();
    t.out.as_ptr()
}

#[unsafe(no_mangle)]
extern "C" fn tiny_broke() {
    par::reset();
    pool::reset();
}

use crate::Word;
use alloc::{string::String, vec::Vec};

pub(crate) const MIN_PARA_CHARS: usize = usize::MAX;

pub(crate) enum TinyPar {}

impl TinyPar {
    pub(crate) fn from_bytes(_: &[u8]) -> Result<TinyPar, &'static str> {
        Err("left out")
    }
    pub(crate) fn format_all(&self, _: Vec<Vec<Word>>, _: &str) -> Vec<Word> {
        match *self {}
    }
}

pub(crate) struct ParaState;

impl ParaState {
    pub(crate) fn new() -> ParaState {
        ParaState
    }
    pub(crate) fn format_piece(&mut self, para: &TinyPar, _: Vec<Word>, _: &[String], _: &str) -> Vec<Word> {
        match *para {}
    }
    pub(crate) fn reads_lookahead(&self, _: &[Word]) -> bool {
        false
    }
    pub(crate) fn split_texts(_: &[Word]) -> Vec<String> {
        Vec::new()
    }
}

pub(crate) fn decimal(s: &str) -> Option<f32> {
    let (whole, part) = s.split_once('.').unwrap_or((s, ""));
    let mut v = (0.0f64, 1.0);
    for b in whole.bytes().chain(part.bytes()) {
        v.0 = v.0 * 10.0 + char::from(b).to_digit(10)? as f64;
    }
    for _ in part.bytes() {
        v.1 *= 10.0;
    }
    Some((v.0 / v.1) as f32)
}

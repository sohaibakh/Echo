//! Speech recognition with tinyasr.

use std::io::Read;
use std::path::PathBuf;

use flate2::read::GzDecoder;
use tinyasr::{DEFAULT_BEAM, Files, Models, Transcription};

// In the exe, so that it works as a single file.
const VAD: &[u8] = include_bytes!("../models/silero_vad.onnx.gz");
const BUILT_IN: [(&str, &[u8]); 2] = [
    ("en-ru-uk.tzf.gz", include_bytes!("../models/en-ru-uk.tzf.gz")),
    ("hi-mr-ur.tzf.gz", include_bytes!("../models/hi-mr-ur.tzf.gz")),
];

pub struct Recognizer {
    models: Models,
}

impl Recognizer {
    pub fn load(pack: &Pack) -> Result<Recognizer, String> {
        let asr = match &pack.path {
            Some(path) => std::fs::read(path).map_err(|e| e.to_string()).and_then(|gz| unzip(&gz)),
            None => unzip(BUILT_IN.iter().find(|(name, _)| *name == pack.name).expect("a built-in pack").1),
        };
        let mut models = asr
            .and_then(|asr| Models::load(Files { asr: &asr, vad: &unzip(VAD)? }).map_err(String::from))
            .map_err(|e| format!("Cannot load the model {}: {e}", pack.name))?;
        // Physical cores, roughly; more than 6 don't help on models this small.
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get() / 2);
        models.set_threads(cores.clamp(1, 6));
        Ok(Recognizer { models })
    }

    /// Starts recognizing speech that is still being recorded.
    pub fn dictation(&self, lang: &str) -> Result<Dictation<'_>, String> {
        Ok(Dictation { pieces: Transcription::new(&self.models, lang, DEFAULT_BEAM)?, text: String::new() })
    }
}

/// Sentences are recognized as soon as they are over, so that only the last one is left when the speaker stops.
pub struct Dictation<'m> {
    pieces: Transcription<'m>,
    text: String,
}

impl Dictation<'_> {
    /// `pcm`: what was said next, 16 kHz mono.
    pub fn push(&mut self, pcm: &[f32]) {
        self.pieces.push(pcm);
        self.recognize();
    }

    /// The whole text. Empty if there was no speech.
    pub fn finish(mut self) -> String {
        self.pieces.finish();
        self.recognize();
        self.text
    }

    fn recognize(&mut self) {
        for w in self.pieces.by_ref().flatten() {
            if !self.text.is_empty() && !w.join {
                self.text.push(' ');
            }
            self.text.push_str(&w.text);
        }
    }
}

/// A speech model for some languages.
#[derive(Clone, Debug, PartialEq)]
pub struct Pack {
    /// The file name, which lists the languages: `hi-mr-ur.tzf.gz`.
    name: String,
    pub langs: Vec<String>,
    /// None: built into the exe.
    path: Option<PathBuf>,
}

impl Pack {
    fn new(name: &str, path: Option<PathBuf>) -> Option<Pack> {
        let langs = name.strip_suffix(".tzf.gz")?.split('-').map(String::from).collect();
        Some(Pack { name: name.into(), langs, path })
    }
}

/// The packs built in, then any others in a `models` folder next to the exe.
pub fn packs() -> Vec<Pack> {
    let mut packs: Vec<Pack> = BUILT_IN.iter().filter_map(|(name, _)| Pack::new(name, None)).collect();
    let folder = std::env::current_exe().ok().and_then(|exe| exe.parent()?.join("models").read_dir().ok());
    let mut more: Vec<Pack> = folder
        .into_iter()
        .flatten()
        .filter_map(|f| {
            let path = f.ok()?.path();
            Pack::new(path.file_name()?.to_str()?, Some(path.clone()))
        })
        .filter(|p| packs.iter().all(|b| b.name != p.name))
        .collect();
    more.sort_by(|a, b| a.name.cmp(&b.name));
    packs.extend(more);
    packs
}

fn unzip(gz: &[u8]) -> Result<Vec<u8>, String> {
    // The file ends with its unzipped size. Growing the buffer step by step would take twice the memory.
    let size = gz.last_chunk().map_or(0, |b| u32::from_le_bytes(*b) as usize);
    let mut out = Vec::with_capacity(size.min(20 * gz.len()));
    GzDecoder::new(gz).read_to_end(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transcribe(r: &Recognizer, pcm: &[f32], lang: &str) -> String {
        let mut d = r.dictation(lang).unwrap();
        d.push(pcm);
        d.finish()
    }

    #[test]
    fn transcribes_a_recording() {
        let mut wav = hound::WavReader::open(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/urdu.wav")).unwrap();
        let pcm: Vec<f32> = wav.samples::<i16>().map(|s| s.unwrap() as f32 / 32768.0).collect();
        let r = Recognizer::load(&packs()[1]).unwrap();
        let t = std::time::Instant::now();
        let text = transcribe(&r, &pcm, "ur");
        println!("{:?}: {text}", t.elapsed());
        let plain: String = text.to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == ' ').collect();
        assert_eq!(plain, "فلپائنی فوٹوگرافروں کے ساتھ چھ اغوا شدگان کو جلد رہا کر دیا گیا تھا جن میں بچے اور بوڑھے شامل تھے");
        assert_eq!(transcribe(&r, &vec![0.0; 32000], "ur"), "");
    }

    /// In small pieces as they come from the microphone, also after a silence.
    #[test]
    fn live_text_is_the_same() {
        let mut wav = hound::WavReader::open(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/urdu.wav")).unwrap();
        let pcm: Vec<f32> = wav.samples::<i16>().map(|s| s.unwrap() as f32 / 32768.0).collect();
        let r = Recognizer::load(&packs()[1]).unwrap();
        let whole = transcribe(&r, &pcm, "ur");
        for silence in [0, 3 * 16000] {
            let mut d = r.dictation("ur").unwrap();
            let said = [vec![0.0; silence], pcm.clone()].concat();
            said.chunks(1600).for_each(|c| d.push(c));
            assert_eq!(d.finish(), whole, "after {silence} samples");
        }
    }

    /// The file names must tell the truth: the app goes by them.
    #[test]
    fn packs_have_their_languages() {
        let packs = packs();
        assert!(packs.iter().any(|p| p.langs.contains(&"ur".to_string())));
        for p in packs {
            let r = Recognizer::load(&p).unwrap();
            for lang in &p.langs {
                assert_eq!(transcribe(&r, &[0.0; 16000], lang), "", "{lang} in {p:?}");
            }
        }
    }
}

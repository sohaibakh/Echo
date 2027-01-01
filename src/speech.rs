//! Speech recognition with tinyasr.

use std::fs::File;
use std::io::Read;
use std::path::PathBuf;

use flate2::read::GzDecoder;
use tinyasr::{DEFAULT_BEAM, Files, Models, Transcription, Word};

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
            Some(path) => File::open(path).map_err(|e| e.to_string()).and_then(unzip),
            None => unzip(BUILT_IN.iter().find(|(name, _)| *name == pack.name).expect("a built-in pack").1),
        };
        let mut models = asr
            .and_then(|asr| Models::load(Files { asr: &asr, vad: &unzip(VAD)? }).map_err(String::from))
            .map_err(|e| format!("Cannot load the model {}: {e}", pack.name))?;
        // Physical cores, roughly; more than 8 doesn't help on models this small.
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get() / 2);
        models.set_threads(cores.clamp(1, 8));
        Ok(Recognizer { models })
    }

    /// `pcm`: 16 kHz mono. Empty if there is no speech in it.
    pub fn transcribe(&self, pcm: &[f32], lang: &str) -> Result<String, String> {
        let mut t = Transcription::new(&self.models, lang, DEFAULT_BEAM)?;
        t.push(pcm);
        t.finish();
        Ok(join(t.flatten()))
    }
}

fn join(words: impl Iterator<Item = Word>) -> String {
    let mut text = String::new();
    for w in words {
        if !text.is_empty() && !w.join {
            text.push(' ');
        }
        text.push_str(&w.text);
    }
    text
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

fn unzip(gz: impl Read) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    GzDecoder::new(gz).read_to_end(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transcribes_a_recording() {
        let mut wav = hound::WavReader::open(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/urdu.wav")).unwrap();
        let rate = wav.spec().sample_rate;
        let pcm: Vec<f32> = wav.samples::<i16>().map(|s| s.unwrap() as f32 / 32768.0).collect();
        let r = Recognizer::load(&packs()[1]).unwrap();
        let pcm = crate::resample::to_16k(&pcm, rate);
        let t = std::time::Instant::now();
        let text = r.transcribe(&pcm, "ur").unwrap();
        println!("{:?}: {text}", t.elapsed());
        let plain: String = text.to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == ' ').collect();
        assert_eq!(plain, "فلپائنی فوٹوگرافروں کے ساتھ چھ اغوا شدگان کو جلد رہا کر دیا گیا تھا جن میں بچے اور بوڑھے شامل تھے");
        assert_eq!(r.transcribe(&vec![0.0; 32000], "ur").unwrap(), "");
    }

    /// The file names must tell the truth: the app goes by them.
    #[test]
    fn packs_have_their_languages() {
        let packs = packs();
        assert!(packs.iter().any(|p| p.langs.contains(&"ur".to_string())));
        for p in packs {
            let r = Recognizer::load(&p).unwrap();
            for lang in &p.langs {
                assert_eq!(r.transcribe(&[0.0; 16000], lang).unwrap(), "", "{lang} in {p:?}");
            }
        }
    }
}

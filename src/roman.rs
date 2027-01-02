//! Roman Urdu from the Devanagari the Hindi model writes: the letters, in the spellings people chat in.
//!
//! Devanagari writes a short "a" after every consonant unless told otherwise, also where none is said (करना is "karna",
//! not "karana"), so the silent ones have to be found.

/// Words whose usual spelling the letters don't give.
const WORDS: &[(&str, &str)] = &[
    ("है", "hai"), ("हैं", "hain"), ("में", "mein"), ("मैं", "main"), ("नहीं", "nahi"), ("हूँ", "hoon"), ("हूं", "hoon"),
    ("हाँ", "haan"), ("हां", "haan"), ("यह", "ye"), ("वह", "wo"), ("वो", "wo"), ("क्या", "kya"), ("क्यों", "kyun"),
    ("क्योंकि", "kyunke"), ("और", "aur"), ("लेकिन", "lekin"), ("अच्छा", "acha"), ("अच्छी", "achi"), ("अच्छे", "ache"),
    ("बहुत", "bohat"), ("पहले", "pehle"), ("रह", "reh"), ("कह", "keh"), ("रहना", "rehna"), ("कहना", "kehna"),
    ("रहता", "rehta"), ("रहती", "rehti"), ("रहते", "rehte"), ("कहता", "kehta"), ("कहती", "kehti"), ("कहते", "kehte"),
    ("शहर", "shehar"), ("छह", "chhe"), ("जिनमें", "jinmein"), ("उनमें", "unmein"), ("इनमें", "inmein"),
    ("यहाँ", "yahan"), ("यहां", "yahan"), ("वहाँ", "wahan"), ("वहां", "wahan"), ("कहाँ", "kahan"), ("कहां", "kahan"),
    ("लिए", "liye"), ("लिये", "liye"), ("गए", "gaye"), ("गई", "gayi"), ("आई", "aayi"), ("आए", "aaye"), ("आया", "aaya"),
    ("हुआ", "hua"), ("हुई", "hui"), ("हुए", "hue"), ("ज्यादा", "zyada"), ("ज़्यादा", "zyada"), ("ठीक", "theek"),
    ("सिर्फ", "sirf"), ("सिर्फ़", "sirf"), ("तरफ", "taraf"), ("साफ", "saaf"), ("माफ", "maaf"), ("वक्त", "waqt"),
    ("वक़्त", "waqt"), ("फिर", "phir"),
    // English words, which are common in speech
    ("मीटिंग", "meeting"), ("ऑफिस", "office"), ("ऑफ़िस", "office"), ("फोन", "phone"), ("फ़ोन", "phone"),
    ("टाइम", "time"), ("प्लीज", "please"), ("प्लीज़", "please"), ("सर", "sir"), ("ओके", "ok"), ("ईमेल", "email"),
    ("मेल", "mail"), ("मैसेज", "message"), ("रिपोर्ट", "report"), ("कॉल", "call"), ("लिंक", "link"),
    ("फाइल", "file"), ("फ़ाइल", "file"), ("वीडियो", "video"), ("मोबाइल", "mobile"), ("कंप्यूटर", "computer"),
    ("ऑनलाइन", "online"), ("स्कूल", "school"), ("डॉक्टर", "doctor"), ("प्रोजेक्ट", "project"), ("अपडेट", "update"),
];

const VIRAMA: char = '\u{94D}';
const NUKTA: char = '\u{93C}';

struct Syllable {
    /// Empty for a vowel on its own.
    consonant: &'static str,
    vowel: Vowel,
    nasal: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Vowel {
    None,
    /// The one every consonant has unless told otherwise; it may be silent.
    Inherent,
    LongA,
    LongI,
    LongU,
    Other(&'static str),
}

/// Rewrites the Devanagari in `text`; the rest stays as it is.
pub fn romanize(text: &str) -> String {
    let mut out = String::new();
    let mut word = String::new();
    for c in text.chars() {
        if matches!(c, '\u{900}'..='\u{963}' | '\u{971}'..='\u{97F}' | '\u{200C}' | '\u{200D}') {
            word.push(c);
            continue;
        }
        push_word(&mut out, &word);
        word.clear();
        match c {
            '।' | '॥' => out.push('.'),
            '०'..='९' => out.push(char::from(b'0' + (c as u32 - '०' as u32) as u8)),
            _ => out.push(c),
        }
    }
    push_word(&mut out, &word);
    out
}

fn push_word(out: &mut String, word: &str) {
    if let Some((_, roman)) = WORDS.iter().find(|(w, _)| *w == word) {
        out.push_str(roman);
        return;
    }
    let mut s = syllables(word);
    drop_silent(&mut s);
    spell(out, &s);
}

fn syllables(word: &str) -> Vec<Syllable> {
    let mut out: Vec<Syllable> = vec![];
    for c in word.chars() {
        if let Some(consonant) = consonant(c) {
            out.push(Syllable { consonant, vowel: Vowel::Inherent, nasal: false });
        } else if let Some(vowel) = vowel(c) {
            out.push(Syllable { consonant: "", vowel, nasal: false });
        } else if let Some(last) = out.last_mut() {
            match c {
                NUKTA => last.consonant = dotted(last.consonant),
                VIRAMA => last.vowel = Vowel::None,
                'ं' | 'ँ' => last.nasal = true,
                'ः' => {}
                _ => last.vowel = sign(c).unwrap_or(last.vowel),
            }
        }
    }
    out
}

/// The usual rule for Hindi: an "a" is silent at the end of a word, and between two syllables that have vowels.
fn drop_silent(s: &mut [Syllable]) {
    let n = s.len();
    if n < 2 {
        return;
    }
    let last = &s[n - 1];
    // "bhartiya" keeps it
    let after_i = last.consonant == "y" && matches!(s[n - 2].vowel, Vowel::LongI | Vowel::Other("i"));
    if last.vowel == Vowel::Inherent && !last.nasal && !after_i {
        s[n - 1].vowel = Vowel::None;
    }
    for i in (1..n - 1).rev() {
        if s[i].vowel == Vowel::Inherent
            && !s[i].nasal
            && !s[i].consonant.is_empty()
            && s[i - 1].vowel != Vowel::None
            && s[i + 1].vowel != Vowel::None
            && !s[i + 1].consonant.is_empty()
        {
            s[i].vowel = Vowel::None;
        }
    }
}

fn spell(out: &mut String, s: &[Syllable]) {
    for (i, syllable) in s.iter().enumerate() {
        let next = s.get(i + 1);
        // a doubled "ch" is written once: बच्चे "bache", अच्छ "achh"
        let doubled = syllable.consonant == "ch" && syllable.vowel == Vowel::None && next.is_some_and(|n| n.consonant.starts_with("ch"));
        if !doubled {
            out.push_str(syllable.consonant);
        }
        // one more syllable, which is only a consonant: "baat", "cheez"
        let before_final = i + 2 == s.len() && next.is_some_and(|n| n.vowel == Vowel::None);
        out.push_str(match syllable.vowel {
            Vowel::None => "",
            Vowel::Inherent => "a",
            Vowel::LongA if i == 0 && (before_final || s.len() == 1 && syllable.consonant.is_empty()) => "aa",
            Vowel::LongA => "a",
            Vowel::LongI if before_final => "ee",
            Vowel::LongI => "i",
            Vowel::LongU if before_final => "oo",
            Vowel::LongU => "u",
            Vowel::Other(v) => v,
        });
        if syllable.nasal {
            let labial = next.is_some_and(|n| matches!(n.consonant, "p" | "ph" | "b" | "bh" | "m"));
            out.push(if labial { 'm' } else { 'n' });
        }
    }
}

fn consonant(c: char) -> Option<&'static str> {
    Some(match c {
        'क' => "k", 'ख' => "kh", 'ग' => "g", 'घ' => "gh", 'ङ' | 'ञ' | 'ण' | 'न' => "n", 'च' => "ch", 'छ' => "chh",
        'ज' => "j", 'झ' => "jh", 'ट' | 'त' => "t", 'ठ' | 'थ' => "th", 'ड' | 'द' => "d", 'ढ' | 'ध' => "dh", 'प' => "p",
        'फ' => "ph", 'ब' => "b", 'भ' => "bh", 'म' => "m", 'य' => "y", 'र' => "r", 'ल' | 'ळ' => "l", 'व' => "w",
        'श' | 'ष' => "sh", 'स' => "s", 'ह' => "h",
        // with the dot already in
        '\u{958}' => "q", '\u{959}' => "kh", '\u{95A}' => "gh", '\u{95B}' => "z", '\u{95C}' => "r", '\u{95D}' => "rh",
        '\u{95E}' => "f", '\u{95F}' => "y",
        _ => return None,
    })
}

/// A dot under a letter makes the sounds Hindi took from Persian and Arabic.
fn dotted(consonant: &'static str) -> &'static str {
    match consonant {
        "k" => "q",
        "g" => "gh",
        "j" => "z",
        "d" => "r",
        "dh" => "rh",
        "ph" => "f",
        other => other,
    }
}

/// A vowel on its own.
fn vowel(c: char) -> Option<Vowel> {
    Some(match c {
        'अ' => Vowel::Other("a"),
        'आ' => Vowel::LongA,
        'इ' => Vowel::Other("i"),
        'ई' => Vowel::LongI,
        'उ' => Vowel::Other("u"),
        'ऊ' => Vowel::LongU,
        'ऋ' => Vowel::Other("ri"),
        'ए' | 'ऍ' => Vowel::Other("e"),
        'ऐ' => Vowel::Other("ai"),
        'ओ' | 'ऑ' => Vowel::Other("o"),
        'औ' => Vowel::Other("au"),
        _ => return None,
    })
}

/// A vowel after a consonant.
fn sign(c: char) -> Option<Vowel> {
    Some(match c {
        'ा' => Vowel::LongA,
        'ि' => Vowel::Other("i"),
        'ी' => Vowel::LongI,
        'ु' => Vowel::Other("u"),
        'ू' => Vowel::LongU,
        'ृ' => Vowel::Other("ri"),
        'े' | 'ॅ' => Vowel::Other("e"),
        'ै' => Vowel::Other("ai"),
        'ो' | 'ॉ' => Vowel::Other("o"),
        'ौ' => Vowel::Other("au"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::romanize;

    #[test]
    fn words() {
        for (from, to) in [
            ("आप कैसे हैं", "aap kaise hain"),
            ("मेरा नाम क्या है", "mera naam kya hai"),
            ("करना समझना लड़की मतलब", "karna samajhna larki matlab"),
            ("बात चीज़ दूर", "baat cheez door"),
            ("पानी खाना ज़रूर", "pani khana zaroor"),
            ("बच्चे अच्छा फ़िल्म", "bache acha film"),
            ("न आ भारतीय", "na aa bhartiya"),
            ("ठीक है, १० बजे।", "theek hai, 10 baje."),
            ("OK 5 बजे meeting", "OK 5 baje meeting"),
        ] {
            assert_eq!(romanize(from), to, "{from}");
        }
    }

    /// What the Hindi model wrote for `tests/urdu.wav`.
    #[test]
    fn a_sentence() {
        assert_eq!(
            romanize("के साथ छह अगवा शुद्गान को जल्द रहा कर दिया गया था जिनमें बच्चे और बूढ़े शामिल थे."),
            "ke saath chhe agwa shudgan ko jald raha kar diya gaya tha jinmein bache aur burhe shamil the."
        );
    }
}

//! Puts right what the recognizer always gets wrong: a list inside the program, and the one of the person.

use std::path::PathBuf;

use anyhow::{Context, Result, bail};

const OURS: &str = include_str!("words.txt");

/// What was heard, in small letters, and what was meant.
type Pair = (Vec<String>, String);

/// The longest first.
#[derive(Clone, Default)]
pub struct Words {
    theirs: Vec<Pair>,
    ours: Vec<Pair>,
}

impl Words {
    /// The list inside, and `~/.config/aloud/words.txt`, which wins.
    pub fn load() -> Result<Self> {
        let path =
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config/aloud/words.txt");
        let theirs = match std::fs::read_to_string(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            read => read.with_context(|| format!("could not read {}", path.display()))?,
        };
        let theirs = Self::read(&theirs).with_context(|| path.display().to_string())?;
        Ok(Self { theirs, ours: Self::read(OURS)? })
    }

    fn read(text: &str) -> Result<Vec<Pair>> {
        let mut all = Vec::new();
        for (at, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((meant, heard)) = line.split_once('=').filter(|(meant, _)| !meant.trim().is_empty())
            else {
                bail!("line {}: write `meant = heard, heard`", at + 1);
            };
            for heard in heard.split(',') {
                let heard: Vec<_> = heard.split_whitespace().map(str::to_lowercase).collect();
                if !heard.is_empty() {
                    all.push((heard, meant.trim().to_string()));
                }
            }
        }
        all.sort_by_key(|(heard, _)| std::cmp::Reverse(heard.len()));
        Ok(all)
    }

    /// Whole words only, whatever their capitals; the punctuation around them stays.
    pub fn fix(&self, text: &str) -> String {
        let tokens: Vec<_> = text.split_whitespace().map(split).collect();
        let small: Vec<_> = tokens.iter().map(|(_, word, _)| word.to_lowercase()).collect();
        let find = |list: &[Pair], at: usize| {
            let fits = |(heard, _): &&Pair| {
                let end = at + heard.len();
                small.get(at..end) == Some(&heard[..])
                    // a comma or a stop between them: not one expression
                    && tokens[at..end - 1].iter().all(|token| token.2.is_empty())
                    && tokens[at + 1..end].iter().all(|token| token.0.is_empty())
            };
            list.iter().find(fits).cloned()
        };
        let mut out = Vec::new();
        let mut at = 0;
        while at < tokens.len() {
            // ours may not cover a word that is in the list of the person
            let ours = || {
                find(&self.ours, at)
                    .filter(|(heard, _)| (at..at + heard.len()).all(|at| find(&self.theirs, at).is_none()))
            };
            let found = find(&self.theirs, at).or_else(ours);
            let (count, word) =
                found.as_ref().map_or((1, tokens[at].1), |(heard, meant)| (heard.len(), meant.as_str()));
            out.push(format!("{}{word}{}", tokens[at].0, tokens[at + count - 1].2));
            at += count;
        }
        out.join(" ")
    }
}

/// What is before the word, the word, and what is after it.
fn split(token: &str) -> (&str, &str, &str) {
    let word = token.trim_start_matches(|x: char| !x.is_alphanumeric());
    let before = &token[..token.len() - word.len()];
    let middle = word.trim_end_matches(|x: char| !x.is_alphanumeric());
    (before, middle, &word[middle.len()..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_mistakes() {
        let words = Words { ours: Words::read(OURS).unwrap(), ..Default::default() };
        for (heard, meant) in [
            ("Alaude, para", "Aloud, para"),
            ("Tipo, o Laudi ele não tá pegando, né?", "Tipo, o Aloud ele não tá pegando, né?"),
            ("um pool request da 0.1.", "um pull request da 0.1."),
            ("a instalação é pelo bril.", "a instalação é pelo brew."),
            ("mande executar a Loud skill.", "mande executar aloud skill."),
            ("muda ali na LED page", "muda ali na landing page"),
            ("a questão do Brew, Brio Stalw.", "a questão do Brew, brew install."),
            ("Sem comit na main... \"comit\"", "Sem commit na main... \"commit\""),
        ] {
            assert_eq!(words.fix(heard), meant);
        }
    }

    #[test]
    fn leaves_the_rest() {
        let words = Words { ours: Words::read(OURS).unwrap(), ..Default::default() };
        for text in [
            "O laudo do médico, o aplauso e o Bombril.",
            "pool, request",
            "...",
            "",
            "speak out loud",
            "magna cum laude",
            "We should just fire him.",
        ] {
            assert_eq!(words.fix(text), text);
        }
    }

    #[test]
    fn list_of_the_person() {
        let theirs = Words::read("# mine\n\nbili-mono = Bilimono, billy mono\nLaudi = laudi\n").unwrap();
        let words = Words { theirs, ours: Words::read(OURS).unwrap() };
        assert_eq!(words.fix("a Laudi chegou, a laude não"), "a Laudi chegou, Aloud não");
        assert_eq!(words.fix("Vive no Billy Mono, no bilimono."), "Vive no bili-mono, no bili-mono.");
        assert!(Words::read("no equals sign").is_err() && Words::read(" = x").is_err());
    }
}

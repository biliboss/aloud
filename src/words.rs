//! Puts right what the recognizer always gets wrong: the dictionary inside the program, and the one of the person.

use std::path::PathBuf;

use anyhow::{Context, Result, bail};

const OURS: &[&str] = &[
    include_str!("../dictionary/aloud.yaml"),
    include_str!("../dictionary/git.yaml"),
    include_str!("../dictionary/tools.yaml"),
    include_str!("../dictionary/web.yaml"),
];

/// What was heard, in small letters, and what was meant.
type Pair = (Vec<String>, String);

/// The longest first.
#[derive(Clone, Default)]
pub struct Words {
    theirs: Vec<Pair>,
    ours: Vec<Pair>,
}

impl Words {
    /// Ours, and every `.yaml` in `~/.config/aloud/dictionary`, which wins.
    pub fn load() -> Result<Self> {
        let folder =
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config/aloud/dictionary");
        let files = match std::fs::read_dir(&folder) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            files => files
                .and_then(|files| files.map(|file| Ok(file?.path())).collect::<std::io::Result<Vec<_>>>())
                .with_context(|| format!("could not read {}", folder.display()))?,
        };
        let mut theirs = Vec::new();
        for path in
            files.iter().filter(|path| path.extension().is_some_and(|end| end == "yaml" || end == "yml"))
        {
            let text = std::fs::read_to_string(path);
            let text = text.with_context(|| format!("could not read {}", path.display()))?;
            theirs.extend(read(&text).with_context(|| path.display().to_string())?);
        }
        Ok(Self { theirs: longest_first(theirs), ours: ours()? })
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

fn ours() -> Result<Vec<Pair>> {
    let all: Result<Vec<_>> = OURS.iter().map(|text| read(text)).collect();
    Ok(longest_first(all?.concat()))
}

fn longest_first(mut all: Vec<Pair>) -> Vec<Pair> {
    all.sort_by_key(|(heard, _)| std::cmp::Reverse(heard.len()));
    all
}

/// The part of YAML that a dictionary needs: a name, and under it, or in `[a, b]`, how it is heard.
fn read(text: &str) -> Result<Vec<Pair>> {
    let mut all = Vec::new();
    let mut meant: Option<String> = None;
    for (at, line) in text.lines().enumerate() {
        let wrong = || format!("line {}: write `meant:`, and under it `  - heard`", at + 1);
        let line = if line.trim_start().starts_with('#') { "" } else { line };
        let line = line.split_once(" #").map_or(line, |(line, _)| line).trim_end();
        if line.is_empty() || line == "---" {
            continue;
        }
        let heard = if let Some(heard) = line.trim_start().strip_prefix("- ") {
            vec![heard]
        } else {
            let (name, heard) = match line.strip_suffix(':') {
                Some(name) => (name, ""),
                None => line.split_once(": ").with_context(wrong)?,
            };
            if line.starts_with(char::is_whitespace) || plain(name).is_empty() {
                bail!(wrong());
            }
            meant = Some(plain(name).into());
            let heard = heard.trim();
            match heard.strip_prefix('[') {
                Some(list) => list.strip_suffix(']').with_context(wrong)?.split(',').collect(),
                None => vec![heard],
            }
        };
        let meant = meant.as_ref().with_context(wrong)?;
        for heard in heard {
            let heard: Vec<_> = plain(heard).split_whitespace().map(str::to_lowercase).collect();
            if !heard.is_empty() {
                all.push((heard, meant.clone()));
            }
        }
    }
    Ok(all)
}

/// Without the quotes around it.
fn plain(text: &str) -> &str {
    let text = text.trim();
    ['"', '\''].iter().find_map(|quote| text.strip_prefix(*quote)?.strip_suffix(*quote)).unwrap_or(text)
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
        let words = Words { ours: ours().unwrap(), ..Default::default() };
        for (heard, meant) in [
            ("Alaude, para", "Aloud, para"),
            ("Tipo, o Laude ele não tá pegando, né?", "Tipo, o Aloud ele não tá pegando, né?"),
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
        let words = Words { ours: ours().unwrap(), ..Default::default() };
        for text in [
            "O laudo do médico, o aplauso e o Bombril.",
            "pool, request",
            "...",
            "",
            "speak out loud",
            "magna cum laude",
            "Laudi and a lending page",
            "We should just fire him.",
        ] {
            assert_eq!(words.fix(text), text);
        }
    }

    #[test]
    fn list_of_the_person() {
        let theirs = "# mine\n\nmy-repo: [Myrepo, 'my rep oh']  # two\n\"Laude\":\n  - laude\n";
        let words = Words { theirs: longest_first(read(theirs).unwrap()), ours: ours().unwrap() };
        assert_eq!(words.fix("a Laude chegou, o alaude não"), "a Laude chegou, o Aloud não");
        assert_eq!(words.fix("It is in My Rep Oh, in myrepo."), "It is in my-repo, in my-repo.");
        for bad in ["no colon", "  - nothing above", ": [x]", "x: [a, b", "  in: deep"] {
            assert!(read(bad).is_err(), "{bad}");
        }
    }
}

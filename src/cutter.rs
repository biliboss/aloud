//! Text in pieces, sentences out.

/// Cuts the text where a voice would breathe. The first piece may end at a comma, to start sooner.
#[derive(Default)]
pub struct Cutter {
    text: String,
    started: bool,
}

impl Cutter {
    pub fn push(&mut self, more: &str) -> Vec<String> {
        self.text.push_str(more);
        let mut out = Vec::new();
        while let Some(end) = self.end() {
            let rest = self.text.split_off(end);
            out.extend(clean(&std::mem::replace(&mut self.text, rest)));
            self.started = true;
        }
        out
    }

    pub fn rest(&mut self) -> Option<String> {
        clean(&std::mem::take(&mut self.text))
    }

    fn end(&self) -> Option<usize> {
        let mut letters = self.text.char_indices().peekable();
        while let Some((at, letter)) = letters.next() {
            let end = at + letter.len_utf8();
            // the space after it is what tells "14.5" from the end of a sentence
            let space = letters.peek().is_some_and(|(_, next)| next.is_whitespace());
            let stop =
                matches!(letter, '.' | '!' | '?' | '…' | ':' | ';') && space && !title(&self.text[..at]);
            let comma = letter == ',' && space && !self.started && at >= 24;
            if stop || comma || letter == '\n' {
                return Some(end);
            }
        }
        None
    }
}

/// The whole letters of what came; a letter cut in two stays for the next time.
pub fn text(bytes: &mut Vec<u8>) -> String {
    let whole = match std::str::from_utf8(bytes) {
        Err(error) if error.error_len().is_none() => error.valid_up_to(),
        _ => bytes.len(),
    };
    String::from_utf8_lossy(&bytes.drain(..whole).collect::<Vec<u8>>()).into_owned()
}

/// "Dr." and the like do not end a sentence.
fn title(before: &str) -> bool {
    let word = before.rsplit(char::is_whitespace).next().unwrap_or_default().to_lowercase();
    ["dr", "dra", "sr", "sra", "av", "r", "ex", "prof", "profa", "mr", "mrs", "ms", "st", "vs", "sig"]
        .contains(&word.as_str())
}

/// Without the marks a voice would read or stumble on; none when there is nothing to say.
fn clean(text: &str) -> Option<String> {
    let text = text.replace(['*', '#', '`'], "").replace(['_', '—'], " ");
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    text.chars().any(char::is_alphanumeric).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(text: &str) -> Vec<String> {
        let mut cutter = Cutter::default();
        // letter by letter, the worst way it can come
        let mut out: Vec<String> = text.chars().flat_map(|c| cutter.push(&c.to_string())).collect();
        out.extend(cutter.rest());
        out
    }

    #[test]
    fn cuts_where_a_voice_breathes() {
        assert_eq!(cut("Hi! All good? Yes."), ["Hi!", "All good?", "Yes."]);
        assert_eq!(
            cut("It costs 14.5 million. Dr. Ana knows."),
            ["It costs 14.5 million.", "Dr. Ana knows."]
        );
        assert_eq!(cut("**Hi**\n\n- one"), ["Hi", "- one"]);
        assert_eq!(cut("It failed—again. See `my_file`."), ["It failed again.", "See my file."]);
        assert_eq!(cut("— ... "), Vec::<String>::new());
    }

    #[test]
    fn only_the_first_piece_ends_at_a_comma() {
        let text = "Well, you have three things to do today, and the first is to call the client, who waits.";
        assert_eq!(
            cut(text),
            ["Well, you have three things to do today,", "and the first is to call the client, who waits."]
        );
    }
}

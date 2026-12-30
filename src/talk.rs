//! Whose turn it is. Events in, orders out: no sound, no network, no clock, so every rule here has a test.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Who {
    You,
    Ai,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub who: Who,
    pub text: String,
}

/// What the rest of the program must do now. `turn` numbers the answers: what comes late from an old one is dropped.
#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    /// Send the history to the model.
    Ask {
        turn: u64,
    },
    /// Send `asking` to the model before it is sure that you finished. Nothing of the answer may be heard yet.
    Guess {
        turn: u64,
    },
    /// The guess was right: play what is ready.
    Go,
    /// Turn this into sound.
    Say {
        turn: u64,
        sentence: usize,
        text: String,
    },
    /// Lower the voice: somebody may be speaking.
    Duck,
    Unduck,
    /// Stop the sound and the model, now.
    Hush,
}

struct Sentence {
    text: String,
    samples: usize,
}

#[derive(Default)]
struct Answer {
    sentences: Vec<Sentence>,
    /// The model has nothing more to say.
    complete: bool,
    /// Sentences whose sound is all made.
    made: usize,
    played: usize,
}

struct Guess {
    said: Vec<String>,
    answer: Answer,
}

#[derive(Default)]
pub struct Talk {
    /// Said with this word, nothing is guessed: it is not for the model.
    pub magic: String,
    history: Vec<Message>,
    turn: u64,
    answer: Option<Answer>,
    ducked: bool,
    /// You make a pause.
    quiet: bool,
    /// Words since the last finished sentence.
    hearing: String,
    guess: Option<Guess>,
}

/// What people say to show that they listen. It lowers the voice and does not stop it.
const LISTENING: &[&str] = &[
    // en
    "mhm", "uh", "huh", "hm", "hmm", "mm", "yeah", "yes", "yep", "ok", "okay", "right", "sure", "ah", "oh",
    // pt, es, it
    "aham", "ahã", "uhum", "hum", "ã", "tá", "certo", "isso", "entendi", "legal", "é", "sim", "sei", "sí",
    "ajá", "vale", "claro", "ya", "sì", "già", "capito",
];

fn only_listening(text: &str) -> bool {
    words(text).all(|word| LISTENING.contains(&word.as_str()))
}

/// What is before the magic word and after it, if it is there: with a wrong letter in each five, or in pieces.
/// In pieces it must be almost exact: "abra cada abra" is the word, and "abra cada aba" is Portuguese for "open each tab".
pub fn around<'a>(text: &'a str, magic: &str) -> Option<(&'a str, &'a str)> {
    let magic: Vec<char> = words(magic).collect::<String>().chars().collect();
    if magic.is_empty() {
        return None;
    }
    // where each word begins and ends
    let mut places: Vec<(usize, usize)> = Vec::new();
    for (at, c) in text.char_indices().filter(|(_, c)| c.is_alphanumeric()) {
        match places.last_mut() {
            Some(place) if place.1 == at => place.1 += c.len_utf8(),
            _ => places.push((at, at + c.len_utf8())),
        }
    }
    let once = |word: &[char]| {
        let mut word = word.to_vec();
        word.dedup();
        word
    };
    let found = (1..=4).flat_map(|count| places.windows(count)).filter_map(|part| {
        let pieces: Vec<String> = part.iter().map(|(from, to)| text[*from..*to].to_lowercase()).collect();
        let joined: Vec<char> = pieces.concat().chars().collect();
        let errors = wrong(&joined, &magic);
        let long = pieces.iter().any(|piece| piece.chars().count() >= 6);
        let good = match part.len() {
            1 => errors <= magic.len() / 5,
            _ => once(&joined) == once(&magic) || (errors <= 1 && long),
        };
        good.then_some((errors, part[0].0, part[part.len() - 1].1))
    });
    let (_, from, to) = found.min_by_key(|(errors, ..)| *errors)?;
    let before = text[..from].trim_end_matches(|c: char| c.is_whitespace() || ",;:-–—".contains(c));
    let before = if words(before).next().is_some() { before } else { "" };
    Some((before, text[to..].trim_start_matches(|c: char| !c.is_alphanumeric())))
}

/// Letters to change, add or take away to make one from the other.
fn wrong(one: &[char], other: &[char]) -> usize {
    let mut row: Vec<usize> = (0..=other.len()).collect();
    for (i, a) in one.iter().enumerate() {
        let mut before = row[0];
        row[0] = i + 1;
        for (j, b) in other.iter().enumerate() {
            let change = before + usize::from(a != b);
            before = row[j + 1];
            row[j + 1] = change.min(row[j] + 1).min(before + 1);
        }
    }
    row[other.len()]
}

fn words(text: &str) -> impl Iterator<Item = String> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).map(str::to_lowercase)
}

impl Talk {
    pub fn history(&self) -> &[Message] {
        &self.history
    }

    pub fn turn(&self) -> u64 {
        self.turn
    }

    /// The answer is being thought, made or played.
    pub fn answering(&self) -> bool {
        self.answer.is_some()
    }

    /// The model answers what may not be all you had to say.
    pub fn guessing(&self) -> bool {
        self.guess.is_some()
    }

    /// The guess came to nothing: the finished sentence will ask again.
    pub fn forget_guess(&mut self) {
        self.guess = None;
    }

    /// A voice, no words yet.
    pub fn voice(&mut self, on: bool) -> Option<Order> {
        // when it ends, the volume comes back also with no answer: the next one needs it
        if self.ducked == on || (on && self.answer.is_none()) {
            return None;
        }
        self.ducked = on;
        Some(if on { Order::Duck } else { Order::Unduck })
    }

    /// A pause, that may be the end or not.
    pub fn quiet(&mut self, on: bool) -> Option<Order> {
        self.quiet = on;
        self.pause()
    }

    /// Words you are saying, not final.
    pub fn hearing(&mut self, text: &str) -> Vec<Order> {
        self.hearing = text.into();
        let mut orders = Vec::new();
        if self.answer.is_some() {
            if only_listening(text) {
                return orders;
            }
            self.stop();
            orders.push(Order::Hush);
        } else if !self.quiet
            && self.guess.take_if(|guess| !words(text).eq(guess.said.iter().cloned())).is_some()
        {
            // you go on: the answer to half of it is of no use
            self.turn += 1;
            orders.push(Order::Hush);
        }
        orders.extend(self.pause());
        orders
    }

    /// You are quiet, and perhaps finished: ask now. To be sure takes up to two seconds more.
    fn pause(&mut self) -> Option<Order> {
        let said: Vec<String> = words(&self.hearing).collect();
        if !self.quiet
            || self.answer.is_some()
            || said.is_empty()
            || around(&self.hearing, &self.magic).is_some()
            || self.guess.as_ref().is_some_and(|guess| guess.said == said)
        {
            return None;
        }
        self.turn += 1;
        self.guess = Some(Guess { said, answer: Answer::default() });
        Some(Order::Guess { turn: self.turn })
    }

    /// They paused it, or came back: what was being said, thought or heard is over.
    pub fn drop_all(&mut self) -> Order {
        self.stop();
        (self.guess, self.quiet) = (None, false);
        self.hearing.clear();
        Order::Hush
    }

    /// The history, with the words that may still change.
    pub fn asking(&self) -> Vec<Message> {
        let mut history = self.history.clone();
        add(&mut history, self.hearing.trim());
        history
    }

    /// You finished a sentence.
    pub fn said(&mut self, text: &str) -> Vec<Order> {
        self.hearing.clear();
        let text = text.trim();
        if words(text).next().is_none() || (self.answer.is_some() && only_listening(text)) {
            return Vec::new();
        }
        let mut orders = Vec::new();
        let guess = self.guess.take();
        if self.answer.is_some() {
            self.stop();
            orders.push(Order::Hush);
        }
        add(&mut self.history, text);
        match guess {
            Some(guess) if words(text).eq(guess.said.iter().cloned()) => {
                self.answer = Some(guess.answer);
                self.close();
                orders.push(Order::Go);
            }
            wrong => {
                if wrong.is_some() {
                    orders.push(Order::Hush);
                }
                self.turn += 1;
                self.answer = Some(Answer::default());
                orders.push(Order::Ask { turn: self.turn });
            }
        }
        orders
    }

    /// The answer to this turn, also when it is a guess.
    fn of(&mut self, turn: u64) -> Option<&mut Answer> {
        let answer = self.answer.as_mut().or(self.guess.as_mut().map(|guess| &mut guess.answer));
        answer.filter(|_| turn == self.turn)
    }

    /// A line to speak that answers nothing: it joins what is being spoken.
    pub fn line(&mut self, text: &str) -> Option<Order> {
        if self.answer.is_none() {
            self.turn += 1;
            self.guess = None;
            self.answer = Some(Answer { complete: true, ..Default::default() });
        }
        self.sentence(self.turn, text)
    }

    /// Less than `samples` wait to be heard: time to make more. Without this a book would be made all at once.
    pub fn hungry(&self, samples: usize) -> bool {
        self.answer.as_ref().is_none_or(|answer| {
            let total: usize = answer.sentences.iter().map(|sentence| sentence.samples).sum();
            answer.made == answer.sentences.len() && total < answer.played + samples
        })
    }

    /// The model wrote one more sentence.
    pub fn sentence(&mut self, turn: u64, text: &str) -> Option<Order> {
        let answer = self.of(turn)?;
        answer.sentences.push(Sentence { text: text.into(), samples: 0 });
        Some(Order::Say { turn, sentence: answer.sentences.len() - 1, text: text.into() })
    }

    pub fn answer_complete(&mut self, turn: u64) {
        if let Some(answer) = self.of(turn) {
            answer.complete = true;
        }
        self.close();
    }

    /// Sound made for a sentence; `last` when it is the end of it. False: it is from an old turn, throw it away.
    pub fn made(&mut self, turn: u64, sentence: usize, samples: usize, last: bool) -> bool {
        let Some(answer) = self.of(turn) else { return false };
        answer.sentences[sentence].samples += samples;
        answer.made += usize::from(last);
        self.close();
        true
    }

    /// How many samples of this answer have left the speaker.
    pub fn played(&mut self, samples: usize) {
        if let Some(answer) = &mut self.answer {
            answer.played = samples;
        }
        self.close();
    }

    /// The answer ends when all of it was heard.
    fn close(&mut self) {
        let Some(answer) = &self.answer else { return };
        let total: usize = answer.sentences.iter().map(|sentence| sentence.samples).sum();
        if answer.complete && answer.made == answer.sentences.len() && answer.played >= total {
            self.finish("");
        }
    }

    fn stop(&mut self) {
        self.finish(" —");
        // the order to hush brings the volume back
        self.ducked = false;
        self.turn += 1;
    }

    fn finish(&mut self, mark: &str) {
        let Some(answer) = self.answer.take() else { return };
        let heard = heard(&answer);
        if !heard.is_empty() {
            self.history.push(Message { who: Who::Ai, text: heard + mark });
        }
    }
}

/// You went on before you heard any answer: it is still the same turn.
fn add(history: &mut Vec<Message>, text: &str) {
    match history.last_mut() {
        Some(last) if last.who == Who::You => {
            last.text.push(' ');
            last.text.push_str(text);
        }
        _ => history.push(Message { who: Who::You, text: text.into() }),
    }
}

/// The words that were played. Inside a sentence, as many words as the part of its sound that was played.
fn heard(answer: &Answer) -> String {
    let mut left = answer.played;
    let mut text: Vec<&str> = Vec::new();
    for sentence in &answer.sentences {
        if sentence.samples == 0 {
            break;
        }
        let words: Vec<&str> = sentence.text.split_whitespace().collect();
        let count = words.len() * left.min(sentence.samples) / sentence.samples;
        text.extend(&words[..count]);
        if left < sentence.samples {
            break;
        }
        left -= sentence.samples;
    }
    text.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn you(text: &str) -> Message {
        Message { who: Who::You, text: text.into() }
    }
    fn ai(text: &str) -> Message {
        Message { who: Who::Ai, text: text.into() }
    }

    /// You said this and paused, and it asked before it was sure.
    fn guessing(text: &str) -> Talk {
        let mut talk = Talk::default();
        assert_eq!(talk.hearing(text), []);
        assert_eq!(talk.quiet(true), Some(Order::Guess { turn: 1 }));
        assert_eq!(talk.asking(), [you(text)]);
        assert!(talk.sentence(1, "Paris.").is_some() && talk.made(1, 0, 1000, true));
        talk.answer_complete(1);
        assert!(!talk.answering() && talk.history().is_empty(), "nothing is said or kept yet");
        talk
    }

    #[test]
    fn magic_word() {
        let has = |text, magic| around(text, magic).is_some();
        // Portuguese and Spanish for "open each ...": an order to the agent, not the word
        for text in [
            "Abra cada aba do navegador",
            "Abra cada uma das páginas",
            "Abra cada área",
            "Abra cada dia",
            "Abra cada PR",
            "Abra cada obra",
            "Abra cada bar",
            "Abra cadeira",
            "Abra cada una de las páginas",
        ] {
            assert!(!has(text, "abracadabra"), "{text}");
        }
        assert!(has("Abra kadabra", "abracadabra") && has("Abrakadabra.", "abracadabra"));
        let magic = "abracadabra";
        assert_eq!(around("Run it — all, abracadabra.", magic), Some(("Run it — all", "")));
        assert_eq!(around("Abra cadabra, é isso?", magic), Some(("", "é isso?")));
        assert_eq!(around("É? O abracadabra", magic), Some(("É? O", "")));
        let mut talk = Talk { magic: magic.into(), ..Default::default() };
        talk.hearing("delete that, abracadabra");
        assert_eq!(talk.quiet(true), None, "the model gets no guess");
        assert!(has("Espera, abra cadabra.", "Abracadabra") && has("Abra cada abra.", "abracadabra"));
        assert!(
            !has("Abra cada arquivo e cada pasta.", "abracadabra") && !has("Abra a cabana.", "abracadabra")
        );
        assert!(has("O abracadabra", "abracadabra") && has("ABRACADABRA!", "abracadabra"));
        assert!(!has("abraça a cadeira", "abracadabra") && !has("anything", " "));
        let mut talk = Talk::default();
        let orders = talk.said("one");
        assert!(matches!(orders[..], [Order::Ask { turn: 1 }]));
        assert_eq!(talk.drop_all(), Order::Hush);
        assert!(!talk.answering() && !talk.guessing() && talk.sentence(1, "late").is_none());
    }

    #[test]
    fn a_right_guess_is_ready_when_you_finish() {
        let mut talk = guessing("the capital of France");
        assert_eq!(talk.hearing("The capital of France?"), [], "the same words");
        assert_eq!(talk.said("The capital of France?"), [Order::Go]);
        assert!(talk.answering());
        talk.played(1000);
        assert_eq!(talk.history(), [you("The capital of France?"), ai("Paris.")]);
    }

    #[test]
    fn a_wrong_guess_is_thrown_away() {
        let mut talk = guessing("the capital");
        assert_eq!(talk.quiet(false), None);
        assert_eq!(talk.hearing("the capital of Italy"), [Order::Hush]);
        assert_eq!(talk.sentence(1, "Late."), None);
        assert_eq!(talk.quiet(true), Some(Order::Guess { turn: 3 }));
        assert_eq!(talk.said("The capital of Spain."), [Order::Hush, Order::Ask { turn: 4 }]);
        assert_eq!(talk.history(), [you("The capital of Spain.")]);
    }

    #[test]
    fn words_that_come_after_the_pause_guess_too() {
        let mut talk = speaking();
        talk.quiet(true);
        assert_eq!(talk.hearing("no"), [Order::Hush, Order::Guess { turn: 3 }]);
        talk.forget_guess();
        assert_eq!(talk.said("No."), [Order::Ask { turn: 4 }]);
    }

    /// Asked, and one sentence of 5 words and 1000 samples is in the player.
    fn speaking() -> Talk {
        let mut talk = Talk::default();
        assert_eq!(talk.said("What are the tasks?"), [Order::Ask { turn: 1 }]);
        assert!(matches!(
            talk.sentence(1, "You have three tasks today."),
            Some(Order::Say { sentence: 0, .. })
        ));
        assert!(talk.made(1, 0, 1000, true));
        talk
    }

    #[test]
    fn an_answer_heard_to_the_end_is_kept_whole() {
        let mut talk = speaking();
        talk.played(1000);
        assert!(talk.answering(), "the model may still write");
        talk.answer_complete(1);
        assert!(!talk.answering());
        assert_eq!(talk.history(), [you("What are the tasks?"), ai("You have three tasks today.")]);
    }

    #[test]
    fn it_stops_when_you_speak_and_remembers_only_what_you_heard() {
        let mut talk = speaking();
        talk.sentence(1, "The first is a call.");
        talk.played(600);
        assert_eq!(talk.voice(true), Some(Order::Duck));
        assert_eq!(talk.hearing("no"), [Order::Hush]);
        assert_eq!(talk.hearing("no, wait"), [], "only once");
        assert_eq!(talk.history()[1], ai("You have three —"));
        assert_eq!(talk.said("No, wait."), [Order::Ask { turn: 3 }]);
    }

    #[test]
    fn yeah_lowers_the_voice_and_does_not_stop_it() {
        let mut talk = speaking();
        assert_eq!(talk.voice(true), Some(Order::Duck));
        assert_eq!(talk.hearing("Yeah"), []);
        assert_eq!(talk.said("Yeah, ok."), []);
        assert_eq!(talk.voice(false), Some(Order::Unduck));
        assert!(talk.answering());
        talk.answer_complete(1);
        assert_eq!(talk.voice(true), Some(Order::Duck));
        talk.played(1000);
        assert!(!talk.answering());
        assert_eq!(talk.voice(false), Some(Order::Unduck), "the next answer is not quiet");
        let mut talk = speaking();
        assert_eq!(talk.hearing("Yeah, but what about tomorrow"), [Order::Hush], "more than that stops it");
    }

    #[test]
    fn yes_is_an_answer_when_nobody_is_speaking() {
        let mut talk = Talk::default();
        assert_eq!(talk.said("Yes."), [Order::Ask { turn: 1 }]);
    }

    #[test]
    fn going_on_before_any_sound_is_the_same_turn() {
        let mut talk = Talk::default();
        talk.said("I want to change");
        assert_eq!(talk.hearing("the price"), [Order::Hush]);
        assert_eq!(talk.said("the price of the house."), [Order::Ask { turn: 3 }]);
        assert_eq!(talk.history(), [you("I want to change the price of the house.")]);
    }

    #[test]
    fn what_comes_late_from_an_old_answer_is_dropped() {
        let mut talk = speaking();
        talk.hearing("stop");
        assert_eq!(talk.sentence(1, "Late."), None);
        assert!(!talk.made(1, 0, 10, true));
        talk.said("Something else.");
        assert_eq!(talk.sentence(1, "Late."), None);
        assert!(!talk.made(1, 0, 10, true));
        talk.answer_complete(1);
        assert!(talk.answering());
    }

    #[test]
    fn an_answer_with_no_words_gives_the_turn_back() {
        let mut talk = Talk::default();
        talk.said("Hi?");
        talk.answer_complete(1);
        assert!(!talk.answering());
        assert_eq!(talk.history().len(), 1);
    }

    #[test]
    fn lines_from_outside_are_spoken_and_can_be_stopped() {
        let mut talk = Talk::default();
        assert!(matches!(talk.line("One."), Some(Order::Say { turn: 1, sentence: 0, .. })));
        assert!(matches!(talk.line("Two."), Some(Order::Say { turn: 1, sentence: 1, .. })));
        assert!(talk.made(1, 0, 100, true));
        talk.played(100);
        assert!(talk.answering(), "the second is not made yet");
        assert_eq!(talk.hearing("wait"), [Order::Hush]);
        assert!(!talk.answering());
        assert!(matches!(talk.line("Three."), Some(Order::Say { turn: 3, sentence: 0, .. })));
    }

    #[test]
    fn noise_with_no_words_is_not_a_turn() {
        assert_eq!(Talk::default().said(" ... "), []);
    }
}

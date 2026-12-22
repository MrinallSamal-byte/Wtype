//! Instant on-device text cleanup. Deliberately conservative: it removes noise
//! and obeys explicit spoken commands, and never rewrites what was meant.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Style {
    /// Keep the recogniser's punctuation and capitals.
    #[default]
    Standard,
    /// Chat tone: no closing full stop on a single sentence.
    Casual,
    /// All lower case, no closing full stop.
    Lowercase,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snippet {
    pub trigger: String,
    pub text: String,
}

pub struct Options<'a> {
    pub remove_fillers: bool,
    pub spoken_commands: bool,
    pub style: Style,
    /// `Term` fixes spelling and spacing; `heard => written` replaces a phrase.
    pub dictionary: &'a [String],
    pub snippets: &'a [Snippet],
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Polished {
    pub text: String,
    /// The speaker ended with "press enter".
    pub press_enter: bool,
}

#[derive(Clone, Debug)]
struct Word {
    /// Punctuation before the word, such as an opening quote.
    lead: String,
    core: String,
    tail: String,
}
impl Word {
    fn parse(raw: &str) -> Self {
        let start = raw.find(char::is_alphanumeric).unwrap_or(raw.len());
        let end = raw
            .char_indices()
            .rev()
            .find(|(_, c)| c.is_alphanumeric())
            .map_or(start, |(i, c)| i + c.len_utf8());
        Self {
            lead: raw[..start].into(),
            core: raw[start..end.max(start)].into(),
            tail: raw[end.max(start)..].into(),
        }
    }
    fn key(&self) -> String {
        self.core.to_lowercase()
    }
    fn ends_sentence(&self) -> bool {
        self.tail.contains(['.', '?', '!', '\n'])
    }
}

fn words(text: &str) -> Vec<Word> {
    text.split_whitespace().map(Word::parse).collect()
}

/// Does the phrase start at `at`? Punctuation inside the phrase is not allowed.
fn matches(words: &[Word], at: usize, phrase: &[&str]) -> bool {
    !phrase.is_empty()
        && at + phrase.len() <= words.len()
        && phrase.iter().enumerate().all(|(i, p)| {
            let w = &words[at + i];
            w.key() == *p && (i + 1 == phrase.len() || w.tail.is_empty())
        })
}

fn capitalize(word: &mut Word) {
    let mut chars = word.core.chars();
    if let Some(first) = chars.next() {
        word.core = first.to_uppercase().chain(chars).collect();
    }
}

fn remove_fillers(list: &mut Vec<Word>) {
    const FILLERS: [&str; 8] = ["um", "uh", "umm", "uhh", "uhm", "erm", "hmm", "mmm"];
    let mut i = 0;
    while i < list.len() {
        if !FILLERS.contains(&list[i].key().as_str()) {
            i += 1;
            continue;
        }
        let gone = list.remove(i);
        let starts = i == 0 || list[i - 1].ends_sentence();
        if gone.ends_sentence() && !starts {
            list[i - 1].tail = gone.tail;
        } else if starts && i < list.len() {
            capitalize(&mut list[i]);
        }
    }
}

/// "the the" -> "the". Words that are commonly doubled on purpose stay.
fn remove_stutters(list: &mut Vec<Word>) {
    const SINGLE: [&str; 18] = [
        "i", "the", "a", "an", "to", "of", "and", "in", "it", "we", "you", "is", "on", "for",
        "with", "my", "but", "if",
    ];
    let mut i = 1;
    while i < list.len() {
        let previous = &list[i - 1];
        if previous.key() == list[i].key()
            && previous.tail.chars().all(|c| c == ',')
            && SINGLE.contains(&list[i].key().as_str())
        {
            let first = list.remove(i - 1);
            // Keep the capital of the word that began the sentence.
            if first.core.starts_with(char::is_uppercase) {
                capitalize(&mut list[i - 1]);
            }
        } else {
            i += 1;
        }
    }
}

/// "scratch that" deletes back to the start of the current sentence, or the
/// previous sentence when nothing has been said since.
fn scratch(list: &mut Vec<Word>) {
    let mut i = 0;
    while i < list.len() {
        if !(matches(list, i, &["scratch", "that"]) || matches(list, i, &["strike", "that"])) {
            i += 1;
            continue;
        }
        let mut from = i;
        if from > 0 && list[from - 1].ends_sentence() {
            from -= 1;
        }
        while from > 0 && !list[from - 1].ends_sentence() {
            from -= 1;
        }
        list.drain(from..i + 2);
        if from < list.len() {
            capitalize(&mut list[from]);
        }
        i = from;
    }
}

fn is_value(key: &str) -> bool {
    const VALUES: [&str; 33] = [
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
        "today",
        "tomorrow",
        "tonight",
        "january",
        "february",
        "april",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "noon",
    ];
    key.chars().next().is_some_and(|c| c.is_ascii_digit()) || VALUES.contains(&key)
}

/// "at 2, actually 3" -> "at 3". Only numbers, days and months, where the
/// intent is unambiguous.
fn self_correct(list: &mut Vec<Word>) {
    let mut i = 1;
    while i < list.len() {
        let cue = [
            &["no", "actually"][..],
            &["no", "wait"],
            &["actually"],
            &["sorry"],
            &["wait", "no"],
            &["i", "mean"],
        ]
        .iter()
        .find(|cue| (0..cue.len()).all(|k| list.get(i + k).is_some_and(|w| w.key() == cue[k])))
        .map(|cue| cue.len());
        let previous = &list[i - 1];
        match cue {
            Some(n)
                if is_value(&previous.key())
                    && !previous.tail.is_empty()
                    && list.get(i + n).is_some_and(|w| is_value(&w.key())) =>
            {
                list.drain(i - 1..i + n);
            }
            _ => i += 1,
        }
    }
}

/// "number one milk number two eggs" becomes a numbered list. It takes at
/// least two numbers in order, so a lone "number one priority" stays prose.
fn numbered_list(list: &mut Vec<Word>) {
    const NUMBERS: [&str; 10] = [
        "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ];
    const ARTICLES: [&str; 6] = ["a", "the", "our", "my", "your", "their"];
    let mut found = Vec::new();
    let mut i = 0;
    while i + 1 < list.len() {
        let next = list[i + 1].key();
        let wanted = found.len() + 1;
        let article =
            i > 0 && list[i - 1].tail.is_empty() && ARTICLES.contains(&list[i - 1].key().as_str());
        if !article
            && list[i].key() == "number"
            && list[i].tail.is_empty()
            && (next == wanted.to_string() || NUMBERS.get(wanted - 1) == Some(&next.as_str()))
        {
            found.push(i);
            i += 2;
        } else {
            i += 1;
        }
    }
    if found.len() < 2 {
        return;
    }
    // From the end, so earlier positions stay where they are.
    for (n, &at) in found.iter().enumerate().rev() {
        if at > 0 && list[at - 1].tail.ends_with([',', ';']) {
            list[at - 1].tail.pop();
        }
        let line = if at == 0 { "" } else { "\n" };
        let marker = Word {
            lead: format!("{line}{}. ", n + 1),
            core: String::new(),
            tail: String::new(),
        };
        list.splice(at..at + 2, [marker]);
        if at + 1 < list.len() {
            capitalize(&mut list[at + 1]);
        }
    }
}

/// "camel case user name" becomes "userName". The command covers the words up
/// to the next punctuation, six at most.
fn code_case(list: &mut Vec<Word>) {
    const COMMANDS: [[&str; 2]; 4] = [
        ["camel", "case"],
        ["snake", "case"],
        ["kebab", "case"],
        ["all", "caps"],
    ];
    // Before or after these, the phrase is being talked about, not used.
    const BEFORE: [&str; 11] = [
        "a", "an", "the", "in", "use", "using", "with", "of", "called", "or", "and",
    ];
    const AFTER: [&str; 9] = [
        "is", "or", "and", "for", "of", "instead", "naming", "style", "please",
    ];
    let mut i = 0;
    while i + 2 < list.len() {
        let found = COMMANDS.iter().position(|c| matches(list, i, c));
        let mentioned =
            i > 0 && list[i - 1].tail.is_empty() && BEFORE.contains(&list[i - 1].key().as_str())
                || AFTER.contains(&list[i + 2].key().as_str());
        let Some(kind) = found.filter(|_| !mentioned && matches!(&*list[i + 1].tail, "" | ","))
        else {
            i += 1;
            continue;
        };
        let mut end = i + 2;
        while end < list.len() && end < i + 8 && !list[end].core.is_empty() {
            end += 1;
            if !list[end - 1].tail.is_empty() {
                break;
            }
        }
        if end == i + 2 {
            i += 1;
            continue;
        }
        let parts: Vec<String> = list[i + 2..end].iter().map(Word::key).collect();
        let core = match kind {
            0 => parts
                .iter()
                .enumerate()
                .map(|(n, part)| {
                    let mut chars = part.chars();
                    match chars.next() {
                        Some(first) if n > 0 => first.to_uppercase().chain(chars).collect(),
                        _ => part.clone(),
                    }
                })
                .collect(),
            1 => parts.join("_"),
            2 => parts.join("-"),
            _ => parts.join(" ").to_uppercase(),
        };
        let joined = Word {
            lead: list[i].lead.clone(),
            core,
            tail: list[end - 1].tail.clone(),
        };
        list.splice(i..end, [joined]);
        i += 1;
    }
}

enum Command {
    Break(&'static str),
    Mark(char),
}

fn spoken_commands(list: &mut Vec<Word>) {
    let commands: [(&[&str], Command); 9] = [
        (&["new", "paragraph"], Command::Break("\n\n")),
        (&["new", "line"], Command::Break("\n")),
        (&["newline"], Command::Break("\n")),
        (&["bullet", "point"], Command::Break("\n• ")),
        (&["question", "mark"], Command::Mark('?')),
        (&["exclamation", "mark"], Command::Mark('!')),
        (&["exclamation", "point"], Command::Mark('!')),
        (&["full", "stop"], Command::Mark('.')),
        (&["comma"], Command::Mark(',')),
    ];
    // "a new line of products" is prose, not a command.
    const ARTICLES: [&str; 12] = [
        "a", "an", "the", "this", "that", "of", "each", "every", "one", "my", "your", "our",
    ];
    let mut i = 0;
    while i < list.len() {
        let found = commands.iter().find(|(phrase, _)| matches(list, i, phrase));
        let quoted =
            i > 0 && list[i - 1].tail.is_empty() && ARTICLES.contains(&list[i - 1].key().as_str());
        let Some((phrase, command)) = found.filter(|_| !quoted) else {
            i += 1;
            continue;
        };
        let length = phrase.len();
        match command {
            Command::Mark(mark) if i > 0 => {
                let previous = &mut list[i - 1];
                previous.tail = previous
                    .tail
                    .trim_end_matches([',', '.', '?', '!', ';', ':'])
                    .to_owned();
                previous.tail.push(*mark);
                list.drain(i..i + length);
                if *mark != ',' && i < list.len() {
                    capitalize(&mut list[i]);
                }
            }
            Command::Break(text) => {
                if i > 0 {
                    let tail = &mut list[i - 1].tail;
                    if tail.ends_with(',') {
                        tail.pop();
                    }
                }
                let marker = Word {
                    lead: (*text).into(),
                    core: String::new(),
                    tail: String::new(),
                };
                list.splice(i..i + length, [marker]);
                if i + 1 < list.len() {
                    capitalize(&mut list[i + 1]);
                }
                i += 1;
            }
            Command::Mark(_) => i += 1,
        }
    }
}

fn render(list: &[Word]) -> String {
    let mut out = String::new();
    for word in list {
        let breaks = word.core.is_empty() && word.lead.starts_with('\n');
        if !out.is_empty() && !breaks && !out.ends_with(['\n', ' ']) {
            out.push(' ');
        }
        out.push_str(&word.lead);
        out.push_str(&word.core);
        out.push_str(&word.tail);
    }
    out.trim().to_owned()
}

fn squash(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn apply_dictionary(list: &mut Vec<Word>, dictionary: &[String]) {
    for entry in dictionary {
        let (heard, written) = match entry.split_once("=>") {
            Some((heard, written)) => (heard.trim(), written.trim()),
            None => (entry.trim(), entry.trim()),
        };
        let target = squash(heard);
        if target.is_empty() || written.is_empty() {
            continue;
        }
        let mut i = 0;
        while i < list.len() {
            // A bullet or a line break is not part of any word.
            if list[i].core.is_empty() {
                i += 1;
                continue;
            }
            // Match across split words: "super base" is "Supabase".
            let mut joined = String::new();
            let mut length = 0;
            for word in &list[i..] {
                joined.push_str(&squash(&word.core));
                length += 1;
                if joined.len() >= target.len() || !word.tail.is_empty() || length > 5 {
                    break;
                }
            }
            if joined == target {
                let mut tail = list[i + length - 1].tail.clone();
                // "J.A.R.V.I.S." at the end of a sentence needs no second stop.
                if written.ends_with('.') && tail.starts_with('.') {
                    tail.remove(0);
                }
                let replacement = Word {
                    lead: list[i].lead.clone(),
                    core: written.into(),
                    tail,
                };
                list.splice(i..i + length, [replacement]);
            }
            i += 1;
        }
    }
}

/// A dictionary line teaching that `heard` is written `written`, or `None` when
/// the two cannot make one.
pub fn correction(heard: &str, written: &str) -> Option<String> {
    let heard = heard.trim().trim_matches(|c: char| !c.is_alphanumeric());
    let written = written.trim();
    let usable = |part: &str| {
        !part.is_empty()
            && part.len() <= 90
            && !part.contains("=>")
            && !part.chars().any(char::is_control)
    };
    (usable(heard) && usable(written) && heard != written && heard.split_whitespace().count() <= 5)
        .then(|| format!("{heard} => {written}"))
}

/// Add a correction, replacing any earlier one for the same words.
pub fn learn(dictionary: &mut Vec<String>, line: String) {
    let heard = |entry: &str| squash(entry.split_once("=>").map_or(entry, |parts| parts.0));
    let new = heard(&line);
    dictionary.retain(|entry| heard(entry) != new);
    dictionary.push(line);
}

/// Apply one dictionary line to text already on the page, keeping its lines.
pub fn replace_phrase(text: &str, line: &str) -> String {
    let rule = [line.to_owned()];
    text.split('\n')
        .map(|part| {
            let mut list = words(part);
            apply_dictionary(&mut list, &rule);
            render(&list)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn apply_snippets(text: &str, snippets: &[Snippet]) -> String {
    let spoken = squash(text);
    // The whole utterance is the trigger: insert exactly the saved text.
    if let Some(s) = snippets
        .iter()
        .find(|s| !spoken.is_empty() && squash(&s.trigger) == spoken)
    {
        return s.text.clone();
    }
    let mut out = text.to_owned();
    for snippet in snippets {
        let trigger: Vec<String> = snippet
            .trigger
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        // Single words are too easy to say by accident inside a sentence.
        if trigger.len() < 2 {
            continue;
        }
        while let Some((start, end)) = find_words(&out, &trigger) {
            out.replace_range(start..end, &snippet.text);
            if squash(&snippet.text).contains(&squash(&snippet.trigger)) {
                break;
            }
        }
    }
    out
}

/// Byte range of consecutive words, ignoring case.
fn find_words(text: &str, phrase: &[String]) -> Option<(usize, usize)> {
    let mut spans = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match (c.is_alphanumeric() || c == '\'', start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                spans.push((s, i));
                start = None;
            }
            _ => {}
        }
    }
    spans.windows(phrase.len()).find_map(|window| {
        window
            .iter()
            .zip(phrase)
            .all(|(&(a, b), want)| text[a..b].to_lowercase() == *want)
            .then(|| (window[0].0, window[window.len() - 1].1))
    })
}

fn apply_style(text: String, style: Style) -> String {
    let drop_stop = |mut t: String| {
        if t.ends_with('.') && !t.ends_with("..") && !t[..t.len() - 1].contains(['.', '\n']) {
            t.pop();
        }
        t
    };
    match style {
        Style::Standard => text,
        Style::Casual => drop_stop(text),
        Style::Lowercase => drop_stop(text.to_lowercase()),
    }
}

pub fn polish(input: &str, options: &Options<'_>) -> Polished {
    let mut list = words(input);
    if options.remove_fillers {
        remove_fillers(&mut list);
        remove_stutters(&mut list);
    }
    let mut press_enter = false;
    if options.spoken_commands {
        let n = list.len();
        if n >= 2 && matches(&list, n - 2, &["press", "enter"]) {
            list.truncate(n - 2);
            press_enter = true;
            if let Some(last) = list.last_mut() {
                if last.tail.ends_with(',') {
                    last.tail.pop();
                }
            }
        }
        scratch(&mut list);
        self_correct(&mut list);
        numbered_list(&mut list);
        code_case(&mut list);
        spoken_commands(&mut list);
    }
    apply_dictionary(&mut list, options.dictionary);
    let text = apply_style(render(&list), options.style);
    Polished {
        text: apply_snippets(&text, options.snippets),
        press_enter,
    }
}

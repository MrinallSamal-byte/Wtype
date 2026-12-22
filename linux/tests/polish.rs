use notype_linux::{
    audio_dsp::{resample, resample_more, Segmenter, RATE},
    polish::{polish, Options, Snippet, Style},
};

fn with(input: &str, dictionary: &[String], snippets: &[Snippet], style: Style) -> (String, bool) {
    let p = polish(
        input,
        &Options {
            remove_fillers: true,
            spoken_commands: true,
            style,
            dictionary,
            snippets,
        },
    );
    (p.text, p.press_enter)
}
fn clean(input: &str) -> String {
    with(input, &[], &[], Style::Standard).0
}

#[test]
fn fillers_and_stutters_are_removed() {
    assert_eq!(
        clean("Um, so the the build is, uh, ready."),
        "So the build is, ready."
    );
    assert_eq!(clean("I I think it works, um."), "I think it works.");
    assert_eq!(clean("He had had enough."), "He had had enough.");
}

#[test]
fn explicit_corrections_apply() {
    assert_eq!(
        clean("Send it to Ravi. Scratch that. Send it to Asha."),
        "Send it to Asha."
    );
    assert_eq!(clean("Hello. Call me now, scratch that"), "Hello.");
    assert_eq!(clean("Meet at 2, actually 3 pm."), "Meet at 3 pm.");
    assert_eq!(
        clean("See you Tuesday, no wait, Friday."),
        "See you Friday."
    );
    // Not a correction: nothing numeric is being replaced.
    assert_eq!(
        clean("I like it, actually, a lot."),
        "I like it, actually, a lot."
    );
}

#[test]
fn spoken_commands_are_obeyed_but_prose_is_left_alone() {
    assert_eq!(
        clean("Hi team, new line the build passed."),
        "Hi team\nThe build passed."
    );
    assert_eq!(
        clean("Bullet point milk, bullet point eggs."),
        "• Milk\n• Eggs."
    );
    assert_eq!(clean("Are you free question mark"), "Are you free?");
    assert_eq!(
        clean("We launched a new line of shoes."),
        "We launched a new line of shoes."
    );
    assert_eq!(
        with("Sounds good, press enter.", &[], &[], Style::Standard),
        ("Sounds good".into(), true)
    );
}

#[test]
fn dictionary_snippets_and_styles() {
    let words = vec!["Supabase".to_owned(), "jarvis => J.A.R.V.I.S.".to_owned()];
    assert_eq!(
        with("I use supa base with Jarvis.", &words, &[], Style::Standard).0,
        "I use Supabase with J.A.R.V.I.S."
    );
    let snippets = vec![Snippet {
        trigger: "my email".into(),
        text: "someone@example.com".into(),
    }];
    assert_eq!(
        with("My email.", &[], &snippets, Style::Standard).0,
        "someone@example.com"
    );
    assert_eq!(
        with("Write to my email today.", &[], &snippets, Style::Standard).0,
        "Write to someone@example.com today."
    );
    assert_eq!(with("On my way.", &[], &[], Style::Casual).0, "On my way");
    assert_eq!(
        with("On my way.", &[], &[], Style::Lowercase).0,
        "on my way"
    );
}

#[test]
fn unicode_and_empty_input_are_safe() {
    assert_eq!(clean(""), "");
    assert_eq!(clean("um"), "");
    assert_eq!(clean("Привет, мир."), "Привет, мир.");
}

#[test]
fn streaming_resampling_equals_one_pass() {
    let input: Vec<f32> = (0..44_100).map(|i| (i as f32 * 0.03).sin() * 0.5).collect();
    let whole = resample(&input, 44_100);
    let mut parts = Vec::new();
    for end in (700..input.len()).step_by(700) {
        resample_more(&input[..end], 44_100, &mut parts, false);
    }
    resample_more(&input, 44_100, &mut parts, true);
    assert_eq!(whole, parts);
    assert!((whole.len() as i64 - RATE as i64).abs() <= 1);
}

#[test]
fn pauses_split_speech_and_silence_does_not() {
    let tone = |seconds: f32| -> Vec<f32> {
        (0..(seconds * RATE as f32) as usize)
            .map(|i| (i as f32 * 0.3).sin() * 0.2)
            .collect()
    };
    let quiet = |seconds: f32| vec![0.0; (seconds * RATE as f32) as usize];
    let mut audio = quiet(0.3);
    audio.extend(tone(3.0));
    audio.extend(quiet(1.0));
    audio.extend(tone(1.0));
    let mut segmenter = Segmenter::default();
    let cuts = segmenter.scan(&audio);
    assert_eq!(cuts.len(), 1);
    assert!(cuts[0].end > (RATE as f32 * 3.3) as usize);
    assert!(cuts[0].end < (RATE as f32 * 4.3) as usize);
    assert!(segmenter.has_speech());

    let mut silent = Segmenter::default();
    assert!(silent.scan(&quiet(10.0)).is_empty());
    assert!(!silent.has_speech());

    // Non-stop speech is still cut into bounded pieces.
    let mut long = Segmenter::default();
    let cuts = long.scan(&tone(60.0));
    assert!(cuts.len() >= 2);
    assert!(cuts.iter().all(|c| c.len() <= RATE * 24));
}

#[test]
fn a_correction_becomes_a_dictionary_line_and_fixes_the_page() {
    use notype_linux::polish::{correction, learn, replace_phrase};
    let line = correction(" super base. ", "Supabase").unwrap();
    assert_eq!(line, "super base => Supabase");
    assert_eq!(correction("same", "same"), None);
    assert_eq!(correction("...", "word"), None);
    assert_eq!(correction("a => b", "c"), None);
    assert_eq!(correction("one two three four five six", "c"), None);

    let mut words = vec!["Jarvis".to_owned(), "Super Base => Superbass".to_owned()];
    learn(&mut words, line.clone());
    assert_eq!(words, ["Jarvis", "super base => Supabase"]);

    // Line breaks and bullets on the page survive the replacement.
    assert_eq!(
        replace_phrase("We use super base.\n\n• super base, then lunch", &line),
        "We use Supabase.\n\n• Supabase, then lunch"
    );
}

#[test]
fn spoken_numbers_make_a_list_and_casing_commands_shape_code_names() {
    let said = |text: &str| with(text, &[], &[], Style::Standard).0;
    assert_eq!(
        said("Shopping, number one, milk, number two eggs. Number three bread"),
        "Shopping\n1. Milk\n2. Eggs.\n3. Bread"
    );
    assert_eq!(
        said("Number 1 design number 2 build"),
        "1. Design\n2. Build"
    );
    // One on its own, or one that is being talked about, is left as said.
    assert_eq!(
        said("That is number one for me"),
        "That is number one for me"
    );
    assert_eq!(
        said("Our number one goal and our number two goal"),
        "Our number one goal and our number two goal"
    );

    assert_eq!(
        said("Rename it to camel case user profile name."),
        "Rename it to userProfileName."
    );
    assert_eq!(
        said("Add snake case max retry count, then test"),
        "Add max_retry_count, then test"
    );
    assert_eq!(said("Call it kebab case main nav"), "Call it main-nav");
    assert_eq!(said("This is all caps urgent."), "This is URGENT.");
    assert_eq!(
        said("We write it in camel case here"),
        "We write it in camel case here"
    );
    assert_eq!(
        said("I prefer the snake case style"),
        "I prefer the snake case style"
    );
}

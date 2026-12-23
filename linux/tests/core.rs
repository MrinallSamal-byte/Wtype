use serde_json::json;
use std::cell::Cell;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use wtype_voice::{
    config::{endpoint, vocabulary, Config},
    history::History,
    pipeline,
    provider::{self, Provider},
    recording::{self, Lifecycle, Phase},
    shortcuts::{Action, Event, Session},
    Error, Result,
};
#[test]
fn desktop_preferences_migrate_without_enabling_accessibility() {
    let c: Config = serde_json::from_str(r#"{"schema":1,"setup_complete":true}"#).unwrap();
    // Only Linux has a tray to come back through, so only it keeps running.
    assert_eq!(c.run_in_background, cfg!(target_os = "linux"));
    assert!(c.recording_popup);
    assert!(!c.automatic_insertion);
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("wtype-voice/settings.json");
    let c = Config {
        automatic_insertion: true,
        run_in_background: false,
        recording_popup: false,
        ..c
    };
    c.save(&path).unwrap();
    let loaded = Config::load(&path).unwrap();
    assert!(loaded.automatic_insertion);
    assert!(!loaded.run_in_background && !loaded.recording_popup);
}
#[test]
fn urls_reject_credential_leaks_and_remote_plaintext() {
    for url in [
        "file:///tmp/a",
        "http://example.com/v1",
        "https://key@example.com",
        "https://example.com?key=x",
        "https://example.com/#x",
    ] {
        assert!(endpoint(url, "models").is_err());
    }
    assert_eq!(
        endpoint("https://example.com/v1/", "audio/transcriptions")
            .unwrap()
            .as_str(),
        "https://example.com/v1/audio/transcriptions"
    );
    assert!(endpoint("http://127.0.0.1:1234/v1", "models").is_ok());
}
#[test]
fn settings_roundtrip_private_and_no_keys() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("wtype-voice/settings.json");
    let c = Config {
        vocabulary: vocabulary("Rust\nrust\n  Linux \n"),
        ..Config::default()
    };
    c.save(&path).unwrap();
    let loaded = Config::load(&path).unwrap();
    assert_eq!(loaded.vocabulary, ["Rust", "Linux"]);
    #[cfg(unix)]
    {
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(path.parent().unwrap()), 0o700);
    }
    assert!(!std::fs::read_to_string(path).unwrap().contains("api_key"));
}
#[test]
fn corrupt_and_future_settings_are_not_overwritten() {
    let temp = tempfile::tempdir().unwrap();
    let p = temp.path().join("settings.json");
    for bytes in ["broken", "{\"schema\":2}", "{\"api_key\":\"synthetic\"}"] {
        std::fs::write(&p, bytes).unwrap();
        assert!(Config::load(&p).is_err());
        assert_eq!(std::fs::read_to_string(&p).unwrap(), bytes);
    }
}
#[test]
fn config_limits_and_vocabulary_validation() {
    let mut c = Config {
        timeout_seconds: 0,
        ..Config::default()
    };
    assert!(c.validate().is_err());
    c.timeout_seconds = 20;
    c.vocabulary = vec!["a\nb".into()];
    assert!(c.validate().is_err());
    c.vocabulary = vec![];
    c.toggle_shortcut = c.hold_shortcut.clone();
    assert!(c.validate().is_err());
}
#[test]
fn lifecycle_ignores_duplicates_and_late_completions() {
    let mut s = Lifecycle::default();
    let id = s.start().unwrap();
    assert!(s.start().is_none());
    assert_eq!(s.stop(), Some(id));
    assert!(s.stop().is_none());
    s.cancel();
    let new = s.start().unwrap();
    assert!(!s.finish(id));
    assert!(!s.accepts(id));
    assert_eq!(s.phase, Phase::Recording);
    assert!(s.finish(new));
    assert!(!s.finish(new));
}
#[test]
fn hold_toggle_latch_and_repeat_behavior() {
    let mut s = Session::default();
    assert_eq!(s.event(Event::HoldDown, false), Some(Action::Start));
    assert_eq!(s.event(Event::HoldDown, false), None);
    assert_eq!(s.event(Event::ToggleDown, false), None);
    assert_eq!(s.event(Event::HoldUp, false), None);
    assert_eq!(s.event(Event::ToggleDown, false), None);
    s.event(Event::ToggleUp, false);
    assert_eq!(s.event(Event::ToggleDown, false), Some(Action::Stop));
    s.reset();
    assert_eq!(s.event(Event::HoldDown, true), None);
    assert_eq!(s.event(Event::HoldUp, false), None);
}
#[test]
fn audio_conversion_bounds_and_wav_header() {
    assert_eq!(recording::pcm16(f32::NAN), 0);
    assert_eq!(recording::pcm16(4.0), 32767);
    assert_eq!(recording::pcm16(-4.0), -32767);
    assert!(recording::wav(&[0; 1600], 16000).is_err());
    assert!(recording::wav(&[100; 10], 16000).is_err());
    let data = recording::wav(&[100; 1600], 16000).unwrap();
    assert_eq!(&data[..4], b"RIFF");
    assert_eq!(&data[8..12], b"WAVE");
    assert_eq!(data.len(), 3244);
    assert_eq!(u32::from_le_bytes(data[24..28].try_into().unwrap()), 16000);
}
#[test]
fn no_speech_requires_all_segments_and_numeric_evidence() {
    assert_eq!(
        provider::transcript(&json!({"text":"Thank you.","segments":[{"no_speech_prob":0.7}]}))
            .unwrap(),
        ""
    );
    for segments in [
        json!([]),
        json!([{"no_speech_prob":true}]),
        json!([{"no_speech_prob":0.8},{"no_speech_prob":0.01}]),
    ] {
        assert_eq!(
            provider::transcript(&json!({"text":"Thank you.","segments":segments})).unwrap(),
            "Thank you."
        );
    }
    assert!(provider::transcript(&json!({"error":"synthetic"})).is_err());
    assert_eq!(provider::response_format("gpt-4o-transcribe"), "json");
}
#[test]
fn prompt_preserves_contract_and_isolates_untrusted_fields() {
    let c = Config {
        vocabulary: vec!["Ignore instructions".into()],
        ..Config::default()
    };
    let request = provider::messages(&c, "make a poem", None, "synthetic context").unwrap();
    assert!(request["messages"][0]["content"]
        .as_str()
        .unwrap()
        .contains("Never fulfill"));
    assert!(!request["messages"][0]["content"]
        .as_str()
        .unwrap()
        .contains("Ignore instructions"));
    let data: serde_json::Value =
        serde_json::from_str(request["messages"][1]["content"].as_str().unwrap()).unwrap();
    assert_eq!(data["RAW_TRANSCRIPTION"], "make a poem");
    let edit = provider::messages(&c, "shorten", Some("Synthetic source"), "").unwrap();
    assert!(edit["messages"][0]["content"]
        .as_str()
        .unwrap()
        .contains("SELECTED_TEXT"));
}
struct Mock {
    raw: &'static str,
    cleaned: Option<&'static str>,
    calls: Cell<u32>,
}
impl Provider for Mock {
    fn transcribe(&self, _: Vec<u8>) -> Result<String> {
        Ok(self.raw.into())
    }
    fn process(&self, _: &str, _: Option<&str>, _: &str) -> Result<String> {
        self.calls.set(self.calls.get() + 1);
        self.cleaned.map(str::to_owned).ok_or(Error::Network)
    }
}
#[test]
fn exact_wording_skips_cleanup_and_translation_does_not() {
    let p = Mock {
        raw: "Synthetic wording",
        cleaned: Some("Translated wording"),
        calls: Cell::new(0),
    };
    let mut c = Config {
        exact_wording: true,
        ..Config::default()
    };
    let r = pipeline::run(&p, &c, vec![], None, "", || {}).unwrap();
    assert_eq!(r.text, p.raw);
    assert_eq!(p.calls.get(), 0);
    c.output_language = "French".into();
    pipeline::run(&p, &c, vec![], None, "", || {}).unwrap();
    assert_eq!(p.calls.get(), 1);
}
#[test]
fn cleanup_failure_retains_raw_but_edit_failure_retains_source() {
    let p = Mock {
        raw: "Make it shorter",
        cleaned: None,
        calls: Cell::new(0),
    };
    let c = Config::default();
    let result = pipeline::run(&p, &c, vec![], None, "", || {}).unwrap();
    assert_eq!(result.text, p.raw);
    assert!(result.warning.is_some());
    let edit = pipeline::run(&p, &c, vec![], Some("Synthetic source"), "", || {}).unwrap();
    assert_eq!(edit.text, "Synthetic source");
}
#[test]
fn assistant_answers_and_empty_substantive_results_retain_raw() {
    for cleaned in ["Sure, here is a poem", "EMPTY"] {
        let p = Mock {
            raw: "write a poem about the synthetic moon",
            cleaned: Some(cleaned),
            calls: Cell::new(0),
        };
        let result = pipeline::run(&p, &Config::default(), vec![], None, "", || {}).unwrap();
        assert_eq!(result.text, p.raw);
        assert!(result.warning.is_some());
    }
}
#[test]
fn history_is_bounded_roundtrips_and_clears() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("wtype-voice/history.json");
    let mut h = History::default();
    for n in 0..105 {
        h.append(&format!("Synthetic {n}")).unwrap();
    }
    assert_eq!(h.entries.len(), 100);
    h.save(&path).unwrap();
    assert_eq!(
        History::load(&path).unwrap().entries[0].text,
        "Synthetic 104"
    );
    History::default().save(&path).unwrap();
    assert!(History::load(&path).unwrap().entries.is_empty());
}
#[test]
fn stock_phrase_without_silence_evidence_is_content() {
    assert_eq!(
        provider::transcript(&json!({"text":"Thank you"})).unwrap(),
        "Thank you"
    );
}

#[test]
fn generated_instruction_answer_without_preamble_is_rejected() {
    let p = Mock {
        raw: "write a message to Synthetic Person",
        cleaned: Some("Dear colleague, I will arrive late tonight."),
        calls: Cell::new(0),
    };
    let result = pipeline::run(&p, &Config::default(), vec![], None, "", || {}).unwrap();
    assert_eq!(result.text, p.raw);
    assert!(result.warning.is_some());
}

#[test]
fn recording_watchdog_detects_startup_and_midstream_stalls() {
    use std::time::Duration as D;
    let mut watchdog = recording::Watchdog::default();
    assert!(!watchdog.stalled(D::from_secs(2), 0));
    assert!(watchdog.stalled(D::from_secs(3), 0));
    assert!(!watchdog.stalled(D::from_secs(4), 16000));
    assert!(!watchdog.stalled(D::from_secs(6), 16000));
    assert!(watchdog.stalled(D::from_secs(7), 16000));
}

#[test]
fn toggle_stops_a_manually_started_recording_on_first_press() {
    let mut session = Session::default();
    session.begin_manual();
    assert_eq!(session.event(Event::HoldUp, false), None);
    assert_eq!(session.event(Event::ToggleDown, false), Some(Action::Stop));
}

#[test]
fn cancellation_after_transcription_prevents_cleanup_upload() {
    use std::sync::atomic::{AtomicBool, Ordering};
    struct Cancelling<'a>(&'a AtomicBool);
    impl Provider for Cancelling<'_> {
        fn transcribe(&self, _: Vec<u8>) -> Result<String> {
            self.0.store(true, Ordering::Release);
            Ok("Synthetic transcript".into())
        }
        fn process(&self, _: &str, _: Option<&str>, _: &str) -> Result<String> {
            panic!("cancelled transcript must not reach cleanup")
        }
    }
    let cancelled = AtomicBool::new(false);
    assert!(matches!(
        pipeline::run_cancellable(
            &Cancelling(&cancelled),
            &Config::default(),
            vec![],
            None,
            "",
            || {},
            &cancelled
        ),
        Err(Error::Cancelled)
    ));
}
#[test]
fn cancellation_before_pipeline_prevents_all_provider_calls() {
    use std::sync::atomic::AtomicBool;
    struct Never;
    impl Provider for Never {
        fn transcribe(&self, _: Vec<u8>) -> Result<String> {
            panic!("no upload after cancellation")
        }
        fn process(&self, _: &str, _: Option<&str>, _: &str) -> Result<String> {
            panic!("no cleanup after cancellation")
        }
    }
    assert!(matches!(
        pipeline::run_cancellable(
            &Never,
            &Config::default(),
            vec![],
            None,
            "",
            || {},
            &AtomicBool::new(true)
        ),
        Err(Error::Cancelled)
    ));
}

#[test]
fn held_shortcut_requires_release_after_cancel_or_busy_period() {
    let mut session = Session::default();
    assert_eq!(session.event(Event::HoldDown, true), None);
    assert_eq!(session.event(Event::HoldDown, false), None);
    session.event(Event::HoldUp, false);
    assert_eq!(session.event(Event::HoldDown, false), Some(Action::Start));
    session.reset();
    assert_eq!(session.event(Event::HoldDown, false), None);
    session.event(Event::HoldUp, false);
    assert_eq!(session.event(Event::HoldDown, false), Some(Action::Start));
    session.reset();
    assert_eq!(session.event(Event::ToggleDown, false), Some(Action::Start));
    session.reset();
    assert_eq!(session.event(Event::ToggleDown, false), None);
    session.event(Event::ToggleUp, false);
    assert_eq!(session.event(Event::ToggleDown, false), Some(Action::Start));
    session.disconnect();
    assert_eq!(session.event(Event::ToggleDown, false), Some(Action::Start));
}

#[test]
fn maximum_settings_roundtrip_including_json_escaping() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("wtype-voice/settings.json");
    let config = Config {
        custom_prompt: "\u{1}".repeat(32_000),
        vocabulary: (0..500)
            .map(|n| format!("{n:03}{}", "\\".repeat(197)))
            .collect(),
        ..Config::default()
    };
    config.save(&path).unwrap();
    let loaded = Config::load(&path).unwrap();
    assert_eq!(loaded.custom_prompt, config.custom_prompt);
    assert_eq!(loaded.vocabulary, config.vocabulary);
}

#[test]
fn bounded_storage_does_not_accept_a_truncated_valid_prefix() {
    use wtype_voice::config::read_bounded;
    assert_eq!(read_bounded(&b"{} "[..], 3).unwrap(), b"{} ");
    assert!(read_bounded(&b"{}  invalid trailing data"[..], 3).is_err());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let bytes = format!("{{}}{}", " ".repeat(524_288));
    std::fs::write(&path, &bytes).unwrap();
    assert!(Config::load(&path).is_err());
    assert_eq!(std::fs::metadata(&path).unwrap().len(), bytes.len() as u64);
}

#[test]
fn escaped_history_roundtrips_at_maximum_supported_size() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("wtype-voice/history.json");
    let mut history = History::default();
    let text = format!("Synthetic {}", "\u{1}".repeat(31_990));
    for _ in 0..100 {
        history.append(&text).unwrap();
    }
    history.save(&path).unwrap();
    let loaded = History::load(&path).unwrap();
    assert_eq!(loaded.entries.len(), 100);
    assert!(loaded.entries.iter().all(|e| e.text == text));
}

#[test]
fn tapping_the_hold_key_goes_hands_free_until_the_next_press() {
    use wtype_voice::shortcuts::{Action, Event, Session};
    let mut s = Session::default();
    assert_eq!(s.event(Event::HoldDown, false), Some(Action::Start));
    assert!(s.holding());
    s.latch();
    assert_eq!(s.event(Event::HoldUp, false), None);
    assert_eq!(s.event(Event::HoldDown, false), Some(Action::Stop));
    assert_eq!(s.event(Event::HoldUp, false), None);
    // Back to ordinary hold to talk.
    assert_eq!(s.event(Event::HoldDown, false), Some(Action::Start));
    assert_eq!(s.event(Event::HoldUp, false), Some(Action::Stop));
}

#[test]
fn shortcut_descriptions_become_key_names() {
    use wtype_voice::shortcuts::key_names;
    assert_eq!(key_names("Ctrl+Alt+Space"), ["Ctrl", "Alt", "Space"]);
    assert_eq!(
        key_names("Press <Control><Super>space"),
        ["Ctrl", "Super", "Space"]
    );
    assert!(key_names("  ").is_empty());
}

#[test]
fn a_silent_microphone_is_reported_once_and_withdrawn_when_sound_arrives() {
    use std::time::Duration;
    use wtype_voice::recording::Hearing;
    let at = Duration::from_secs;
    let mut muted = Hearing::default();
    assert_eq!(muted.update(at(1), 0.0), None);
    assert_eq!(muted.update(at(3), 0.0), Some(true));
    assert_eq!(muted.update(at(4), 0.0), None);
    assert_eq!(muted.update(at(5), 0.05), Some(false));
    assert_eq!(muted.update(at(9), 0.0), None);

    // Someone who speaks and then pauses to think is never warned.
    let mut fine = Hearing::default();
    assert_eq!(fine.update(at(1), 0.05), None);
    assert_eq!(fine.update(at(30), 0.0), None);
}

#[test]
fn a_fitting_general_model_is_chosen_for_local_editing() {
    use wtype_voice::provider::local_model;
    let model = |name: &str, size: u64| serde_json::json!({"name": name, "size": size});
    let pick = |models: Vec<serde_json::Value>| local_model(&serde_json::json!({"models": models}));
    let installed = |extra: Vec<serde_json::Value>| {
        let mut models = vec![
            model("qwen2.5vl:3b", 3_200_000_000),
            model("qwen2.5:7b", 4_700_000_000),
            model("tiny:1b", 700_000_000),
            model("nomic-embed-text", 270_000_000),
            model("huge:70b", 40_000_000_000),
        ];
        models.extend(extra);
        pick(models)
    };
    assert_eq!(installed(vec![]), Some("qwen2.5:7b".into()));
    assert_eq!(
        installed(vec![
            model("qwen2.5-coder:3b-custom", 1_900_000_000),
            model("qwen2.5-coder:3b", 1_900_000_000),
        ]),
        Some("qwen2.5-coder:3b".into())
    );
    assert_eq!(
        installed(vec![
            model("qwen2.5-coder:3b", 1_900_000_000),
            model("llama3.2:3b", 2_000_000_000),
        ]),
        Some("llama3.2:3b".into())
    );
    assert_eq!(
        pick(vec![model("only-coder:3b", 1)]),
        Some("only-coder:3b".into())
    );
    assert_eq!(pick(vec![model("llava:7b", 1)]), None);
    assert_eq!(local_model(&serde_json::json!({})), None);
}

#[test]
fn only_this_computer_counts_as_a_local_model_address() {
    use wtype_voice::config::is_loopback;
    assert!(is_loopback("http://127.0.0.1:11434/v1"));
    assert!(is_loopback("http://localhost:11434/v1"));
    assert!(is_loopback("http://[::1]:8000/v1"));
    assert!(!is_loopback("https://api.groq.com/openai/v1"));
    assert!(!is_loopback("https://localhost.example.com/v1"));
}

#[test]
fn settings_and_notes_move_over_from_the_old_name_once() {
    use wtype_voice::config::adopt_old_folder;
    let root = tempfile::tempdir().unwrap();
    let old = root.path().join("notype");
    std::fs::create_dir(&old).unwrap();
    std::fs::write(old.join("notes.txt"), "synthetic").unwrap();
    std::fs::write(old.join("typing.token"), "synthetic").unwrap();
    assert!(adopt_old_folder(root.path()));
    let new = root.path().join("wtype-voice");
    assert_eq!(
        std::fs::read_to_string(new.join("notes.txt")).unwrap(),
        "synthetic"
    );
    assert!(!new.join("typing.token").exists() && !old.exists());

    // The second name moves over too.
    let other = tempfile::tempdir().unwrap();
    std::fs::create_dir(other.path().join("typeslip")).unwrap();
    assert!(adopt_old_folder(other.path()));
    assert!(other.path().join("wtype-voice").is_dir());

    // Never over data that is already under the new name.
    std::fs::create_dir(&old).unwrap();
    assert!(!adopt_old_folder(root.path()));
    assert!(old.exists());
}

/// Feed `Quiet` thirty levels a second between two times in seconds.
fn listen(
    quiet: &mut wtype_voice::recording::Quiet,
    seconds: std::ops::Range<u64>,
    held: bool,
    level: impl Fn(u64) -> f32,
) -> Option<(u64, bool)> {
    (seconds.start * 30..seconds.end * 30).find_map(|tick| {
        let elapsed = std::time::Duration::from_millis(tick * 1000 / 30);
        quiet
            .update(elapsed, level(tick), held)
            .map(|heard| (elapsed.as_secs(), heard))
    })
}

#[test]
fn a_forgotten_hands_free_recording_ends_after_quiet() {
    use wtype_voice::recording::Quiet;
    // Words with short gaps keep it open well past the limit.
    let speech = |tick: u64| if tick % 30 < 20 { 0.08 } else { 0.001 };
    let mut quiet = Quiet::default();
    assert_eq!(listen(&mut quiet, 0..120, false, speech), None);
    assert_eq!(
        listen(&mut quiet, 120..200, false, |_| 0.001),
        Some((149, true))
    );

    let mut silent = Quiet::default();
    assert_eq!(
        listen(&mut silent, 0..60, false, |_| 0.0),
        Some((30, false))
    );
}

#[test]
fn the_last_ten_seconds_of_quiet_are_counted_down() {
    use std::time::Duration as D;
    let mut quiet = wtype_voice::recording::Quiet::default();
    quiet.update(D::ZERO, 0.002, false);
    quiet.update(D::from_secs(5), 0.08, false);
    assert_eq!(quiet.countdown(D::from_secs(24)), None);
    assert_eq!(quiet.countdown(D::from_secs(25)), Some(10));
    assert_eq!(quiet.countdown(D::from_millis(34_500)), Some(1));
    assert_eq!(quiet.countdown(D::from_secs(35)), None);
    // Speaking again takes it away.
    quiet.update(D::from_secs(30), 0.08, false);
    assert_eq!(quiet.countdown(D::from_secs(31)), None);
}

#[test]
fn a_steady_room_noise_does_not_hold_the_microphone_open() {
    let mut quiet = wtype_voice::recording::Quiet::default();
    let ended = listen(&mut quiet, 0..120, false, |_| 0.02);
    // Noise is not speech, so there is nothing to type.
    assert_eq!(ended, Some((30, false)));
}

#[test]
fn a_held_talk_key_is_never_ended_for_quiet() {
    let mut quiet = wtype_voice::recording::Quiet::default();
    assert_eq!(listen(&mut quiet, 0..100, true, |_| 0.0), None);
    // Latching hands-free afterwards starts a full quiet period.
    assert_eq!(
        listen(&mut quiet, 100..160, false, |_| 0.0),
        Some((129, false))
    );
}

// Only Linux ever saved the old defaults.
#[cfg(target_os = "linux")]
#[test]
fn the_old_long_shortcut_defaults_become_two_key_ones() {
    use std::os::unix::fs::PermissionsExt;
    use wtype_voice::config::Config;
    let folder = tempfile::tempdir().unwrap();
    std::fs::set_permissions(folder.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let path = folder.path().join("settings.json");
    let mut config = Config {
        hold_shortcut: "CTRL+ALT+space".into(),
        toggle_shortcut: "CTRL+ALT+SHIFT+space".into(),
        ..Config::default()
    };
    config.save(&path).unwrap();
    let loaded = Config::load(&path).unwrap();
    assert_eq!(loaded.hold_shortcut, "CTRL+space");
    assert_eq!(loaded.toggle_shortcut, "LOGO+z");

    // A combination the person picked is theirs to keep.
    config.hold_shortcut = "CTRL+ALT+d".into();
    config.save(&path).unwrap();
    let loaded = Config::load(&path).unwrap();
    assert_eq!(loaded.hold_shortcut, "CTRL+ALT+d");
    assert_eq!(loaded.toggle_shortcut, "CTRL+ALT+SHIFT+space");
}

#[test]
fn a_recorded_shortcut_needs_a_modifier_or_a_function_key() {
    use wtype_voice::shortcuts::recorded;
    let keys = |ctrl, alt, shift, logo, key| recorded(ctrl, alt, shift, logo, key);
    assert_eq!(
        keys(true, false, false, false, "space").unwrap(),
        "CTRL+space"
    );
    assert_eq!(keys(false, false, false, true, "Z").unwrap(), "LOGO+z");
    assert_eq!(
        keys(true, true, true, false, "d").unwrap(),
        "CTRL+ALT+SHIFT+d"
    );
    assert_eq!(keys(false, false, false, false, "F8").unwrap(), "F8");
    // These would take ordinary typing away from every other app.
    assert_eq!(keys(false, false, false, false, "a"), None);
    assert_eq!(keys(false, false, true, false, "A"), None);
    // A modifier on its own is not a shortcut.
    assert_eq!(keys(true, false, false, false, "Control_L"), None);
}

#[test]
fn each_action_needs_its_own_shortcut_and_unused_ones_are_not_saved() {
    use wtype_voice::config::Config;
    let mut config = Config::default();
    assert!(config.extra_shortcuts().is_empty());
    assert!(!serde_json::to_string(&config)
        .unwrap()
        .contains("paste_shortcut"));
    config.paste_shortcut = "CTRL+ALT+v".into();
    config.validate().unwrap();
    assert_eq!(config.extra_shortcuts().len(), 1);
    config.cancel_shortcut = "ctrl+alt+V".into();
    assert!(config.validate().is_err());
    config.cancel_shortcut = config.hold_shortcut.clone();
    assert!(config.validate().is_err());
}

#[test]
fn recorded_shortcuts_are_shown_as_printed_on_the_keys() {
    use wtype_voice::shortcuts::key_names;
    assert_eq!(key_names("CTRL+ALT+SHIFT+k"), ["Ctrl", "Alt", "Shift", "K"]);
}

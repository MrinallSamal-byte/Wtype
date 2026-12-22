//! Needs the real speech model, so it only runs when asked:
//! TYPESLIP_MODEL_DIR=/path/to/model cargo test --release --test engine -- --ignored
#![cfg(feature = "desktop")]

use typeslip::engine::Engine;

#[test]
#[ignore = "needs the speech model"]
fn the_model_can_be_loaded_again_after_it_was_released() {
    let dir =
        std::path::PathBuf::from(std::env::var_os("TYPESLIP_MODEL_DIR").expect("model folder"));
    for _ in 0..2 {
        let mut engine = Engine::load(&dir).expect("model loads");
        assert_eq!(engine.transcribe(&vec![0.0; 16_000]).unwrap(), "");
    }
}

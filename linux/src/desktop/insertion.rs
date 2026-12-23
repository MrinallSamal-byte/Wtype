//! Accessibility insertion is only on Linux. These keep the same interface; no
//! ticket is ever issued, so text is pasted or typed instead.
use std::sync::{atomic::AtomicBool, Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    Inserted,
    Unavailable,
    UnsafeField,
    Changed,
    Unconfirmed,
    Cancelled,
}
impl Delivery {
    pub fn message(self) -> &'static str {
        "Result retained. Use Copy and paste manually."
    }
}
#[derive(Clone)]
pub struct Integration;
pub struct Ticket;
impl Ticket {
    pub fn deliver(self, _text: String, _cancelled: Arc<AtomicBool>) -> Delivery {
        Delivery::Unavailable
    }
}
impl Integration {
    pub fn start() -> Self {
        Self
    }
    pub fn ready(&self) -> bool {
        false
    }
    pub fn prepare(&self) -> Option<Ticket> {
        None
    }
    pub fn stop(&self) {}
}

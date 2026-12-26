use super::*;

pub enum Event {
    ModsChanged,
    ViewProgress(ViewProgress),
    SandboxProgress(SandboxProgress),
    SaveCopy(SaveCopy),
    Console(ConsoleLines),
    Session(Box<SessionState>),
    Meter(Box<MeterEvent>),
    Measurement(String),
    Trial(Trial),
    Window(WindowAction),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WindowAction {
    Minimize,
    Restore,
}

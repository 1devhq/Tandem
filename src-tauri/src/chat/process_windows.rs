// Do not launch CLI subprocesses until Windows sandbox and cancellation
// semantics have been implemented. Direct HTTP API providers are independent.
use super::history::Res;
use std::{process::Command, sync::atomic::AtomicBool};
const UNAVAILABLE: &str = "Native CLI execution is not yet available on Windows. Use API chat.";
pub fn run_streaming_chunks(
    _: Command,
    _: &str,
    _: &AtomicBool,
    _: u64,
    _: &mut dyn FnMut(&str),
) -> Res<String> {
    Err(UNAVAILABLE.into())
}
pub fn run_streaming_lines(
    _: Command,
    _: &str,
    _: &AtomicBool,
    _: u64,
    _: &mut dyn FnMut(&str),
) -> Res<String> {
    Err(UNAVAILABLE.into())
}
#[cfg(test)]
pub fn run(_: Command, _: &str, _: &AtomicBool, _: u64) -> Res<String> {
    Err(UNAVAILABLE.into())
}
pub struct StdioRpcProcess;
impl StdioRpcProcess {
    pub fn spawn(_: Command, _: u64) -> Res<Self> {
        Err(UNAVAILABLE.into())
    }
    pub fn send_line(&mut self, _: &str, _: &AtomicBool) -> Res<()> {
        Err(UNAVAILABLE.into())
    }
    pub fn read_line(&mut self, _: &AtomicBool) -> Res<Option<String>> {
        Err(UNAVAILABLE.into())
    }
    pub fn close_and_wait(self) {}
}

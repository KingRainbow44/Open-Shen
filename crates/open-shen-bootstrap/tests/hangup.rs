#![cfg(unix)]

use std::time::Duration;

use open_shen_bootstrap::ShutdownSignal;

fn hang_up() {
    // SAFETY: a signal to our own process, which the shutdown handler catches.
    let sent = unsafe { libc::kill(libc::getpid(), libc::SIGHUP) };
    assert_eq!(sent, 0);
}

#[tokio::test(start_paused = true)]
async fn a_hangup_shuts_down_and_a_second_one_does_not_force_the_exit() {
    let signal = ShutdownSignal::install().unwrap();
    let token = signal.token();

    hang_up();
    let cancelled = tokio::time::timeout(Duration::from_secs(5), token.cancelled());
    assert!(cancelled.await.is_ok());

    // A forced exit here ends the test binary with 130.
    hang_up();
    tokio::time::sleep(Duration::from_secs(5)).await;
}

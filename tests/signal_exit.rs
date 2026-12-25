//! How a POSIX interface ends on a terminal's signal, seen from its parent: killed by that signal once its actions are
//! stopped, and at once on a second signal while the stop still runs. Each case runs this test binary again as the
//! interface, since a signal ends the process that takes it.

#![cfg(unix)]

mod fixture_home;

use std::io::{BufRead, BufReader};
use std::os::unix::process::ExitStatusExt;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use fixture_home::{FixtureHome, HANG_ACTION, HungProcesses, PATIENCE, client, support};
use spisor_interface::terminal::stop_actions_on_signal;
use spisor_interface::work::Actions;
use terminal_pages::signals::end_after;

const MODE: &str = "SPISOR_SIGNAL_EXIT_MODE";
const SIGTERM: i32 = 15;

fn wait_forever() -> ! {
    loop {
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// The interface the parent signals: with `hung-run` an action hung in its child and grandchild, whose pids it
/// prints; with `held-stop` a run no worker ever answers, so its stop never ends.
#[test]
fn the_interface_a_parent_signals() {
    let Ok(mode) = std::env::var(MODE) else {
        return;
    };
    let actions = Actions::default();
    let mut runs = Vec::new();
    let mut said = "ready".to_owned();
    let home = FixtureHome::lay_out_with_actions("signal-exit");
    if mode == "hung-run" {
        let client = client();
        let (_model, request) = home.running(&client, HANG_ACTION);
        runs.push(home.run_on_a_worker(&request, &actions));
        let hung = home.hung_processes();
        said = format!("ready {} {}", hung.0[0], hung.0[1]);
        std::mem::forget(hung);
    } else {
        std::mem::forget(actions.start());
    }
    let _signals = stop_actions_on_signal(actions, end_after).expect("the signals are taken");
    println!("{said}");
    wait_forever();
}

struct Interface {
    child: Child,
    pids: Vec<u32>,
}

impl Interface {
    fn start(mode: &str) -> Interface {
        let mut child = Command::new(std::env::current_exe().expect("the test binary's path"))
            .args(["the_interface_a_parent_signals", "--exact", "--nocapture"])
            .env(MODE, mode)
            .stdout(Stdio::piped())
            .spawn()
            .expect("the interface starts");
        let output = child.stdout.take().expect("its output is piped");
        let ready = BufReader::new(output)
            .lines()
            .map_while(Result::ok)
            .find(|line| line.starts_with("ready"))
            .expect("the interface says it is ready");
        let pids = ready
            .split_whitespace()
            .skip(1)
            .map(|pid| pid.parse().expect("a pid"))
            .collect();
        Interface { child, pids }
    }

    fn signal(&self) {
        let sent = Command::new("kill")
            .args(["-TERM", &self.child.id().to_string()])
            .status()
            .expect("kill runs");
        assert!(sent.success());
    }

    fn ended_within(&mut self, patience: Duration) -> Option<ExitStatus> {
        let started = Instant::now();
        while started.elapsed() < patience {
            if let Some(status) = self.child.try_wait().expect("the interface is waited on") {
                return Some(status);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        None
    }
}

impl Drop for Interface {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        drop(HungProcesses(std::mem::take(&mut self.pids)));
        let _ = std::fs::remove_dir_all(
            support::repository_root()
                .join("build")
                .join("scratch")
                .join(format!("signal-exit-{}", self.child.id())),
        );
    }
}

#[test]
fn the_interface_is_killed_by_the_signal_once_its_actions_are_stopped() {
    let mut interface = Interface::start("hung-run");
    interface.signal();
    let status = interface
        .ended_within(PATIENCE)
        .expect("the interface ended");
    assert_eq!(status.signal(), Some(SIGTERM), "{status:?}");
    let hung = HungProcesses(std::mem::take(&mut interface.pids));
    assert!(hung.all_stopped(), "still running: {:?}", hung.0);
}

#[test]
fn a_second_signal_ends_the_interface_while_its_stop_still_runs() {
    let mut interface = Interface::start("held-stop");
    interface.signal();
    assert!(
        interface.ended_within(Duration::from_millis(500)).is_none(),
        "the interface ended before its actions were stopped"
    );
    interface.signal();
    let status = interface
        .ended_within(PATIENCE)
        .expect("the second signal ended the interface");
    assert_eq!(status.signal(), Some(SIGTERM), "{status:?}");
}

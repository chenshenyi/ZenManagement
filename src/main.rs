//! Zen Management：在 Mac 上管理 Kobo 上的 Zen 閱讀器。沒帶子命令（從 .app 開啟）時開視窗，否則執行命令列。

mod actions;
mod cli;
mod device;
mod gui;
mod import;
mod library;
mod maintenance;
mod migrate;
mod paths;
mod problem;
mod update;
mod zen;

use std::process::ExitCode;

use clap::Parser as _;

use problem::Problem;

fn main() -> ExitCode {
    let parsed = cli::Cli::parse();
    match cli::run(&parsed) {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            report_failure(&problem);
            ExitCode::from(problem.exit_code())
        }
    }
}

#[expect(clippy::print_stderr, reason = "無法完成時的訊息印到 stderr")]
fn report_failure(problem: &Problem) {
    eprintln!("{}", problem.message());
}

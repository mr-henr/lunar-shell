fn main() {
    shell_win::power::run(shell_win::power::Action::Lock);
    std::thread::sleep(std::time::Duration::from_secs(30));
}

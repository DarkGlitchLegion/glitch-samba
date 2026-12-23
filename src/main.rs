mod auth;
mod dashboard;

fn main() -> eframe::Result {
    dashboard::dashboard::run()
}

use ffinder_service_host::{
    ServiceHostConfig, run_service_host_request_count, run_windows_service,
};

fn main() {
    match ServiceHostConfig::from_args(std::env::args_os()) {
        Ok(config) => run(config),
        Err(error) => {
            eprintln!("ffinder-service-host configuration error: {error}");
            std::process::exit(2);
        }
    }
}

fn run(config: ServiceHostConfig) {
    if config.windows_service() {
        match run_windows_service(config) {
            Ok(()) => return,
            Err(error) => {
                eprintln!("ffinder-service-host service runtime error: {error}");
                std::process::exit(1);
            }
        }
    }

    let request_count = config.request_limit().unwrap_or(usize::MAX);
    match run_service_host_request_count(config, request_count) {
        Ok(report) => {
            println!(
                "ffinder-service-host stopped after serving {} request(s); folder_root_config={}",
                report.requests_served(),
                report.folder_root_config_path().display()
            );
        }
        Err(error) => {
            eprintln!("ffinder-service-host runtime error: {error}");
            std::process::exit(1);
        }
    }
}

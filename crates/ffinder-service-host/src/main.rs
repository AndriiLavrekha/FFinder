use ffinder_service_host::ServiceHostConfig;

fn main() {
    match ServiceHostConfig::from_args(std::env::args_os()) {
        Ok(config) => {
            println!(
                "ffinder-service-host configured: pipe={} folder_root_config={} request_limit={}",
                config.pipe_name(),
                config.folder_root_config_path().display(),
                config
                    .request_limit()
                    .map_or_else(|| "unbounded".to_owned(), |limit| limit.to_string())
            );
        }
        Err(error) => {
            eprintln!("ffinder-service-host configuration error: {error}");
            std::process::exit(2);
        }
    }
}

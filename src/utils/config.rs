use once_cell::sync::Lazy;
use serde::Deserialize;

#[derive(Deserialize)]
pub struct DomjudgeConfig {
    pub url: String,
    pub contest_id: String,
    pub token: String,
    pub cookie: String,
}

pub static CFG: Lazy<DomjudgeConfig> = Lazy::new(|| {
    let config_str = std::fs::read_to_string("config.toml").expect("Unable to find the config.toml file in the working directory. Please create one based on the provided example.");
    toml::from_str(&config_str).expect("Failed to parse config.toml file.")
});

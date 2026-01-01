use std::time::Duration;

use once_cell::sync::Lazy;
use reqwest::{
    Client,
    header::{AUTHORIZATION, COOKIE, HeaderMap},
};

use crate::utils::config::CFG;

pub static CLIENT: Lazy<Client> = Lazy::new(|| {
    Client::builder()
        .connection_verbose(false)
        .timeout(Duration::from_secs(6))
        .default_headers({
            let mut headers = HeaderMap::new();
            headers.insert(
                COOKIE,
                CFG.cookie
                    .parse()
                    .expect("Failed to parse the cookie into HTTP request header content."),
            );
            headers.insert(
                AUTHORIZATION,
                CFG.token
                    .parse()
                    .expect("Failed to parse the token into HTTP request header content."),
            );
            headers
        })
        .build()
        .expect("Failed to build request client.")
});

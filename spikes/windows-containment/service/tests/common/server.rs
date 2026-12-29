//! The real HTTP server on a loopback port that the system picks.

use std::sync::Arc;

use reqwest::{Client, Method, RequestBuilder};
use service::Service;
use tokio::net::TcpListener;

use crate::common::Env;

/// What the service has logged.
pub fn log(env: &Env) -> String {
    std::fs::read_to_string(&env.config.log_file).unwrap()
}

pub struct Server {
    base: String,
    client: Client,
}

impl Server {
    /// Serves until the test's runtime is dropped. The port is taken before this returns.
    pub async fn start(service: Arc<Service>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(service::http::serve(
            service,
            listener,
            std::future::pending(),
        ));
        let client = Client::builder().no_proxy().build().unwrap();
        Self { base, client }
    }

    pub fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.client.request(method, format!("{}{path}", self.base))
    }
}

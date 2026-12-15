use std::thread;

use reqwest::{Certificate, ClientBuilder, Method, Url};
use tokio::{
    runtime::Handle,
    sync::oneshot::{self, Sender},
    task::JoinHandle,
};

use crate::{
    address::{PICTURE_BOUND, Received, Remote, remote},
    capability::Origins,
    perform::{Hop, asynchronous, reached, reason},
};

pub struct Pictures {
    client: reqwest::Client,
    network: Handle,
    _stop: Sender<()>,
}

pub struct Transfer(JoinHandle<()>);

impl Drop for Transfer {
    fn drop(&mut self) {
        self.0.abort();
    }
}

fn hop(url: &Url, images: &Origins) -> Result<(), String> {
    match remote(url.as_str(), images) {
        Remote::Allowed(_) => Ok(()),
        Remote::Refused(reason) => Err(format!("the redirect to {url} is refused: {reason}")),
        Remote::Local => Err(format!(
            "the redirect to {url} is refused: it is not an https address"
        )),
    }
}

async fn received(client: &reqwest::Client, url: &str, images: &Origins) -> Received {
    let parsed = reason(Url::parse(url), &format!("{url} is not an address"))?;
    let start = Hop {
        url: parsed,
        method: Method::GET,
        headers: Vec::new(),
        body: None,
    };
    let check = |url: &Url| hop(url, images);
    let mut response = reached(client, &check, url, start).await?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(format!("{url} answered HTTP {status}"));
    }
    let over = || format!("the picture at {url} is larger than {PICTURE_BOUND} bytes");
    if response
        .content_length()
        .is_some_and(|length| length > PICTURE_BOUND)
    {
        return Err(over());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = reason(
        response.chunk().await,
        &format!("the picture at {url} could not be read"),
    )? {
        bytes.extend_from_slice(&chunk);
        if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > PICTURE_BOUND {
            return Err(over());
        }
    }
    Ok(bytes)
}

impl Pictures {
    fn with(builder: ClientBuilder) -> Result<Self, String> {
        let client = reason(builder.build(), "no HTTP client could be made")?;
        let runtime = reason(
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build(),
            "no network runtime could be made",
        )?;
        let network = runtime.handle().clone();
        let (stop, stopped) = oneshot::channel::<()>();
        reason(
            thread::Builder::new()
                .name(String::from("tx-pictures"))
                .spawn(move || drop(runtime.block_on(stopped))),
            "no network thread could be started",
        )?;
        Ok(Self {
            client,
            network,
            _stop: stop,
        })
    }

    pub fn new() -> Result<Self, String> {
        Self::with(asynchronous())
    }

    pub fn trusting(certificate: &[u8]) -> Result<Self, String> {
        let certificate = reason(
            Certificate::from_der(certificate),
            "the certificate cannot be read",
        )?;
        Self::with(asynchronous().tls_certs_only([certificate]))
    }

    pub fn transfer(
        &self,
        url: &str,
        images: &Origins,
        done: impl FnOnce(Received) + Send + 'static,
    ) -> Transfer {
        let client = self.client.clone();
        let url = url.to_owned();
        let images = images.clone();
        Transfer(self.network.spawn(async move {
            done(received(&client, &url, &images).await);
        }))
    }
}

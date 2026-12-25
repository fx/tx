use std::{
    fmt::Display,
    io::{Read, Write},
    time::Duration,
};

use reqwest::{
    blocking::{Client, RequestBuilder, Response},
    header::{ACCEPT, AUTHORIZATION},
    redirect::Policy,
};
use serde_json::Value;
use tx_market::{Version, git::Environment};
use url::{Host, Url};

const TOKENS: [&str; 2] = ["GH_TOKEN", "GITHUB_TOKEN"];

#[derive(Clone, Debug)]
pub struct Release {
    pub tag: String,
    pub version: Version,
    assets: Vec<(String, String)>,
}

impl Release {
    pub fn asset(&self, name: &str) -> Option<&str> {
        self.assets
            .iter()
            .find(|(asset, _)| asset == name)
            .map(|(_, url)| url.as_str())
    }
}

pub fn token(environment: &Environment) -> Option<String> {
    TOKENS.iter().find_map(|key| {
        environment
            .get(key)
            .and_then(|value| value.to_str())
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    })
}

pub fn reason<T, E: Display>(result: Result<T, E>, context: impl Display) -> Result<T, String> {
    match result {
        Ok(value) => Ok(value),
        Err(error) => Err(format!("{context}: {error}")),
    }
}

const REDIRECTS: usize = 10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Releases {
    pub url: String,
    pub authenticated: bool,
    pub loopback: bool,
}

#[must_use]
pub fn permitted(url: &Url, loopback: bool) -> bool {
    match (url.scheme(), url.host()) {
        ("https", Some(_)) => true,
        ("http", Some(Host::Ipv4(address))) => loopback && address.is_loopback(),
        ("http", Some(Host::Ipv6(address))) => loopback && address.is_loopback(),
        _ => false,
    }
}

fn refusal(url: &str) -> String {
    format!("refused {url}: tx retrieves releases over HTTPS only")
}

pub struct Transport {
    following: Client,
    direct: Client,
    loopback: bool,
}

impl Transport {
    pub fn new(version: &str, loopback: bool) -> Result<Self, String> {
        let builder = || {
            Client::builder()
                .user_agent(format!("tx/{version}"))
                .connect_timeout(Duration::from_secs(30))
                .https_only(!loopback)
        };
        let policy = Policy::custom(move |attempt| {
            if attempt.previous().len() >= REDIRECTS {
                attempt.error(format!("more than {REDIRECTS} redirects"))
            } else if permitted(attempt.url(), loopback) {
                attempt.follow()
            } else {
                let refused = refusal(attempt.url().as_str());
                attempt.error(refused)
            }
        });
        let prepare = "cannot prepare an HTTP client";
        Ok(Self {
            following: reason(builder().redirect(policy).build(), prepare)?,
            direct: reason(builder().redirect(Policy::none()).build(), prepare)?,
            loopback,
        })
    }

    fn get(&self, client: &Client, url: &str) -> Result<RequestBuilder, String> {
        match Url::parse(url) {
            Ok(parsed) if permitted(&parsed, self.loopback) => Ok(client.get(parsed)),
            _ => Err(refusal(url)),
        }
    }

    pub fn latest(&self, releases: &Releases, token: Option<&str>) -> Result<Release, String> {
        let url = releases.url.as_str();
        let token = token.filter(|_| releases.authenticated);
        let client = if token.is_some() {
            &self.direct
        } else {
            &self.following
        };
        let mut request = self
            .get(client, url)?
            .header(ACCEPT, "application/vnd.github+json");
        if let Some(token) = token {
            request = request.header(AUTHORIZATION, format!("Bearer {token}"));
        }
        let body = text(url, request.send())?;
        serde_json::from_str::<Value>(&body)
            .ok()
            .as_ref()
            .and_then(parse)
            .ok_or(format!(
                "{url} did not describe a release with a semantic version"
            ))
    }

    pub fn fetch(&self, url: &str) -> Result<String, String> {
        text(url, self.get(&self.following, url)?.send())
    }

    pub fn download(&self, url: &str, into: &mut dyn Write) -> Result<(), String> {
        let mut response = checked(self.get(&self.following, url)?.send(), url)?;
        let mut buffer = vec![0; 64 * 1024];
        loop {
            let read = response.read(&mut buffer);
            let count = reason(read, format_args!("cannot download {url}"))?;
            if count == 0 {
                return Ok(());
            }
            let written = into.write_all(&buffer[..count]);
            reason(written, "cannot write the new executable")?;
        }
    }
}

fn checked(response: reqwest::Result<Response>, url: &str) -> Result<Response, String> {
    let response = reason(response, format_args!("cannot reach {url}"))?;
    let status = response.status();
    if status.is_success() {
        Ok(response)
    } else {
        Err(format!("{url} answered {status}"))
    }
}

fn parse(value: &Value) -> Option<Release> {
    let tag = value.get("tag_name")?.as_str()?.to_owned();
    let version = Version::parse(tag.strip_prefix('v').unwrap_or(&tag))?;
    let assets = value
        .get("assets")?
        .as_array()?
        .iter()
        .filter_map(|asset| {
            Some((
                asset.get("name")?.as_str()?.to_owned(),
                asset.get("browser_download_url")?.as_str()?.to_owned(),
            ))
        })
        .collect();
    Some(Release {
        tag,
        version,
        assets,
    })
}

fn text(url: &str, sent: reqwest::Result<Response>) -> Result<String, String> {
    reason(
        checked(sent, url)?.text(),
        format_args!("cannot download {url}"),
    )
}

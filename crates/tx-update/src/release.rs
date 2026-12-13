use std::{fmt::Display, io::Write, time::Duration};

use reqwest::{
    blocking::{Client, Response},
    header::{ACCEPT, AUTHORIZATION},
};
use serde_json::Value;
use tx_market::{Version, git::Environment};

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

pub fn client(version: &str) -> Result<Client, String> {
    reason(
        Client::builder()
            .user_agent(format!("tx/{version}"))
            .connect_timeout(Duration::from_secs(30))
            .build(),
        "cannot prepare an HTTP client",
    )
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

pub fn latest(client: &Client, url: &str, token: Option<&str>) -> Result<Release, String> {
    let mut request = client
        .get(url)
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

fn text(url: &str, sent: reqwest::Result<Response>) -> Result<String, String> {
    reason(
        checked(sent, url)?.text(),
        format_args!("cannot download {url}"),
    )
}

pub fn fetch(client: &Client, url: &str) -> Result<String, String> {
    text(url, client.get(url).send())
}

pub fn download(client: &Client, url: &str, into: &mut dyn Write) -> Result<(), String> {
    reason(
        checked(client.get(url).send(), url)?.copy_to(into),
        format_args!("cannot download {url}"),
    )
    .map(drop)
}

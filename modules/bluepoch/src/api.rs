use kit::crypto::md5_hex;
use mitsuki_module::Game;
use mitsuki_module::anyhow::{Context, Result, bail};
use mitsuki_module::http::Request;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

const WINDOWS: u32 = 2;
const RELEASE: u32 = 4;
const OK: i64 = 200;

#[derive(Deserialize)]
pub struct Api {
    update_url: String,
    activity_url: String,
    pub game_id: String,
    channel_id: u32,
    sub_channel_id: String,
    pub product: String,
    pub background: String,
    pub site: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdateRequest<'a> {
    game_id: &'a str,
    os_type: u32,
    env_type: u32,
    channel_id: u32,
    sub_channel_id: &'a str,
    current_version: &'a str,
    target_version: Option<&'a str>,
    sign: String,
}

#[derive(Deserialize)]
struct Envelope<T> {
    code: i64,
    msg: String,
    data: Option<T>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Latest {
    latest_version: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Packages {
    #[serde(rename = "fullPackage")]
    full: Option<Package>,
    #[serde(rename = "diffPackage")]
    pub diff: Option<Package>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Package {
    package_urls: Vec<String>,
    #[serde(rename = "packageRealSize")]
    pub unpacked_size: u64,
}

pub struct Part {
    pub url: String,
    pub size: u64,
    pub md5: String,
}

impl Api {
    pub fn of(game: &Game) -> Result<Self> {
        game.config()
    }

    pub fn latest_version(&self) -> Result<String> {
        let latest: Latest = self.update("version", "", None)?;
        Ok(latest.latest_version)
    }

    pub fn packages(&self, from: &str, to: &str) -> Result<Packages> {
        self.update("resource", from, Some(to))
    }

    pub fn full_package(&self, version: &str) -> Result<Package> {
        self.packages("", version)?
            .full
            .context("bluepoch answered no full package")
    }

    pub fn activity<T: DeserializeOwned>(&self, path: &str, body: &impl Serialize) -> Result<T> {
        post(&format!("{}/{path}", self.activity_url), body)
    }

    fn update<T: DeserializeOwned>(&self, path: &str, from: &str, to: Option<&str>) -> Result<T> {
        let sign = md5_hex(format!(
            "{}_{WINDOWS}_{RELEASE}_{}_{}_{from}",
            self.game_id, self.channel_id, self.sub_channel_id
        ));
        let request = UpdateRequest {
            game_id: &self.game_id,
            os_type: WINDOWS,
            env_type: RELEASE,
            channel_id: self.channel_id,
            sub_channel_id: &self.sub_channel_id,
            current_version: from,
            target_version: to,
            sign,
        };
        post(&format!("{}/{path}", self.update_url), &request)
    }
}

impl Package {
    pub fn parts(&self) -> Result<Vec<Part>> {
        self.package_urls.iter().map(|url| Part::of(url)).collect()
    }
}

impl Part {
    fn of(url: &str) -> Result<Self> {
        let fields: Vec<_> = url.split('_').map(str::trim).collect();
        let field = |key: &str| {
            fields
                .iter()
                .skip_while(|field| **field != key)
                .nth(1)
                .with_context(|| format!("no {key} in the name of {url}"))
        };
        Ok(Self {
            size: field("size")?.parse()?,
            md5: field("md5")?.to_string(),
            url: url.replace(' ', "%20"),
        })
    }
}

pub fn total(parts: &[Part]) -> u64 {
    parts.iter().map(|part| part.size).sum()
}

fn post<T: DeserializeOwned>(url: &str, body: &impl Serialize) -> Result<T> {
    let answer: Envelope<T> = Request::post(url)
        .header("Content-Type", "application/json")
        .body(serde_json::to_vec(body)?)
        .send()?
        .check()?
        .json()?;
    if answer.code != OK {
        bail!("bluepoch answered {}: {}", answer.code, answer.msg);
    }
    answer.data.context("bluepoch answered no data")
}

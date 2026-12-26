use std::collections::BTreeMap;

use kit::de;
use kit::path::join;
use kit::web_cache::newest_key;
use mitsuki_module::anyhow::{Context, Result, bail};
use mitsuki_module::http::Request;
use mitsuki_module::pulls::{Banner, BannerPulls, Pull, PullsHistory, SavedPulls};
use mitsuki_module::{Abilities, Game, folder};
use serde::Deserialize;

const BROWSERS: &str = "webCaches";
const CACHE: &str = "Cache/Cache_Data";
const PAGE: &str = "auth_appid=webview_gacha";
const LINK_PARAMS: [&str; 6] = [
    "authkey",
    "authkey_ver",
    "sign_type",
    "game_biz",
    "region",
    "lang",
];

const WAIT_MS: u64 = 300;
const PAGE_SIZE: u32 = 20;

#[derive(Deserialize)]
struct Config {
    pulls_history_url: String,
    pulls_banners: Vec<BannerConfig>,
    pulls_rarities: BTreeMap<u8, RarityConfig>,
}

#[derive(Deserialize)]
struct RarityConfig {
    color: Option<String>,
    label: Option<String>,
}

#[derive(Deserialize)]
struct BannerConfig {
    id: String,
    name: String,
    hard_pity: u32,
    #[serde(default = "default_endpoint")]
    endpoint: String,
    real_type: Option<String>,
}

fn default_endpoint() -> String {
    "getGachaLog".to_string()
}

#[derive(Deserialize)]
struct Answer {
    retcode: i64,
    #[serde(default)]
    message: String,
    data: Option<Page>,
}

#[derive(Deserialize)]
struct Page {
    list: Vec<Record>,
}

#[derive(Deserialize)]
struct Record {
    id: String,
    uid: String,
    item_id: String,
    name: String,
    item_type: String,
    #[serde(deserialize_with = "de::number")]
    rank_type: u64,
    time: String,
}

pub fn abilities(game: &Game) -> Abilities {
    let Ok(config) = game.config::<Config>() else {
        return Abilities::default();
    };
    let mut abilities = Abilities {
        pulls_history: true,
        ..Abilities::default()
    };
    for (rarity, RarityConfig { color, label }) in config.pulls_rarities {
        abilities
            .rarity_colors
            .extend(color.map(|color| (rarity, color)));
        abilities
            .rarity_labels
            .extend(label.map(|label| (rarity, label)));
    }
    abilities
}

pub fn history(game: &Game, saved: &SavedPulls) -> Result<Option<PullsHistory>> {
    let config: Config = game.config()?;
    let Some(link) = newest_link(game)? else {
        return Ok(None);
    };
    let top_rarity = config.pulls_rarities.into_keys().next_back();
    let top_rarity = top_rarity.context("the manifest lists no rarities")?;
    let mut account = None;
    let mut banners = Vec::new();
    for banner in config.pulls_banners {
        let mut first_page = format!(
            "{}?{link}&gacha_type={}&size={PAGE_SIZE}",
            join(&[&config.pulls_history_url, &banner.endpoint]),
            banner.id
        );
        if let Some(real_type) = &banner.real_type {
            first_page.push_str(&format!("&real_gacha_type={real_type}"));
        }
        let records = records(&first_page, |record| {
            saved.covers(&record.uid, &banner.id, &record.pull())
        })?;
        if let Some(record) = records.first() {
            account.get_or_insert_with(|| record.uid.clone());
        }
        banners.push(BannerPulls {
            pulls: records.iter().map(Record::pull).collect(),
            banner: Banner {
                id: banner.id,
                name: banner.name,
                top_rarity,
                hard_pity: banner.hard_pity,
                pulls_per_pity: 1,
            },
        });
    }
    let account = account.context("the publisher has no pulls for this account")?;
    Ok(Some(PullsHistory { account, banners }))
}

fn records(first_page: &str, already_saved: impl Fn(&Record) -> bool) -> Result<Vec<Record>> {
    let mut records: Vec<Record> = Vec::new();
    loop {
        let last = records.last().map_or("0", |record| &record.id);
        let page = Page::load(&format!("{first_page}&end_id={last}"))?;
        if page.list.is_empty() {
            return Ok(records);
        }
        records.extend(page.list);
        if records.last().is_some_and(&already_saved) {
            return Ok(records);
        }
    }
}

fn newest_link(game: &Game) -> Result<Option<String>> {
    let browsers = join(&[&game.data_folder, BROWSERS]);
    let mut newest = None;
    for browser in folder::list(&browsers)?.into_iter().flatten() {
        let read = |file: &str| folder::read(&join(&[&browsers, &browser.name, CACHE, file]));
        newest = newest.max(newest_key(read, PAGE)?);
    }
    Ok(newest.and_then(|(_, key)| link_params(&key)))
}

fn link_params(key: &str) -> Option<String> {
    let (_, query) = key.split_once('?')?;
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| {
            pair.split_once('=')
                .is_some_and(|(name, _)| LINK_PARAMS.contains(&name))
        })
        .collect();
    Some(kept.join("&"))
}

impl Page {
    fn load(url: &str) -> Result<Self> {
        let Answer {
            retcode,
            message,
            data,
        } = Request::get(url).wait_ms(WAIT_MS).send()?.check()?.json()?;
        match data {
            Some(page) if retcode == 0 => Ok(page),
            _ => bail!("the history server refused: {message} ({retcode})"),
        }
    }
}

impl Record {
    fn pull(&self) -> Pull {
        Pull {
            item: self.item_id.clone(),
            name: self.name.clone(),
            kind: self.item_type.clone(),
            rarity: self.rank_type as u8,
            time: self.time.clone(),
            skips_pity: false,
        }
    }
}

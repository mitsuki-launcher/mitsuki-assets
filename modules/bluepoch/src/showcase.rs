use kit::showcase::{filled, short_date};
use mitsuki_module::Game;
use mitsuki_module::anyhow::Result;
use mitsuki_module::showcase::{Background, Banner, News, NewsTab, Post};
use serde::{Deserialize, Serialize};

use crate::api::Api;

const TABS: [(u32, &str); 3] = [(4, "News"), (3, "Events"), (2, "Notices")];
const POSTS: u32 = 8;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct About<'a> {
    game_id: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ArticleQuery<'a> {
    game_id: &'a str,
    information_type: u32,
    current: u32,
    page_size: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BaseInfo {
    version_video_url: Option<String>,
}

#[derive(Deserialize)]
struct Banners {
    images: Vec<BannerItem>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BannerItem {
    image_url: String,
    image_link: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Articles {
    page_data: Vec<Article>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Article {
    id: u64,
    title: String,
    online_time: String,
}

pub fn background(game: &Game) -> Result<Option<Background>> {
    let api = Api::of(game)?;
    let about = About {
        game_id: &api.game_id,
    };
    let info: BaseInfo = api.activity("pc/launcher/base-info", &about)?;
    Ok(Some(Background {
        video: info.version_video_url.and_then(filled),
        image: api.background,
    }))
}

pub fn news(game: &Game) -> Result<News> {
    let api = Api::of(game)?;
    let about = About {
        game_id: &api.game_id,
    };
    let shown: Banners = api.activity("pc/launcher/banner", &about)?;
    let banners = shown
        .images
        .into_iter()
        .map(|banner| Banner {
            image: banner.image_url,
            link: banner.image_link.and_then(filled),
        })
        .collect();
    let tabs = match &api.site {
        Some(site) => TABS
            .into_iter()
            .map(|(kind, title)| tab(&api, site, kind, title))
            .collect::<Result<_>>()?,
        None => Vec::new(),
    };
    Ok(News { banners, tabs })
}

fn tab(api: &Api, site: &str, kind: u32, title: &str) -> Result<NewsTab> {
    let query = ArticleQuery {
        game_id: &api.game_id,
        information_type: kind,
        current: 1,
        page_size: POSTS,
    };
    let articles: Articles = api.activity("official/websites/information/query", &query)?;
    let posts = articles
        .page_data
        .into_iter()
        .map(|article| Post {
            title: article.title.trim().to_string(),
            link: format!("{site}/detail.html#newsId?{}", article.id),
            date: short_date(article.online_time.split(' ').next().unwrap_or_default()),
        })
        .collect();
    Ok(NewsTab {
        title: title.to_string(),
        posts,
    })
}

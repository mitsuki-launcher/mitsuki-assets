mod api;
mod plan;
mod showcase;

use kit::unity::product;
use mitsuki_module::anyhow::Result;
use mitsuki_module::folder;
use mitsuki_module::plan::{Job, Plan};
use mitsuki_module::showcase::{Background, News};
use mitsuki_module::{Abilities, Game, GameModule, InstallSize, Update, export};

use api::{Api, total};

const VERSION_FILE: &str = "reverse1999_version.ini";

struct Bluepoch;

export!(Bluepoch);

impl GameModule for Bluepoch {
    fn install_size(game: &Game, _packs: &[String]) -> Result<InstallSize> {
        let api = Api::of(game)?;
        let package = api.full_package(&api.latest_version()?)?;
        Ok(InstallSize {
            download_bytes: total(&package.parts()?),
            install_bytes: package.unpacked_size,
        })
    }

    fn check_for_update(game: &Game, installed: &str) -> Result<Option<Update>> {
        let api = Api::of(game)?;
        let version = api.latest_version()?;
        if version == installed {
            return Ok(None);
        }
        let diff = api.packages(installed, &version)?.diff;
        let can_diff = diff.is_some();
        let package = match diff {
            Some(diff) => diff,
            None => api.full_package(&version)?,
        };
        Ok(Some(Update {
            download_bytes: total(&package.parts()?),
            version,
            can_diff,
            delta_supported: true,
            pre_download: false,
        }))
    }

    fn plan(game: &Game, job: &Job, round: u32) -> Result<Option<Plan>> {
        plan::plan(&Api::of(game)?, job, round)
    }

    fn installed_version(_game: &Game) -> Result<Option<String>> {
        let raw = folder::read(VERSION_FILE)?.unwrap_or_default();
        Ok(Some(String::from_utf8_lossy(&raw).trim().to_string())
            .filter(|version| !version.is_empty()))
    }

    fn owns_install(game: &Game) -> Result<bool> {
        let wanted = Api::of(game)?.product;
        Ok(product(&game.data_folder)?.is_some_and(|found| found == wanted))
    }

    fn abilities(_game: &Game) -> Abilities {
        Abilities {
            import: true,
            repair: true,
            ..Abilities::default()
        }
    }

    fn background(game: &Game, _language: &str) -> Result<Option<Background>> {
        showcase::background(game)
    }

    fn news(game: &Game, _language: &str) -> Result<News> {
        showcase::news(game)
    }
}

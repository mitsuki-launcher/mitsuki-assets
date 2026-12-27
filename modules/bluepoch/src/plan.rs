use kit::plan::remote_file;
use kit::seven_zip;
use mitsuki_module::anyhow::{Context, Result};
use mitsuki_module::folder;
use mitsuki_module::plan::{Archive, Hash, Job, Plan};

use crate::api::{Api, Part};

const DELETE_LIST: &str = "deletions.json";
const PATCH_INFO: &str = "metadata.json";

pub fn plan(api: &Api, job: &Job, round: u32) -> Result<Option<Plan>> {
    let version = api.latest_version()?;
    match job {
        Job::Install { .. } => {
            let parts = api.full_package(&version)?.parts()?;
            unpack(version, &parts).map(Some)
        }
        Job::Repair { .. } | Job::Import { .. } => {
            let parts = api.full_package(&version)?.parts()?;
            unpack(version, &broken(parts)?).map(Some)
        }
        Job::Update { from, .. } if round == 0 => patch(api, from, version),
        Job::Update { .. } => clean_up(version),
        Job::AddPack { .. } => Ok(None),
    }
}

fn unpack(version: String, parts: &[Part]) -> Result<Plan> {
    let mut plan = Plan {
        version,
        ..Plan::default()
    };
    for part in parts {
        let file = remote_file(&mut plan, &part.url, part.size, Hash::md5(&part.md5))?;
        plan.archives.push(Archive {
            id: part.md5.clone(),
            parts: vec![file],
            password: None,
            into: String::new(),
        });
    }
    Ok(plan)
}

fn broken(parts: Vec<Part>) -> Result<Vec<Part>> {
    let mut broken = Vec::new();
    for part in parts {
        if !is_intact(&part)? {
            broken.push(part);
        }
    }
    Ok(broken)
}

fn is_intact(part: &Part) -> Result<bool> {
    for file in seven_zip::files(&part.url)? {
        if folder::matches(&file.name, &file.hash)? != Some(true) {
            return Ok(false);
        }
    }
    Ok(true)
}

fn patch(api: &Api, from: &str, version: String) -> Result<Option<Plan>> {
    let Some(package) = api.packages(from, &version)?.diff else {
        return Ok(None);
    };
    Ok(Some(Plan {
        again: true,
        ..unpack(version, &package.parts()?)?
    }))
}

fn clean_up(version: String) -> Result<Option<Plan>> {
    let Some(raw) = folder::read(DELETE_LIST)? else {
        return Ok(None);
    };
    let mut delete: Vec<String> = serde_json::from_slice(&raw)
        .with_context(|| format!("the patch's {DELETE_LIST} is malformed"))?;
    delete.extend([DELETE_LIST, PATCH_INFO].map(str::to_string));
    Ok(Some(Plan {
        version,
        delete,
        ..Plan::default()
    }))
}

use kit::path::join;
use mitsuki_module::Game;
use mitsuki_module::anyhow::Result;
use mitsuki_module::folder;
use mitsuki_module::packs::{Pack, PackFiles, PackKind, PackSet};
use mitsuki_module::plan::TextFile;
use serde::Deserialize;

#[derive(Deserialize)]
pub struct Voices {
    #[serde(default)]
    voice_dir: String,
    #[serde(default)]
    game_voice_dirs: Vec<String>,
    voice_list: Option<String>,
    #[serde(default, rename = "voice_locales")]
    voices: Vec<Voice>,
}

#[derive(Deserialize)]
struct Voice {
    id: String,
    label: String,
    #[serde(default)]
    short: String,
    #[serde(rename = "folder_name")]
    folder: String,
}

#[derive(Deserialize)]
struct PkgLine {
    #[serde(rename = "remoteName")]
    remote_name: String,
}

#[derive(Clone)]
struct VoiceList {
    path: String,
    folders: Vec<String>,
}

struct Marker {
    name: String,
    files: Vec<String>,
}

impl Voices {
    pub fn of(game: &Game) -> Result<Self> {
        game.config()
    }

    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.voices.iter().map(|voice| voice.id.as_str())
    }

    pub fn pack_set(self) -> PackSet {
        PackSet {
            kind: PackKind::Voice,
            exclusive: false,
            defaults: self.ids().take(1).map(str::to_string).collect(),
            packs: self
                .voices
                .into_iter()
                .map(|voice| Pack {
                    id: voice.id,
                    label: voice.label,
                    short: voice.short,
                    effect: Default::default(),
                })
                .collect(),
        }
    }

    pub fn list_with(&self, game: &Game, packs: &[String]) -> Result<Option<TextFile>> {
        let Some(mut list) = VoiceList::load(game, self)? else {
            return Ok(None);
        };
        for voice in self.voices.iter().filter(|voice| packs.contains(&voice.id)) {
            if !list.folders.contains(&voice.folder) {
                list.folders.push(voice.folder.clone());
            }
        }
        Ok((!list.folders.is_empty()).then(|| list.text_file()))
    }

    pub fn files(&self, game: &Game) -> Result<Vec<PackFiles>> {
        let markers = markers()?;
        let list = VoiceList::load(game, self)?;
        let mut files = Vec::new();
        for voice in &self.voices {
            let dir = join(&[&game.data_folder, &self.voice_dir, &voice.folder]);
            let installed = folder::list(&dir)?.is_some();
            let prefix = format!("{dir}/");
            let marked = markers
                .iter()
                .find(|marker| marker.files.iter().any(|file| file.starts_with(&prefix)));
            let mut game_dirs = Vec::new();
            for game_dir in &self.game_voice_dirs {
                let dir = join(&[&game.data_folder, game_dir, &voice.folder]);
                if folder::list(&dir)?.is_some_and(|entries| !entries.is_empty()) {
                    game_dirs.push(dir);
                }
            }
            let listed = list
                .as_ref()
                .filter(|list| list.folders.contains(&voice.folder));
            files.push(PackFiles {
                id: voice.id.clone(),
                installed,
                downloaded_by_game: !installed && listed.is_some() && !game_dirs.is_empty(),
                paths: marked
                    .into_iter()
                    .flat_map(|marker| marker.files.iter().chain([&marker.name]).cloned())
                    .chain(installed.then_some(dir))
                    .chain(game_dirs)
                    .collect(),
                writes_on_removal: listed
                    .map(|list| list.without(&voice.folder).text_file())
                    .into_iter()
                    .collect(),
            });
        }
        Ok(files)
    }
}

impl VoiceList {
    fn load(game: &Game, voices: &Voices) -> Result<Option<Self>> {
        let Some(list) = &voices.voice_list else {
            return Ok(None);
        };
        let path = join(&[&game.data_folder, list]);
        let saved = folder::read(&path)?.unwrap_or_default();
        let folders = String::from_utf8_lossy(&saved)
            .lines()
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect();
        Ok(Some(Self { path, folders }))
    }

    fn without(&self, folder: &str) -> Self {
        let mut list = self.clone();
        list.folders.retain(|listed| listed != folder);
        list
    }

    fn text_file(self) -> TextFile {
        TextFile {
            text: self.folders.join("\n"),
            path: self.path,
        }
    }
}

fn markers() -> Result<Vec<Marker>> {
    let mut markers = Vec::new();
    let names = folder::list("")?
        .into_iter()
        .flatten()
        .filter(|entry| !entry.dir)
        .map(|entry| entry.name)
        .filter(|name| name.starts_with("Audio_") && name.ends_with("_pkg_version"));
    for name in names {
        let Some(raw) = folder::read(&name)? else {
            continue;
        };
        let files = String::from_utf8_lossy(&raw)
            .lines()
            .filter_map(|line| serde_json::from_str::<PkgLine>(line).ok())
            .map(|line| line.remote_name)
            .collect();
        markers.push(Marker { name, files });
    }
    Ok(markers)
}

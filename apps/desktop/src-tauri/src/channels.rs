//! Channels (TF-00203): what a video is made for. Every video belongs to one, and the ideas, the
//! script and its checks are asked for in the words of that channel.
//!
//! **Owns:** `channels.json` in the engine folder (next to the videos, so both move together) and
//! `channel.json` in a video's folder, which names its channel and its library in it (TF-00205).
//! **Never:** moves or changes a video: one without a `channel.json` (made before there were
//! channels) belongs to the first channel. The looks and voices are other settings.
//! A library holds videos, or only pictures or GIFs (TF-00206, `pictures.rs`), and keeps its kind.
//! **Invariants:** a `channels.json` that cannot be read is an error, never "no channels yet", and
//! is only replaced when the user repairs it, with the damaged file kept; a
//! channel with videos, and the last one, cannot be deleted; what the models read of a channel is
//! in English (`english.rs`), kept beside the user's words.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use takeforge_packs::pack::Channel as Brief;
use tauri::{AppHandle, State};

use crate::{commands, english, jobs, pictures, AppState};

const FILE: &str = "channels.json";
/// The channels before the last change: what a repair brings back.
const PREVIOUS: &str = "channels.prev.json";
/// In a video's folder: `{ "id": ..., "library": ... }`.
const OF_JOB: &str = "channel.json";
const NAME_MAX: usize = 60;
const TEXT_MAX: usize = 500;

/// What a library holds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Video,
    Picture,
    Gif,
}

impl Kind {
    #[allow(clippy::trivially_copy_pass_by_ref)] // the shape serde asks for
    fn is_video(&self) -> bool {
        *self == Self::Video
    }
}

/// A library of a channel besides its first, which has no entry and holds every video that names no
/// library, or one that is gone. So taking a library away never loses a video. One of pictures or
/// GIFs is only taken away when it is empty.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Library {
    /// Empty for a new one.
    #[serde(default)]
    id: String,
    name: String,
    #[serde(default, skip_serializing_if = "Kind::is_video")]
    kind: Kind,
}

/// One channel, in the user's words.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Channel {
    /// Empty for a new one.
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub purpose: String,
    pub audience: String,
    pub style: String,
    /// Language id of the pack a new video gets.
    pub language: String,
    #[serde(default)]
    libraries: Vec<Library>,
    /// Purpose, audience and style in English, once translated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    english: Option<[String; 3]>,
}

impl Channel {
    /// What a model is told; the user's own words while there is no English.
    fn brief(&self) -> Brief {
        let [purpose, audience, style] = self.english.clone().unwrap_or_else(|| self.texts());
        Brief {
            name: self.name.clone(),
            purpose,
            audience,
            style,
        }
    }

    fn texts(&self) -> [String; 3] {
        [
            self.purpose.clone(),
            self.audience.clone(),
            self.style.clone(),
        ]
    }

    /// The texts trimmed and checked.
    fn checked(mut self) -> Result<Self, String> {
        for text in [
            &mut self.name,
            &mut self.purpose,
            &mut self.audience,
            &mut self.style,
        ] {
            *text = text.trim().to_owned();
        }
        if self.name.is_empty() || self.purpose.is_empty() {
            return Err("Give the channel a name and say what it is for.".into());
        }
        for library in &mut self.libraries {
            library.name = library.name.trim().to_owned();
            if library.name.is_empty() || library.name.chars().count() > NAME_MAX {
                return Err(format!(
                    "Give the library a name of up to {NAME_MAX} characters."
                ));
            }
        }
        if self.name.chars().count() > NAME_MAX
            || self.texts().iter().any(|t| t.chars().count() > TEXT_MAX)
        {
            return Err(format!(
                "Keep the name under {NAME_MAX} characters and each text under {TEXT_MAX}."
            ));
        }
        Ok(self)
    }
}

/// The channels in `root`, the first one first.
pub(crate) fn load(root: &Path) -> Result<Vec<Channel>, String> {
    match std::fs::read(root.join(FILE)) {
        Ok(text) => serde_json::from_slice(&text)
            .map_err(|e| format!("Your channels cannot be read, their file is damaged: {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("Your channels cannot be read: {e}")),
    }
}

fn read(file: &Path) -> Option<Vec<Channel>> {
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

fn save(root: &Path, channels: &[Channel]) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("Could not save the channel: {e}");
    // Only a good file is worth keeping. Best effort: the change itself matters more.
    if read(&root.join(FILE)).is_some() {
        let _ = std::fs::copy(root.join(FILE), root.join(PREVIOUS));
    }
    let text = serde_json::to_string_pretty(channels).map_err(|e| failed(e.into()))?;
    let tmp = root.join(format!("{FILE}.tmp"));
    std::fs::write(&tmp, text)
        .and_then(|()| std::fs::rename(&tmp, root.join(FILE)))
        .map_err(failed)
}

fn written(job: &Path, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(job.join(OF_JOB)).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    Some(value[key].as_str()?.to_owned())
}

/// The channel id written in the folder of a video, if any.
pub(crate) fn written_id(job: &Path) -> Option<String> {
    written(job, "id")
}

/// The id of the library a video is in; `None` = the first of its channel.
pub(crate) fn library_of(job: &Path) -> Option<String> {
    written(job, "library")
}

/// Note which channel the new video in `job` is for.
pub(crate) fn join(job: &Path, id: &str) -> Result<(), String> {
    std::fs::write(job.join(OF_JOB), json!({ "id": id }).to_string())
        .map_err(|e| format!("Could not save the choice: {e}"))
}

/// The channel with this id, else the first (a video from before the channels).
pub(crate) fn pick<'a>(channels: &'a [Channel], id: Option<&str>) -> Option<&'a Channel> {
    id.and_then(|id| channels.iter().find(|c| c.id == id))
        .or(channels.first())
}

/// What the library with this id in a channel holds; `None` when the channel has no such library.
pub(crate) fn library_kind(root: &Path, channel: &str, library: &str) -> Option<Kind> {
    let channels = load(root).ok()?;
    let channel = channels.iter().find(|c| c.id == channel)?;
    let library = channel.libraries.iter().find(|l| l.id == library)?;
    Some(library.kind)
}

/// Refuse a change that would leave pictures without a library: one that has some must stay, as
/// what it is.
fn keeps_pictures(root: &Path, before: &Channel, after: &Channel) -> Result<(), String> {
    for old in before.libraries.iter().filter(|l| !l.kind.is_video()) {
        let stays = after
            .libraries
            .iter()
            .any(|l| l.id == old.id && l.kind == old.kind);
        if !stays && pictures::any(root, &before.id, Some(&old.id))? {
            return Err(format!(
                "The library “{}” is not empty. Delete what is in it first.",
                old.name
            ));
        }
    }
    Ok(())
}

/// The engine folder of a video's folder (`<root>/output/<video>`).
fn root_of(job: &Path) -> Option<&Path> {
    job.parent()?.parent()
}

/// What a model is told about the channel of the video in `job`; `None` while there are none.
pub(crate) fn brief_of(job: &Path) -> Option<Brief> {
    let channels = load(root_of(job)?).ok()?;
    pick(&channels, written_id(job).as_deref()).map(Channel::brief)
}

/// The brief of a channel in the lines a model reads.
pub(crate) fn lines(brief: &Brief) -> String {
    format!(
        "- Name: {}\n- Purpose: {}\n- Audience: {}\n- Style: {}",
        brief.name, brief.purpose, brief.audience, brief.style
    )
}

/// The English of what the user wrote about a channel.
async fn in_english(app: &AppHandle, channel: &Channel) -> Result<[String; 3], String> {
    let count = english::For {
        run: "call:channel".into(),
        job: None,
    };
    let (purpose, audience, style) = tokio::try_join!(
        english::to_english(app, &channel.purpose, &count),
        english::to_english(app, &channel.audience, &count),
        english::to_english(app, &channel.style, &count),
    )?;
    Ok([purpose, audience, style])
}

/// The brief of a channel in English: translated now, and kept, when that was not possible while
/// it was saved.
pub(crate) async fn brief(app: &AppHandle, root: &Path, id: Option<&str>) -> Result<Brief, String> {
    let channels = load(root)?;
    let mut channel = pick(&channels, id)
        .cloned()
        .ok_or("Describe your channel first.")?;
    if channel.english.is_none() {
        let texts = channel.texts();
        channel.english = Some(in_english(app, &channel).await?);
        // Read again: it may have been edited meanwhile. Best effort: else it is asked again.
        if let Ok(mut now) = load(root) {
            if let Some(c) = now.iter_mut().find(|c| c.id == channel.id) {
                if c.texts() == texts {
                    c.english.clone_from(&channel.english);
                    let _ = save(root, &now);
                }
            }
        }
    }
    Ok(channel.brief())
}

/// [`brief`] of the channel of the video in `job`.
pub(crate) async fn brief_for(app: &AppHandle, job: &Path) -> Result<Brief, String> {
    let root = root_of(job).ok_or("That is not a video folder.")?;
    brief(app, root, written_id(job).as_deref()).await
}

/// Every channel, the first one first; empty before the first is described.
#[tauri::command]
pub async fn channels(state: State<'_, AppState>) -> Result<Vec<Channel>, String> {
    load(&commands::pipeline_root(&state).await?)
}

/// Bring a damaged `channels.json` back from the copy before the last change; without a good one
/// the channels are described again. The damaged file is kept and no video is touched.
#[tauri::command]
pub async fn channels_repair(state: State<'_, AppState>) -> Result<(), String> {
    repair(&commands::pipeline_root(&state).await?)
}

fn repair(root: &Path) -> Result<(), String> {
    if load(root).is_ok() {
        return Err("Your channels are not damaged. Press Refresh.".into());
    }
    let failed = |e: std::io::Error| format!("Could not repair the channels: {e}");
    // A file that cannot be opened may be fine: this fails for it, and it stays.
    std::fs::copy(root.join(FILE), jobs::free_copy(root, "channels")?).map_err(failed)?;
    match read(&root.join(PREVIOUS)).filter(|c| !c.is_empty()) {
        Some(before) => save(root, &before),
        None => std::fs::remove_file(root.join(FILE)).map_err(failed),
    }
}

/// Add a channel (no id) or change one. Returns it as saved.
#[tauri::command]
pub async fn channel_save(
    app: AppHandle,
    state: State<'_, AppState>,
    channel: Channel,
) -> Result<Channel, String> {
    let root = commands::pipeline_root(&state).await?;
    let mut channel = channel.checked()?;
    let now = chrono::Local::now().timestamp_millis();
    for (i, library) in channel.libraries.iter_mut().enumerate() {
        if library.id.is_empty() {
            library.id = format!("l{now}-{i}");
        }
    }
    let before = load(&root)?.into_iter().find(|c| c.id == channel.id);
    if let Some(before) = &before {
        keeps_pictures(&root, before, &channel)?;
    }
    channel.english = match before.filter(|b| b.texts() == channel.texts()) {
        Some(same) => same.english,
        // Without a model now the first use translates it (`brief`).
        None => in_english(&app, &channel).await.ok(),
    };
    let mut all = load(&root)?;
    if channel.id.is_empty() {
        channel.id = format!("c{now}");
        all.push(channel.clone());
    } else {
        let slot = all.iter_mut().find(|c| c.id == channel.id);
        *slot.ok_or("This channel does not exist any more.")? = channel.clone();
    }
    save(&root, &all)?;
    Ok(channel)
}

/// Put a video into another library of its channel; `None` = the first one.
#[tauri::command]
pub async fn job_library(
    state: State<'_, AppState>,
    job: PathBuf,
    library: Option<String>,
) -> Result<(), String> {
    let root = commands::pipeline_root(&state).await?;
    let job = jobs::job_dir(&root, &job)?;
    move_to(&root, &job, library.as_deref())
}

fn move_to(root: &Path, job: &Path, library: Option<&str>) -> Result<(), String> {
    let channels = load(root)?;
    let channel =
        pick(&channels, written_id(job).as_deref()).ok_or("Describe your channel first.")?;
    let holds = |id: &str| {
        channel
            .libraries
            .iter()
            .find(|l| l.id == id)
            .map(|l| l.kind)
    };
    match library.map(holds) {
        None | Some(Some(Kind::Video)) => {}
        Some(Some(_)) => return Err("This library is not for videos.".into()),
        Some(None) => return Err("This library does not exist any more.".into()),
    }
    let text = json!({ "id": channel.id, "library": library }).to_string();
    std::fs::write(job.join(OF_JOB), text).map_err(|e| format!("Could not save the choice: {e}"))
}

/// Take a channel without videos away.
#[tauri::command]
pub async fn channel_delete(state: State<'_, AppState>, id: String) -> Result<(), String> {
    delete(&commands::pipeline_root(&state).await?, &id)
}

fn delete(root: &Path, id: &str) -> Result<(), String> {
    let mut all = load(root)?;
    if all.len() < 2 {
        return Err("Takeforge needs at least one channel.".into());
    }
    let videos: Vec<PathBuf> = std::fs::read_dir(root.join("output"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|job| jobs::is_video_folder(job))
        .collect();
    let used = |job: &PathBuf| pick(&all, written_id(job).as_deref()).is_some_and(|c| c.id == id);
    if videos.iter().any(used) {
        return Err("This channel has videos. Delete them first.".into());
    }
    if pictures::any(root, id, None)? {
        return Err("This channel has pictures. Delete them first.".into());
    }
    all.retain(|c| c.id != id);
    save(root, &all)
}

#[cfg(test)]
mod tests {
    use super::{
        brief_of, delete, join, keeps_pictures, library_of, load, move_to, repair, save, Channel,
        Kind, Library, FILE,
    };

    fn channel(id: &str, purpose: &str) -> Channel {
        Channel {
            id: id.into(),
            name: id.to_uppercase(),
            purpose: purpose.into(),
            audience: String::new(),
            style: String::new(),
            language: "en".into(),
            libraries: vec![],
            english: None,
        }
    }

    #[test]
    fn old_videos_belong_to_the_first_channel_and_a_used_channel_stays() {
        let root = std::env::temp_dir().join(format!("takeforge-channels-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let video = |name: &str| {
            let job = root.join("output").join(name);
            std::fs::create_dir_all(&job).expect("dir");
            std::fs::write(job.join("scenario.json"), "{}").expect("file");
            job
        };
        let (old, new) = (video("old"), video("new"));
        assert_eq!(load(&root), Ok(vec![]));
        assert!(brief_of(&old).is_none());

        let mut science = channel("b", "bilim");
        science.libraries = vec![Library {
            id: "l1".into(),
            name: "Physics".into(),
            kind: Kind::Video,
        }];
        science.english = Some(["science".into(), String::new(), String::new()]);
        save(
            &root,
            &[channel("a", "cooking"), science, channel("c", "art")],
        )
        .expect("save");
        join(&new, "b").expect("join");
        assert_eq!(brief_of(&old).expect("brief").purpose, "cooking");
        assert_eq!(brief_of(&new).expect("brief").purpose, "science");

        assert_eq!(library_of(&new), None);
        assert!(move_to(&root, &new, Some("l1")).is_ok());
        assert_eq!(library_of(&new).as_deref(), Some("l1"));
        assert_eq!(brief_of(&new).expect("brief").purpose, "science");
        assert!(
            move_to(&root, &old, Some("l1")).is_err(),
            "another channel's"
        );
        assert!(move_to(&root, &new, None).is_ok());
        assert_eq!(library_of(&new), None);

        assert!(delete(&root, "a").is_err(), "it has the old video");
        assert!(delete(&root, "b").is_err());
        assert!(delete(&root, "c").is_ok());
        std::fs::remove_dir_all(&new).expect("remove");
        assert!(delete(&root, "b").is_ok());
        assert!(delete(&root, "a").is_err(), "the last one");

        assert!(repair(&root).is_err(), "nothing is damaged");
        for damage in [&b"[{"[..], &b"[\xff]"[..]] {
            std::fs::write(root.join(FILE), damage).expect("damage");
            assert!(load(&root).is_err(), "the user is told");
            assert!(repair(&root).is_ok());
            // The copy before the last change, which took "b" away.
            let ids: Vec<String> = load(&root)
                .expect("good")
                .into_iter()
                .map(|c| c.id)
                .collect();
            assert_eq!(ids, ["a", "b"]);
        }
        let kept = std::fs::read(root.join("channels.damaged.json")).expect("kept");
        assert_eq!(kept, b"[{");
        assert!(root.join("channels.damaged-2.json").is_file());
        std::fs::write(root.join(FILE), "[{").expect("damage");
        std::fs::remove_file(root.join(super::PREVIOUS)).expect("remove");
        assert!(repair(&root).is_ok());
        assert_eq!(load(&root), Ok(vec![]));
        assert!(old.is_dir());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_library_of_pictures_takes_no_video_and_stays_while_it_has_some() {
        let root = std::env::temp_dir().join(format!("takeforge-kinds-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let video = root.join("output").join("one");
        std::fs::create_dir_all(&video).expect("dir");
        std::fs::write(video.join("scenario.json"), "{}").expect("file");
        let mut before = channel("a", "cooking");
        before.libraries = serde_json::from_str(
            r#"[{"id":"v","name":"Old"},{"id":"g","name":"Loops","kind":"gif"}]"#,
        )
        .expect("a file from before the kinds, and one with them");
        assert_eq!(before.libraries[0].kind, Kind::Video);
        save(&root, &[before.clone(), channel("b", "art")]).expect("save");
        assert!(move_to(&root, &video, Some("v")).is_ok());
        assert!(move_to(&root, &video, Some("g")).is_err());

        let mut without = before.clone();
        without.libraries.pop();
        assert!(keeps_pictures(&root, &before, &without).is_ok(), "empty");
        let picture = root.join("pictures").join("p");
        std::fs::create_dir_all(&picture).expect("dir");
        let about =
            r#"{"idea":"x","kind":"gif","shape":"square","seconds":3,"channel":"a","library":"g"}"#;
        std::fs::write(picture.join("picture.json"), about).expect("file");
        assert!(keeps_pictures(&root, &before, &before).is_ok());
        assert!(keeps_pictures(&root, &before, &without).is_err());
        let mut other = before.clone();
        other.libraries[1].kind = Kind::Picture;
        assert!(keeps_pictures(&root, &before, &other).is_err());
        std::fs::remove_dir_all(&video).expect("remove");
        assert!(delete(&root, "a").is_err(), "it has a GIF");
        assert!(delete(&root, "b").is_ok());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_channel_needs_a_name_and_a_purpose() {
        let ok = channel("", "  cooking ").checked();
        assert!(ok.is_err(), "no name");
        let mut named = channel("", "  cooking ");
        named.name = " Kitchen ".into();
        assert_eq!(named.checked().expect("valid").purpose, "cooking");
        assert!(channel("a", &"x".repeat(501)).checked().is_err());
    }
}

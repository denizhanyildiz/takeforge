//! Pictures and GIFs (TF-00206, ADR-0018): what the libraries of a channel that are not for videos
//! hold. Each has its own short way: the idea, the drawing, the finished file.
//!
//! **Owns:** `<engine folder>/pictures/<stamp>_<slug>/`: `picture.json` (the idea and where it
//! belongs) and one numbered version per drawing (`v001.svg` as the model drew it, `v001.png` or
//! `v001.gif` as the window painted it). The drawing itself is asked for like a scene's
//! (`claude_scene::ask`), from the user's own CLI.
//! **Never:** runs what the model wrote; replaces a version: another try is a new one.
//! **Invariants:** a picture is only read, written or deleted when its folder is directly inside
//! `pictures/`; its kind is its library's.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::{ipc, AppHandle, State};

use crate::channels::{self, Kind};
use crate::{claude_scene, commands, english, jobs, looks, AppState};

/// Beside the videos' `output/` in the engine folder.
pub(crate) const FOLDER: &str = "pictures";
const ABOUT: &str = "picture.json";
/// The model's last drawing, until the window has painted it.
const DRAWN: &str = "drawn.svg";
const PNG_START: &[u8] = b"\x89PNG\r\n\x1a\n";

/// Width to height.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    Square,
    Portrait,
    Tall,
    Wide,
}

impl Shape {
    /// The size it is drawn in; `src/lib/pictures.ts` paints the same.
    fn size(self) -> (u32, u32) {
        match self {
            Self::Square => (1080, 1080),
            Self::Portrait => (1080, 1350),
            Self::Tall => (1080, 1920),
            Self::Wide => (1920, 1080),
        }
    }
}

/// `picture.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct About {
    /// In the user's words.
    idea: String,
    kind: Kind,
    shape: Shape,
    /// How long a GIF runs before it starts again.
    seconds: u32,
    channel: String,
    library: String,
    /// The version the user wants; `None` = the newest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    chosen: Option<String>,
}

/// A picture as the screens show it.
#[derive(Debug, Serialize)]
pub struct Picture {
    /// The folder's name.
    id: String,
    path: PathBuf,
    #[serde(flatten)]
    about: About,
    /// The painted files, oldest first.
    versions: Vec<PathBuf>,
}

/// What the Idea step sends.
#[derive(Deserialize)]
pub struct Idea {
    /// The picture to change; `None` = a new one.
    path: Option<PathBuf>,
    idea: String,
    shape: Shape,
    seconds: u32,
    channel: String,
    library: String,
}

fn about(dir: &Path) -> Result<About, String> {
    let text =
        std::fs::read(dir.join(ABOUT)).map_err(|e| format!("This picture cannot be read: {e}"))?;
    serde_json::from_slice(&text).map_err(|e| format!("This picture cannot be read: {e}"))
}

fn save(dir: &Path, about: &About) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("The picture could not be saved: {e}");
    let text = serde_json::to_string_pretty(about).map_err(|e| failed(e.into()))?;
    let tmp = dir.join("picture.json.tmp");
    std::fs::write(&tmp, text)
        .and_then(|()| std::fs::rename(&tmp, dir.join(ABOUT)))
        .map_err(failed)
}

/// The painted versions in a picture's folder, oldest first.
fn versions(dir: &Path, kind: Kind) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| number(p).is_some() && p.extension().is_some_and(|e| e == ending(kind)))
        .collect();
    found.sort_by_key(|p| number(p));
    found
}

fn ending(kind: Kind) -> &'static str {
    if kind == Kind::Gif {
        "gif"
    } else {
        "png"
    }
}

/// The number in `v001.png`.
fn number(file: &Path) -> Option<u32> {
    file.file_stem()?.to_str()?.strip_prefix('v')?.parse().ok()
}

fn read(dir: PathBuf) -> Result<Picture, String> {
    let about = about(&dir)?;
    Ok(Picture {
        id: crate::usage::job_name(&dir),
        versions: versions(&dir, about.kind),
        path: dir,
        about,
    })
}

/// Every picture in `root`, newest first. One that cannot be read is left out, not touched.
fn list(root: &Path) -> Vec<Picture> {
    let mut all: Vec<Picture> = std::fs::read_dir(root.join(FOLDER))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| read(e.path()).ok())
        .collect();
    all.sort_by(|a, b| b.id.cmp(&a.id));
    all
}

/// Whether a channel, or one library of it, has pictures or GIFs; an error while one cannot be
/// read, because it could be one of them.
pub(crate) fn any(root: &Path, channel: &str, library: Option<&str>) -> Result<bool, String> {
    for entry in std::fs::read_dir(root.join(FOLDER))
        .into_iter()
        .flatten()
        .flatten()
    {
        let dir = entry.path();
        if !dir.join(ABOUT).is_file() {
            continue;
        }
        let about = about(&dir).map_err(|_| {
            format!(
                "A picture cannot be read, so nothing was deleted. Move its folder “{}” out of the pictures folder first.",
                crate::usage::job_name(&dir)
            )
        })?;
        if about.channel == channel && library.map_or(true, |library| about.library == library) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `dir` as a real folder directly inside `pictures/` that holds a picture, written as [`list`]
/// does: the screens know a picture by its path, and a resolved one starts with `\\?\` on Windows.
fn picture_dir(root: &Path, dir: &Path) -> Result<PathBuf, String> {
    let gone = || "That picture was not found.".to_string();
    let linked = std::fs::symlink_metadata(dir).map_err(|_| gone())?;
    let folder = root.join(FOLDER).canonicalize().map_err(|_| gone())?;
    let dir = dir.canonicalize().map_err(|_| gone())?;
    let good = !linked.is_symlink() && dir.parent() == Some(folder.as_path());
    let name = dir
        .file_name()
        .filter(|_| good && dir.join(ABOUT).is_file());
    name.map(|name| root.join(FOLDER).join(name))
        .ok_or_else(gone)
}

/// Make the folder of a new picture, or change the idea of one. `stamp` is `YYYYMMDD-HHMMSS`, so
/// its name is never a video's, which the token ledger knows by name too.
fn put(root: &Path, wish: Idea, stamp: &str) -> Result<Picture, String> {
    let idea = wish.idea.trim().to_owned();
    if idea.is_empty() || idea.chars().count() > claude_scene::TEXT_MAX {
        return Err(format!(
            "Say what the picture should show, in up to {} characters.",
            claude_scene::TEXT_MAX
        ));
    }
    if !(1..=6).contains(&wish.seconds) {
        return Err("A GIF can be 1 to 6 seconds long.".into());
    }
    if let Some(dir) = wish.path {
        let dir = picture_dir(root, &dir)?;
        let now = About {
            idea,
            shape: wish.shape,
            seconds: wish.seconds,
            ..about(&dir)?
        };
        save(&dir, &now)?;
        return read(dir);
    }
    let kind = channels::library_kind(root, &wish.channel, &wish.library)
        .filter(|kind| *kind != Kind::Video)
        .ok_or("This library is not for pictures.")?;
    let failed = |e: std::io::Error| format!("Could not create the picture's folder: {e}");
    let base = root
        .join(FOLDER)
        .join(format!("{stamp}_{}", jobs::slug(&idea)));
    std::fs::create_dir_all(root.join(FOLDER)).map_err(failed)?;
    std::fs::create_dir(&base).map_err(failed)?;
    let about = About {
        idea,
        kind,
        shape: wish.shape,
        seconds: wish.seconds,
        channel: wish.channel,
        library: wish.library,
        chosen: None,
    };
    save(&base, &about)?;
    read(base)
}

/// The request as the message the model reads. `idea` and `change` are in English; `brief` is what
/// it is told about the channel, `before` the drawing to go on from.
fn request_text(
    about: &About,
    idea: &str,
    brief: &str,
    language: &str,
    before: Option<&str>,
    change: &str,
) -> String {
    let (w, h) = about.shape.size();
    let kind = if about.kind == Kind::Gif {
        format!("gif, {} seconds long, then it starts again", about.seconds)
    } else {
        "picture".into()
    };
    let mut out = format!(
        "Kind: {kind}\nCanvas: {w} x {h}\nThe channel it is for:\n{brief}\n\
         Language of any words in it: {language}\nWhat it should show: {idea}\n"
    );
    match (before, change.is_empty()) {
        (Some(old), true) => {
            out += &format!("\nYou drew it like this before. The user wants another one: use a clearly different picture for the same idea.\n{old}\n");
        }
        (Some(old), false) => {
            out += &format!(
                "\nThis is your drawing so far. Keep it and change this: {change}\n{old}\n"
            );
        }
        (None, false) => out += &format!("The user also asks: {change}\n"),
        (None, true) => {}
    }
    out
}

/// The drawing in a reply. The window checks it again before it paints it (`drawScene.ts`).
fn svg_in(reply: &str) -> Option<&str> {
    let from = &reply[reply.find("<svg")?..];
    let to = from.rfind("</svg>")? + "</svg>".len();
    Some(&from[..to])
}

/// Keep a painted version: `write` makes the file. Returns the picture with it chosen.
fn keep(dir: PathBuf, made: &Path) -> Result<Picture, String> {
    let mut about = about(&dir)?;
    let next = versions(&dir, about.kind)
        .last()
        .and_then(|p| number(p))
        .unwrap_or(0)
        + 1;
    let name = format!("v{next:03}.{}", ending(about.kind));
    std::fs::rename(made, dir.join(&name))
        .map_err(|e| format!("The picture could not be saved: {e}"))?;
    // Best effort: without its drawing a version can be seen and saved, only not changed.
    let _ = std::fs::rename(dir.join(DRAWN), dir.join(format!("v{next:03}.svg")));
    about.chosen = Some(name);
    save(&dir, &about)?;
    read(dir)
}

/// The chosen version's file.
fn finished(picture: &Picture) -> Option<&PathBuf> {
    let chosen = picture.about.chosen.as_deref();
    let is_it = |p: &&PathBuf| p.file_name().and_then(|n| n.to_str()) == chosen;
    picture
        .versions
        .iter()
        .find(is_it)
        .or(picture.versions.last())
}

/// Every picture and GIF, newest first.
#[tauri::command]
pub async fn pictures(state: State<'_, AppState>) -> Result<Vec<Picture>, String> {
    let root = commands::pipeline_root(&state).await?;
    tauri::async_runtime::spawn_blocking(move || list(&root))
        .await
        .map_err(|e| e.to_string())
}

/// Start a picture, or change the idea of one that exists.
#[tauri::command]
pub async fn picture_idea(state: State<'_, AppState>, wish: Idea) -> Result<Picture, String> {
    let root = commands::pipeline_root(&state).await?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    put(&root, wish, &stamp)
}

/// Ask the user's CLI for the drawing, a new one or one that goes on from the chosen version.
/// Returns it for the window to check and paint.
#[tauri::command]
pub async fn picture_draw(
    app: AppHandle,
    state: State<'_, AppState>,
    path: PathBuf,
    cli: String,
    model: String,
    change: String,
) -> Result<String, String> {
    let route = claude_scene::route_of(&cli)?;
    let root = commands::pipeline_root(&state).await?;
    let dir = picture_dir(&root, &path)?;
    let picture = read(dir.clone())?;
    let about = &picture.about;
    if change.chars().count() > claude_scene::TEXT_MAX {
        return Err(format!(
            "Say what should change in up to {} characters.",
            claude_scene::TEXT_MAX
        ));
    }
    if about.kind == Kind::Gif {
        // Before the drawing is asked for: it uses the user's plan.
        commands::call_worker(&app, &state, "shorts.gif_ready", json!({})).await?;
    }
    let count = english::For::job(&dir);
    let idea = english::to_english(&app, &about.idea, &count).await?;
    let change = english::to_english(&app, &change, &count).await?;
    let brief = channels::lines(&channels::brief(&app, &root, Some(&about.channel)).await?);
    let language = language_of(&root, &about.channel).await?;
    let before = finished(&picture)
        .and_then(|p| std::fs::read_to_string(p.with_extension("svg")).ok())
        .filter(|svg| svg.len() <= claude_scene::DRAWING_MAX);
    let user = request_text(about, &idea, &brief, &language, before.as_deref(), &change);
    let reply = claude_scene::ask(&app, &dir, route, model, "rules/picture.md", user).await?;
    let drawing =
        svg_in(&reply).ok_or("The reply was not a drawing that can be shown. Try again.")?;
    std::fs::write(dir.join(DRAWN), drawing)
        .map_err(|e| format!("The drawing could not be saved: {e}"))?;
    Ok(drawing.to_owned())
}

/// The English name of the language a channel's videos are in.
async fn language_of(root: &Path, channel: &str) -> Result<String, String> {
    let channels = channels::load(root)?;
    let id = channels::pick(&channels, Some(channel)).map(|c| c.language.clone());
    let pack = tauri::async_runtime::spawn_blocking(looks::load_pack)
        .await
        .map_err(|e| e.to_string())??;
    let known = pack.languages.iter().find(|l| Some(&l.id) == id.as_ref());
    Ok(known.map_or("English", |l| l.name.as_str()).to_owned())
}

/// Keep what the window painted (the request's body): a PNG, or the frames of a GIF, JPEGs one
/// after another. The picture's folder (percent-encoded) and the frame rate travel as headers.
#[tauri::command]
pub async fn picture_keep(
    app: AppHandle,
    state: State<'_, AppState>,
    request: ipc::Request<'_>,
) -> Result<Picture, String> {
    let ipc::InvokeBody::Raw(painted) = request.body() else {
        return Err("The painted picture did not arrive. Try again.".into());
    };
    let root = commands::pipeline_root(&state).await?;
    let dir = picture_dir(&root, Path::new(&claude_scene::job_of(&request)))?;
    let made = if about(&dir)?.kind == Kind::Gif {
        let fps: u32 = claude_scene::header(&request, "fps").parse().unwrap_or(0);
        let file = claude_scene::frames_file();
        let made = async {
            tokio::fs::write(&file, painted)
                .await
                .map_err(|e| format!("The painted frames could not be saved: {e}"))?;
            let params = json!({ "picture": dir, "frames": file, "fps": fps });
            commands::call_worker(&app, &state, "shorts.picture_gif", params).await
        }
        .await;
        let _ = tokio::fs::remove_file(&file).await;
        made?;
        dir.join("new.gif")
    } else {
        if !painted.starts_with(PNG_START) {
            return Err("The painted picture did not arrive. Try again.".into());
        }
        let file = dir.join("new.png");
        tokio::fs::write(&file, painted)
            .await
            .map_err(|e| format!("The picture could not be saved: {e}"))?;
        file
    };
    keep(dir, &made)
}

/// Choose the version that is shown, saved and changed.
#[tauri::command]
pub async fn picture_choose(
    state: State<'_, AppState>,
    path: PathBuf,
    version: String,
) -> Result<Picture, String> {
    let dir = picture_dir(&commands::pipeline_root(&state).await?, &path)?;
    choose(dir, version)
}

fn choose(dir: PathBuf, version: String) -> Result<Picture, String> {
    let mut about = about(&dir)?;
    let known = versions(&dir, about.kind);
    if !known
        .iter()
        .any(|p| p.file_name().is_some_and(|n| n == version.as_str()))
    {
        return Err("That version was not found.".into());
    }
    about.chosen = Some(version);
    save(&dir, &about)?;
    read(dir)
}

/// The picture of `path` and its chosen file.
async fn finished_file(state: &AppState, path: &Path) -> Result<PathBuf, String> {
    let picture = read(picture_dir(&commands::pipeline_root(state).await?, path)?)?;
    let file = finished(&picture).cloned();
    file.ok_or_else(|| "This picture is not drawn yet.".into())
}

/// Show the finished file in Finder / Explorer.
#[tauri::command]
pub async fn picture_reveal(state: State<'_, AppState>, path: PathBuf) -> Result<(), String> {
    let file = finished_file(&state, &path).await?;
    commands::reveal(&file).map_err(|e| format!("Could not open the file manager: {e}"))
}

/// Copy the finished file to the place the user chose in the save dialog.
#[tauri::command]
pub async fn picture_copy(
    state: State<'_, AppState>,
    path: PathBuf,
    target: PathBuf,
) -> Result<(), String> {
    let file = finished_file(&state, &path).await?;
    let folder = file.ancestors().nth(2).unwrap_or(&file).to_path_buf();
    tokio::task::spawn_blocking(move || jobs::copy_out(&file, &folder, &target))
        .await
        .map_err(|e| e.to_string())?
}

/// Move a picture with all its versions to the Trash.
#[tauri::command]
pub async fn picture_delete(state: State<'_, AppState>, path: PathBuf) -> Result<(), String> {
    let dir = picture_dir(&commands::pipeline_root(&state).await?, &path)?;
    tokio::task::spawn_blocking(move || commands::move_to_trash(&dir))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("Could not move the picture to the Trash: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("takeforge-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("dir");
        let channels = r#"[{"id":"a","name":"A","purpose":"p","audience":"","style":"","language":"en",
            "libraries":[{"id":"v","name":"Old"},{"id":"g","name":"Loops","kind":"gif"},
            {"id":"p","name":"Cards","kind":"picture"}]}]"#;
        std::fs::write(root.join("channels.json"), channels).expect("file");
        root
    }

    fn idea(library: &str, path: Option<PathBuf>) -> Idea {
        Idea {
            path,
            idea: " A cat on a roof ".into(),
            shape: Shape::Square,
            seconds: 3,
            channel: "a".into(),
            library: library.into(),
        }
    }

    #[test]
    fn a_picture_is_made_changed_and_keeps_every_version() {
        let root = root("pictures");
        assert!(put(&root, idea("v", None), "20261231-020000").is_err());
        assert!(put(&root, idea("gone", None), "20261231-020000").is_err());
        let made = put(&root, idea("p", None), "20261231-020000").expect("made");
        assert_eq!(made.id, "20261231-020000_a-cat-on-a-roof");
        assert_eq!(made.about.kind, Kind::Picture);
        assert!(finished(&made).is_none());
        assert!(
            any(&root, "a", Some("p")) == Ok(true)
                && any(&root, "a", Some("g")) == Ok(false)
                && any(&root, "b", None) == Ok(false)
        );

        for n in 1..=2 {
            std::fs::write(made.path.join(DRAWN), format!("<svg>{n}</svg>")).expect("file");
            let new = made.path.join("new.png");
            std::fs::write(&new, "png").expect("file");
            let kept = keep(made.path.clone(), &new).expect("kept");
            assert_eq!(kept.versions.len(), n);
            assert!(finished(&kept).is_some_and(|f| f.ends_with(format!("v00{n}.png"))));
        }
        assert!(made.path.join("v001.svg").is_file() && !made.path.join(DRAWN).exists());
        assert!(choose(made.path.clone(), "v009.png".into()).is_err());
        let back = choose(made.path.clone(), "v001.png".into()).expect("chosen");
        assert!(finished(&back).is_some_and(|f| f.ends_with("v001.png")));

        let changed = Idea {
            idea: "A dog".into(),
            library: "g".into(),
            ..idea("p", Some(made.path.clone()))
        };
        let changed = put(&root, changed, "").expect("changed");
        assert_eq!(
            (changed.about.idea.as_str(), changed.about.library.as_str()),
            ("A dog", "p")
        );
        // The same path everywhere, also when the engine folder is reached through a link.
        let listed: Vec<PathBuf> = list(&root).into_iter().map(|p| p.path).collect();
        assert_eq!(listed, std::slice::from_ref(&made.path));
        assert_eq!((&changed.path, &back.path), (&made.path, &made.path));

        std::fs::write(made.path.join(ABOUT), "{").expect("damage");
        assert!(any(&root, "a", Some("p")).is_err(), "it could be in there");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn only_folders_of_pictures_are_touched() {
        let root = root("picture-dirs");
        let made = put(&root, idea("g", None), "20261231-020000").expect("made");
        assert!(picture_dir(&root, &made.path).is_ok());
        assert!(picture_dir(&root, &root).is_err());
        assert!(picture_dir(&root, &root.join("pictures")).is_err());
        let outside = root.join("elsewhere");
        std::fs::create_dir_all(&outside).expect("dir");
        std::fs::write(outside.join(ABOUT), "{}").expect("file");
        assert!(picture_dir(&root, &made.path.join("../../elsewhere")).is_err());
        let empty = root.join("pictures/empty");
        std::fs::create_dir_all(&empty).expect("dir");
        assert!(picture_dir(&root, &empty).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_request_names_the_canvas_the_language_and_what_to_change() {
        let about = About {
            idea: "x".into(),
            kind: Kind::Gif,
            shape: Shape::Portrait,
            seconds: 3,
            channel: "a".into(),
            library: "g".into(),
            chosen: None,
        };
        let text = request_text(&about, "A cat", "- Name: A", "Turkish", None, "");
        assert_eq!(
            text,
            "Kind: gif, 3 seconds long, then it starts again\nCanvas: 1080 x 1350\nThe channel it is for:\n- Name: A\n\
             Language of any words in it: Turkish\nWhat it should show: A cat\n"
        );
        let other = request_text(&about, "A cat", "", "", Some("<svg/>"), "");
        assert!(other.contains("clearly different") && other.ends_with("<svg/>\n"));
        let same = request_text(&about, "A cat", "", "", Some("<svg/>"), "bigger");
        assert!(same.contains("Keep it and change this: bigger\n<svg/>"));
    }

    #[test]
    fn the_drawing_is_taken_out_of_the_reply() {
        assert_eq!(
            svg_in("Here:\n```svg\n<svg a><g/></svg>\n```"),
            Some("<svg a><g/></svg>")
        );
        for reply in ["no drawing", "</svg><svg", "<svg"] {
            assert_eq!(svg_in(reply), None, "{reply}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_copy_never_replaces_a_version_also_behind_a_link() {
        let real = root("picture-copy");
        let link = real.join("link");
        std::os::unix::fs::symlink(&real, &link).expect("link");
        let folder = link.join(FOLDER);
        let dir = folder.join("20261231-020000_a");
        std::fs::create_dir_all(&dir).expect("dir");
        std::fs::write(dir.join("v001.png"), "one").expect("one");
        std::fs::write(dir.join("v002.png"), "two").expect("two");
        let copy = |to: &Path| jobs::copy_out(&dir.join("v002.png"), &folder, to);
        assert!(copy(&dir.join("v001.png")).is_err());
        assert_eq!(std::fs::read(dir.join("v001.png")).expect("kept"), b"one");
        copy(&link.join("out.png")).expect("outside the pictures folder");
        let _ = std::fs::remove_dir_all(real);
    }
}

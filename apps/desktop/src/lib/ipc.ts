/**
 * Typed wrappers around Tauri commands.
 *
 * The UI never talks to providers, the network or the worker directly: every call goes through
 * the Rust core (AGENTS.md map). Keep one function per Rust `#[tauri::command]`, with matching
 * types. Rejected promises carry a plain-language message that can be shown as-is.
 */
import { keepText } from "@/i18n";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";

/** Mirrors `AppInfo` in `src-tauri/src/commands.rs`. */
export interface AppInfo {
  name: string;
  version: string;
  heavyJobRunning: boolean;
  /** This build has the own-plan CLI route (ADR-0008). */
  personalCli: boolean;
}

/** Mirrors `PipelineSettings` in `src-tauri/src/settings.rs`. */
export interface PipelineSettings {
  shortsRoot: string | null;
  python: string | null;
}

/** One line of the pipeline health checklist (from the worker's `shorts.health`). */
export interface HealthCheck {
  name: string;
  ok: boolean;
  remedy: string;
}

export interface PipelineHealth {
  ok: boolean;
  checks: HealthCheck[];
  voices: string[];
  python: string;
  root: string;
}

/** Mirrors `KeyStatus` in `src-tauri/src/keys.rs`. The key itself is never returned. */
export interface KeyStatus {
  provider: "anthropic" | "openai" | "gemini";
  saved: boolean;
}

export const keyStatus = () => invoke<KeyStatus[]>("key_status");
export const keySet = (provider: string, key: string) => invoke<void>("key_set", { provider, key });
export const keyRemove = (provider: string) => invoke<void>("key_remove", { provider });

/** Mirrors `RouteDto` in `src-tauri/src/models.rs`. */
export interface RouteChoice {
  provider: string;
  model: string;
}

/** Mirrors `ProjectView`: the channel settings the Models screen edits. */
export interface ProjectView {
  voice: string;
  hands: string;
  set: string;
  reviewPolicy: "always" | "when-lint-fails" | "never";
  drafter: RouteChoice;
  reviewer: RouteChoice | null;
  verifier: RouteChoice;
  tokensPerRun: number;
  /** Most a run may cost, in millionths of a US dollar; null = no cost limit. */
  costCapMicroUsd: number | null;
  prices: ModelPrice[];
}

/** Mirrors `PriceDto`: millionths of a US dollar per million tokens. */
export interface ModelPrice extends RouteChoice {
  input: number;
  output: number;
}

/** One thing a role can be set to. `available` false = shown but not choosable, with `note` why. */
export interface RouteOption extends RouteChoice {
  label: string;
  available: boolean;
  note: string | null;
}

export interface ModelsView {
  project: ProjectView;
  options: RouteOption[];
  defaultHands: string;
  defaultSet: string;
}

export interface TestResult {
  kind: "ok" | "info" | "warning";
  message: string;
}

export const modelsGet = () => invoke<ModelsView>("models_get");
export const modelsSave = (project: ProjectView) => invoke<ProjectView>("models_save", { project });
export const modelsTest = (provider: string, model: string) =>
  invoke<TestResult>("models_test", { provider, model });

export interface UsageView {
  models: { provider: string; model: string; tokens: number; calls: number; costUsd: number | null }[];
  runs: { run: string; tokens: number; cacheHits: number; costUsd: number | null; at: number }[];
}
export const usageGet = () => invoke<UsageView>("usage_get");

/** What a video used for one kind of work: `writing`, `checking`, `drawing`, `chat`, `ideas` or `text_fix`. */
export interface PartUse {
  kind: string;
  tokens: number;
  calls: number;
  /** Measured time of the calls, in milliseconds. */
  ms: number;
}
export const usageVideo = (job: string) => invoke<PartUse[]>("usage_video", { job });

/** What one kind of work used for one video on one day; `job` is empty for calls that led to no video. */
export interface DayPart extends PartUse {
  job: string;
  /** `YYYY-MM-DD`, local. */
  day: string;
}
export const usageReport = () => invoke<DayPart[]>("usage_report");

export const appInfo = () => invoke<AppInfo>("app_info");

/** A newer build offered by the release feed (TF-00125). */
export interface UpdateInfo {
  version: string;
  notes: string | null;
}
export const updateCheck = () => invoke<UpdateInfo | null>("update_check");
/** Downloads, verifies and installs the update, then restarts the app (does not return on success). */
export const updateInstall = () => invoke<void>("update_install");
export const getPipelineSettings = () => invoke<PipelineSettings>("get_pipeline_settings");
export const savePipelineSettings = (settings: PipelineSettings) =>
  invoke<void>("save_pipeline_settings", { settings });
export const suggestPython = (shortsRoot: string) =>
  invoke<string | null>("suggest_python", { shortsRoot });
export const pipelineHealth = () => invoke<PipelineHealth>("pipeline_health");
/** Takeforge's own media environment (TF-00097): its Python when installed, and the base Python found. */
export interface MediaEnv {
  python: string | null;
  base: string | null;
  /** No Python was found, but the install can download a pinned one (TF-00116). */
  canDownload: boolean;
  /** False on Intel Macs, where the media tools cannot be installed. */
  supported: boolean;
}
export const mediaEnvStatus = () => invoke<MediaEnv>("media_env_status");
/** Make the environment and install the media libraries; progress comes as `media-setup` events. */
export const mediaEnvInstall = () => invoke<string>("media_env_install");
/** How every video looks and sounds (TF-00162), from the engine folder's `settings.json`. */
export interface VideoStyle {
  /** Speaking speed, 1 = the voice's own. */
  speed: number;
  /** Subtitle words shown together. */
  words: number;
  /** Subtitle size and distance from the bottom, in pixels of the 1080×1920 picture. */
  size: number;
  height: number;
  /** Colour the word being spoken with `accent`. */
  highlight: boolean;
  /** Colours as `#rrggbb`. */
  fill: string;
  outline: string;
  accent: string;
  /** The music file, or null for none. Saving another file's path copies it into the engine folder. */
  music: string | null;
  /** Music volume under the voice, 0 to 0.5. */
  musicLevel: number;
}
/** One line in this voice, at the chosen speaking speed; returns the sound file. */
export const voiceSample = (voice: string) => invoke<string>("voice_sample", { voice });
export const videoStyle = () => invoke<VideoStyle>("video_style");
/** Save the given values only; returns the whole style as saved. */
export const saveStyle = (change: Partial<VideoStyle>) => invoke<VideoStyle>("save_video_style", { change });
/** Make (or reuse) ~/Documents/Takeforge as the engine folder (TF-00098); returns its path. */
export const engineCreate = () => invoke<string>("engine_create");

/** Mirrors `Step` in `src-tauri/src/jobs.rs`, in flow order. */
export type JobStep = "damaged" | "scenario" | "quality" | "narration" | "clips" | "assemble" | "done";

/** Mirrors `JobSummary` in `src-tauri/src/jobs.rs`. */
export interface JobSummary {
  id: string;
  path: string;
  title: string;
  step: JobStep;
  clipsDone: number;
  clipsTotal: number;
  /** Cover picture, if the pipeline wrote one. */
  thumbnail: string | null;
  /** Final video, once the job is done. */
  video: string | null;
  /** The user marked the finished video published on YouTube. */
  published: boolean;
  /** Id of its channel; null = the first one. */
  channel: string | null;
  /** Id of its library in the channel; null = the first one. */
  library: string | null;
}

/** A library of a channel besides its first, which has no entry. */
export interface LibraryName {
  /** Empty for a new one. */
  id: string;
  name: string;
  /** Not there for a library of videos. */
  kind?: PictureKind;
}
export type PictureKind = "picture" | "gif";

/** What videos are made for. Mirrors `Channel` in `src-tauri/src/channels.rs`. */
export interface Channel {
  /** Empty for a new one. */
  id: string;
  name: string;
  purpose: string;
  audience: string;
  style: string;
  /** Language id a new video gets. */
  language: string;
  libraries: LibraryName[];
}
/** Bring a damaged list of channels back from its last copy, or start a new one. */
export const repairChannels = () => invoke<void>("channels_repair");
/** Every channel, the first one first; empty before the first is described. */
export const getChannels = async () => {
  const channels = await invoke<Channel[]>("channels");
  keepText(...channels.flatMap((c) => [c.name, ...c.libraries.map((l) => l.name)]));
  return channels;
};
/** Add a channel (empty id) or change one; gives it back as saved. */
export const channelSave = (channel: Channel) => invoke<Channel>("channel_save", { channel });
/** Put a video into another library of its channel; null = the first one. */
export const jobLibrary = (job: string, library: string | null) => invoke<void>("job_library", { job, library });
/** Refused for a channel with videos and for the last one. */
export const channelDelete = (id: string) => invoke<void>("channel_delete", { id });

/** Mirrors `JobsList` in `src-tauri/src/commands.rs`. */
export interface JobsList {
  jobs: JobSummary[];
  /** Set when no pipeline folder is configured, or the folder cannot be read. */
  hint: string | null;
  /** The system refused to let the app read the videos folder (macOS: Documents access). */
  denied: boolean;
}

/** Open System Settings at Privacy & Security → Files and Folders (macOS only). */
export const openPrivacySettings = () => invoke<void>("open_privacy_settings");
/** True on a Mac, where the system asks before an app may read the Documents folder. */
export const IS_MAC = navigator.userAgent.includes("Mac");

/** Bring back a video whose scenario is damaged; true when its previous copy was used. */
export const repairScenario = (job: string) => invoke<boolean>("repair_scenario", { job });

/** Jobs in the pipeline's output folder, newest first. Never starts the worker. */
export const listJobs = async () => {
  const list = await invoke<JobsList>("list_jobs");
  // The rail shows them without "How to".
  keepText(...list.jobs.flatMap(({ title }) => [title, title.replace(/^how to /i, "")]));
  return list;
};
/** Show a job in Finder / Explorer, with its video selected when it has one. */
export const revealJob = (job: string) => invoke<void>("reveal_job", { job });
/** Copy the finished video to `target`, chosen in a save dialog (`lib/saveCopy`). */
export const copyVideo = (job: string, target: string) => invoke<void>("save_video_copy", { job, target });
/** The file manager's own name, for the buttons that call `revealJob`. */
export const SHOW_IN_FILES = navigator.userAgent.includes("Windows")
  ? "Show in Explorer"
  : IS_MAC
    ? "Show in Finder"
    : "Show in folder";
/** What the delete dialog shows: folder size and whether the video's topic is in the topic log. */
export interface DeleteInfo {
  bytes: number;
  topic: string | null;
  topicLogged: boolean;
}
export const jobDeleteInfo = (job: string) => invoke<DeleteInfo>("job_delete_info", { job });
/**
 * Move a video to the Trash (and, if asked, drop its topic from the topic log). Resolves with a
 * note when the video is gone but part of the clean-up failed.
 */
export const deleteJob = (job: string, forgetTopic: boolean) =>
  invoke<string | null>("delete_job", { job, forgetTopic });
/** URL the webview can load for a file in the videos folder (Tauri asset protocol). */
export const fileUrl = (path: string) => convertFileSrc(path);

export type PictureShape = "square" | "portrait" | "tall" | "wide";
/** A picture or GIF (TF-00206); mirrors `Picture` in `src-tauri/src/pictures.rs`. */
export interface Picture {
  id: string;
  path: string;
  idea: string;
  kind: PictureKind;
  shape: PictureShape;
  seconds: number;
  channel: string;
  library: string;
  /** File name of the version the user wants; the newest without it. */
  chosen?: string;
  /** The painted files, oldest first. */
  versions: string[];
}
const readable = (picture: Picture) => {
  keepText(picture.idea);
  return picture;
};
/** Every picture and GIF, newest first. */
export const getPictures = async () => (await invoke<Picture[]>("pictures")).map(readable);
/** Start a picture (null path) or change the idea of one. */
export const pictureIdea = async (
  wish: Pick<Picture, "idea" | "shape" | "seconds" | "channel" | "library"> & { path: string | null },
) => readable(await invoke<Picture>("picture_idea", { wish }));
/** Ask the user's own CLI for the drawing; it goes on from the chosen version. */
export const pictureDraw = (path: string, cli: string, model: string, change: string) =>
  invoke<string>("picture_draw", { path, cli, model, change });
/** Keep a painted PNG, or the frames of a GIF, as the next version. */
export const pictureKeep = async (path: string, fps: number, painted: ArrayBuffer) =>
  readable(await invoke<Picture>("picture_keep", painted, { headers: { job: encodeURIComponent(path), fps: String(fps) } }));
export const pictureChoose = async (path: string, version: string) =>
  readable(await invoke<Picture>("picture_choose", { path, version }));
export const pictureReveal = (path: string) => invoke<void>("picture_reveal", { path });
export const pictureCopy = (path: string, target: string) => invoke<void>("picture_copy", { path, target });
export const pictureDelete = (path: string) => invoke<void>("picture_delete", { path });

/** One produced video close to a typed topic (from `check_topic`). */
export interface TopicMatch {
  topic?: string;
  title?: string;
  date?: string;
  score: number;
}

/** Duplicate check result; `blocked` means the topic is too close to `matches[0]`. */
export interface TopicCheck {
  blocked: boolean;
  threshold: number;
  matches: TopicMatch[];
}

/** One suggested topic (from `topic_ideas`). */
export interface TopicIdea {
  topic: string;
  why: string;
}

/** Ask the writer's model for topics that fit the channel, not made yet and not in `shown`. */
export const topicIdeas = async (channel: string, shown: string[]) => {
  const ideas = await invoke<TopicIdea[]>("topic_ideas", { channel, shown });
  keepText(...ideas.flatMap((idea) => [idea.topic, idea.why]));
  return ideas;
};

/** One AI-slop finding (`severity` is "block" or a warning level). */
export interface SlopFinding {
  severity: string;
  where: string;
  message: string;
}

/** One Veo realism risk in a scene's video prompt. */
export interface RealismFinding {
  where: string;
  message: string;
}

/** The validated scenario as saved (only the fields the UI reads are typed). */
export interface Scenario {
  topic?: string;
  title?: string;
  description?: string;
  verified_steps?: { method?: string; steps?: string[]; tip?: string };
  scenes: { narration: string; veo_prompt?: string | null }[];
  outro?: { narration?: string; veo_prompt?: string } | null;
  [key: string]: unknown;
}

export interface SavedScenario {
  job: string;
  scenario: Scenario;
  slop: SlopFinding[];
  realism: RealismFinding[];
  /** Set when the pasted scenario was written for a different subject than the job topic. */
  topic_warning?: string | null;
}

/** What "Write the scenario" returns: the saved scenario plus what the run used. */
/** One change the reviewer made to a text of the scenario; `path` is a JSON pointer into it. */
export interface ReviewEdit {
  path: string;
  before: string;
  after: string;
  reason: string;
}

export interface WrittenScenario extends SavedScenario {
  /** Tokens the run used (the models' own counts, or an estimate for a personal plan). */
  tokens: number;
  /** The reviewer's edits, already applied; the user may drop each one. */
  edits: ReviewEdit[];
}

/** Put the writer's text back for one reviewer edit; refused when that text changed since. */
export const dropReviewEdit = (job: string, edit: ReviewEdit) =>
  invoke<SavedScenario>("drop_review_edit", { job, path: edit.path, before: edit.before, after: edit.after });

/** Where an edit is, in words: `/scenes/1/narration` → "Scene 2 · narration"; list positions
 * count from 1, as people do (`/verified_steps/steps/0` → "Verified steps · steps · 1"). */
export function editPlace(path: string): string {
  const parts = path
    .split("/")
    .filter(Boolean)
    .map((part) => (/^\d+$/.test(part) ? String(Number(part) + 1) : part));
  if (parts[0] === "scenes" && parts.length > 1) {
    return [`Scene ${parts[1]}`, ...parts.slice(2)].join(" · ").replaceAll("_", " ");
  }
  const [head = "", ...rest] = parts;
  return [head.charAt(0).toUpperCase() + head.slice(1), ...rest].join(" · ").replaceAll("_", " ");
}

/** Write the scenario with the models chosen in Settings → Models. Progress arrives as `write-progress`. */
export const writeScenario = (job: string, resume: boolean) =>
  invoke<WrittenScenario>("write_scenario", { job, resume });
/** Whether the last write stopped after its draft was done, so `writeScenario(job, true)` can go on. */
export const writeUnfinished = (job: string) => invoke<boolean>("write_unfinished", { job });
export const writeStop = () => invoke<void>("write_stop");

export const checkTopic = (channel: string, topic: string) => invoke<TopicCheck>("check_topic", { channel, topic });
export const createJob = (channel: string, topic: string, look?: string, language?: string) =>
  invoke<{ job: string }>("create_job", { channel, topic, look, language });
/** What a video can have: `[id, name]` lists (the first is the usual one) and what `job` has. */
export interface VideoChoices {
  looks: [string, string][];
  chosen: string;
  languages: [string, string][];
  language: string;
}
export const getLooks = (job?: string) => invoke<VideoChoices>("looks", { job });
export const setLanguage = (job: string, language: string) => invoke<void>("set_language", { job, language });
export const setLook = (job: string, look: string) => invoke<void>("set_look", { job, look });
/** The topic of a video, as the user wrote it. */
export const jobTopic = (job: string) => invoke<string>("job_topic", { job });

export const scenarioPrompt = (job: string) =>
  invoke<{ job: string; topic: string; prompt: string }>("scenario_prompt", { job });
export const saveScenario = (job: string, scenario: string) =>
  invoke<SavedScenario>("save_scenario", { job, scenario });
/** The scenario already saved for the job; `scenario` is null while there is only the template. */
export const savedScenario = (job: string) =>
  invoke<Omit<SavedScenario, "scenario"> & { scenario: Scenario | null; edits: ReviewEdit[] }>("saved_scenario", {
    job,
  });

/** Quality report from the worker's `shorts.check`. */
export interface QualityReport {
  /** Cast approved and no blocking AI-slop finding. */
  ready: boolean;
  cast: { ok: boolean; problems: string[] };
  slop: SlopFinding[];
  realism: RealismFinding[];
}

/** One visible entity of the cast form (from the worker's `shorts.cast`). */
export interface CastEntity {
  entity: string;
  category: string;
  /** Current look, or null when the scenario does not describe it yet. */
  description: string | null;
  /** Attributes the look should settle (age, colour, material…). */
  attributes: string[];
  /** Living beings: never decided silently; the user must answer. */
  ask_always: boolean;
  scenes: string[];
}

export interface CastForm {
  ok: boolean;
  problems: string[];
  entities: CastEntity[];
}

export interface SavedCast {
  job: string;
  ok: boolean;
  problems: string[];
  visual_bible: Record<string, string>;
}

export const checkJob = (job: string) => invoke<QualityReport>("check_job", { job });
export const castEntities = (job: string) => invoke<CastForm>("cast_entities", { job });
/** The cast's names and looks in the app's language, by their English; empty when it is English. */
export const castWords = (job: string, texts: string[]) =>
  invoke<Record<string, string>>("cast_words", { job, texts });
/** What the user typed about how `thing` looks, in good English; `asked` is what the screen asks. */
export const castLook = (job: string, thing: string, asked: string[], text: string) =>
  invoke<string>("cast_look", { job, thing, asked, text });
/** `answers` go into the clip prompts, so they are in English. */
export const saveCast = (job: string, answers: Record<string, string>) =>
  invoke<SavedCast>("save_cast", { job, answers });

/** One scene of the narration (mirrors `shorts.narration` in the worker). */
export interface NarrationScene {
  index: number;
  label: string;
  narration: string;
  /** Length in the recording, once it exists. */
  seconds?: number;
}

/** Mirrors the result of `shorts.narration` / `shorts.prepare`. */
export interface Narration {
  job: string;
  voice: string;
  /** False until the narration has been made. */
  ready: boolean;
  /** The scenario changed after the recording: voice and captions may not match it. */
  stale: boolean;
  audio: string | null;
  duration: number;
  /** Loudness 0..1 across the recording. */
  peaks: number[];
  scenes: NarrationScene[];
}

/** Payload of the `worker-progress` event. */
export interface WorkerProgress {
  job: string;
  stage: string;
  state: "started" | "finished";
  /** For a stage that goes item by item (assembly's `fit`): which one, of how many. */
  index?: number;
  total?: number;
}

export const narration = (job: string) => invoke<Narration>("narration", { job });
export const prepareJob = (job: string) => invoke<Narration>("prepare_job", { job });
export const cancelJob = () => invoke<void>("cancel_job");
/** Rejection message of a call stopped with `cancelJob` (WorkerError::Cancelled). */
export const CANCELLED = "Cancelled.";

/** One scene card on the Clips stage (mirrors `shorts.clips` in the worker). */
export interface ClipCard {
  index: number;
  label: string;
  file: string;
  narration: string;
  /** What the script says the scene shows (the clip prompt without the fixed texts around it). */
  action: string;
  seconds: number | null;
  target: number | null;
  prompt: string;
  clip: string | null;
  /** When the clip file last changed (seconds), so a replaced clip reloads. */
  modified: number | null;
}

/** Mirrors the result of `shorts.clips`. */
export interface ClipsData {
  job: string;
  ready: boolean;
  stale: boolean;
  done: number;
  total: number;
  cards: ClipCard[];
}

export const clips = (job: string) => invoke<ClipsData>("clips", { job });

/** One shot of a downloaded clip, cut at its hard cuts (mirrors `shorts.clip_segments`). */
export interface ClipSegment {
  /** 1-based shot number, as `addClip` takes it. */
  n: number;
  start: number;
  end: number;
  seconds: number;
  /** False for a sliver too short to cut (a single frame after a false cut). */
  usable: boolean;
  /** A frame from its middle (in the job's `.import/` folder), if FFmpeg could make one. */
  preview: string | null;
}

/** Mirrors the result of `shorts.clip_segments`. */
export interface ClipSegments {
  src: string;
  duration: number;
  segments: ClipSegment[];
}

/** The Clips stage after an import, with the imported scene and its clip's length. */
export interface ClipImported extends ClipsData {
  imported: number;
  seconds: number;
}

/** Mirrors the result of `shorts.video` (the Video stage). */
export interface VideoStage {
  job: string;
  /** The narration exists (the clip cards come from it). */
  narrated: boolean;
  /** Every clip is in: the video can be built. */
  ready: boolean;
  missing: { index: number; label: string }[];
  /** The built `video.mp4`, if any. */
  video: string | null;
  /** When it was built (seconds), so a rebuilt video reloads. */
  modified: number | null;
  duration: number;
  /** A clip or the narration changed after the video was built. */
  stale: boolean;
  /** Subtitles or music were changed in Look & sound after the video was built. */
  restyled: boolean;
  thumbnails: string[];
  upload_text: string | null;
  /** The video is ready but its thumbnails or upload text could not be made (say so). */
  warning?: string;
}

export const videoStage = (job: string) => invoke<VideoStage>("video", { job });
/** Build the video (a long job: a few minutes; Cancel stops it and keeps the previous one). */
export const assembleJob = (job: string) => invoke<VideoStage>("assemble_job", { job });

/** Mirrors the result of `shorts.upload`: what to paste into YouTube. */
export interface UploadText {
  job: string;
  /** The build wrote the upload text. */
  ready: boolean;
  title: string;
  description: string;
  hashtags: string;
  /** The title, description and hashtags are the user's own, not the build's (TF-00171). */
  edited: boolean;
  /** What the build wrote; null before a build. */
  original: UploadWords | null;
  thumbnails: string[];
  /** Set when the user marked the video published: when, and its link if they gave one. */
  published: { at: string; url: string | null } | null;
  /** The build wrote `captions.srt`, YouTube's subtitle file (TF-00158). */
  srt: boolean;
  /** The same text as TikTok and Instagram Reels captions, within their limits (TF-00112). */
  captions: { tiktok: string; instagram: string };
  /** Carousel slides made from the scenario (TF-00114), in order; empty until made. */
  carousel: string[];
}

export type UploadWords = Pick<UploadText, "title" | "description" | "hashtags">;

export const uploadText = (job: string) => invoke<UploadText>("upload_text", { job });
/** Keep the user's own upload text; saving `original` takes that version away. */
export const saveUploadText = (job: string, text: UploadWords) =>
  invoke<UploadText>("save_upload_text", { job, text });
/** Mark published (with an optional YouTube link) or take the mark back. */
export const savePublished = (job: string, published: boolean, url?: string) =>
  invoke<UploadText>("save_published", { job, published, url: url ?? null });
/** Draw the scenario as 4:5 carousel slides in the job folder (replaces earlier ones). */
export const carouselMake = (job: string) => invoke<UploadText>("carousel_make", { job });
export const openYoutubeStudio = () => invoke<void>("open_youtube_studio");

/** Shots of a downloaded clip (a long job: FFmpeg runs, Cancel stops it). */
export const clipSegments = (job: string, src: string) =>
  invoke<ClipSegments>("clip_segments", { job, src });
/** Import `src` as scene `scene`'s clip, keeping shot `segment` (default: the last one). */
export const addClip = (job: string, src: string, scene: number, segment?: number) =>
  invoke<ClipImported>("add_clip", { job, src, scene, segment: segment ?? null });
/** Opens Gemini in a Takeforge window; with a job and scene, its next download is imported there. */
export const geminiOpen = (browser: string, job?: string, scene?: number, service?: string) =>
  invoke<void>("gemini_open", { browser, job, scene, service });
export type SceneCli = "claude" | "codex" | "agy";
/** What the user's CLI should draw (TF-00187), mirrors `Wish` in `claude_scene.rs`. */
export interface SceneWish {
  job: string;
  scene: number;
  scenes: number;
  seconds: number;
  narration: string;
  show: string;
  kind: "drawing" | "diagram" | "text";
  cli: SceneCli;
  model: string;
  /** The drawing to improve on, and what should change in it. */
  previous?: string;
  change: string;
}
/** Ask the user's own CLI to draw a scene; returns its reply (see `drawScene.ts`). */
export const claudeSceneDraw = (wish: SceneWish, chat?: string) => invoke<string>("claude_scene_draw", { wish, chat });
/** Turn the painted frames (JPEGs one after another) into the scene's preview clip. */
export const claudeSceneClip = (job: string, scene: number, fps: number, frames: ArrayBuffer) =>
  invoke<{ path: string }>("claude_scene_clip", frames, {
    headers: { job: encodeURIComponent(job), scene: String(scene), fps: String(fps) },
  });
/** Scenes are being drawn or painted (or no more): quitting asks first, an update waits. */
export const claudeSceneWorking = (on: boolean) => invoke<void>("claude_scene_working", { on });
/** The video models Takeforge can open (Gemini, Flow, Sora, Runway, Luma, Kling). */
export const videoServices = () => invoke<{ id: string; label: string }[]>("video_services");
export interface Browser {
  id: string;
  label: string;
}
/** "In Takeforge", "Default browser", then the browsers installed on this computer. */
export const geminiBrowsers = () => invoke<Browser[]>("gemini_browsers");

// ---- conversation with the user's own CLI (TF-00015), mirrors `src-tauri/src/chat.rs` ----

export type CliTool = "claude" | "codex" | "antigravity" | "local";

/** A tool's request to change something, waiting for the user (`chat-permission`). */
export interface Permission {
  id: string;
  request: number;
  title: string;
  lines: string[];
  /** Asked again next time (the cast). */
  everyTime: boolean;
}

/** The conversation's tool changed something in the app (`agent-changed`). */
export interface AgentChange {
  id: string;
  /** Job folder, when a video was created. */
  created: string | null;
  topic: string | null;
}

/** The model's own question with its choices (`chat-question`). */
export interface Ask {
  id: string;
  request: number;
  question: string;
  options: string[];
}

export const chatAnswer = (id: string, request: number, text: string) =>
  invoke<void>("chat_answer", { id, request, text });

export const chatPermission = (id: string, request: number, allow: boolean) =>
  invoke<void>("chat_permission", { id, request, allow });

export interface ToolStatus {
  id: CliTool;
  installed: boolean;
  signIn: "signedIn" | "signedOut" | "unknown";
  canInstall: boolean;
  models: { value: string; label: string; note: string }[];
  /** Local model servers answering now, e.g. "Ollama" (only on the `local` entry). */
  servers: string[];
}

export interface ChatMessage {
  role: "user" | "assistant";
  /** What the model read: English for a message of the user. */
  text: string;
  /** The user's own words, when `text` is their translation. */
  original?: string;
  tool: CliTool;
  model: string;
  error: string | null;
  stopped: boolean;
  /** What the answer did in the app. */
  actions?: string[];
}

export interface Conversation {
  id: string;
  job: string | null;
  title: string;
  updated: number;
  messages: ChatMessage[];
}

export interface ConversationSummary {
  id: string;
  title: string;
  updated: number;
  tool: CliTool | null;
}

export const chatEnabled = () => invoke<boolean>("chat_enabled");
export const chatSetEnabled = (enabled: boolean) => invoke<void>("chat_set_enabled", { enabled });
export const chatTools = () => invoke<ToolStatus[]>("chat_tools");
/** Mirrors `UsageMeter`: one line of a tool's own `/usage` readout. Nothing else is kept. */
export interface UsageMeter {
  label: string;
  percentUsed: number;
  resets: string | null;
}
export const chatUsage = (tool: CliTool) => invoke<UsageMeter[]>("chat_usage", { tool });
export const chatSignIn = (tool: CliTool) => invoke<void>("chat_sign_in", { tool });
export const chatInstall = (tool: CliTool) => invoke<void>("chat_install", { tool });
export const chatCancelSetup = () => invoke<void>("chat_cancel_setup");
export const chatSend = (message: {
  id: string;
  job: string | null;
  tool: CliTool;
  model: string;
  text: string;
  /** The user's own words, when `text` is translated already. */
  original: string | null;
  /** Id of the open channel, for a conversation about no video yet. */
  channel: string | null;
  context: string | null;
}) => invoke<Conversation>("chat_send", { message });
/** A scene the model asked the window to draw. */
export interface DrawAsk {
  id: string;
  request: number;
  job: string;
  wish: { scene: number; show: string; kind: SceneWish["kind"]; change: string };
}
export const chatDrawn = (id: string, request: number, file: string | null, error: string) =>
  invoke<void>("chat_drawn", { id, request, file, error });
export const chatStop = (id: string) => invoke<void>("chat_stop", { id });
export const chatList = (job: string | null) => invoke<ConversationSummary[]>("chat_list", { job });
export const chatLoad = (id: string) => invoke<Conversation | null>("chat_load", { id });

/** Fix a piece of the message box with a small model; the text comes back for the user to accept. */
export const chatPolish = (request: {
  /** The conversation and its video: the tokens count for them. */
  id: string;
  job: string | null;
  text: string;
}, mode: "spelling" | "clearer") => invoke<string>("chat_polish", { request, mode });
/** The text in good English, by the same small model. */
export const chatTranslate = (request: { id: string; job: string | null; text: string }) =>
  invoke<string>("chat_translate", { request });
/** Which small model fixes and translates texts, and the language the app is in. */
export const setTextChoices = (helper: { tool: CliTool; model: string }, language: string) =>
  invoke<void>("set_text_choices", { helper, language });


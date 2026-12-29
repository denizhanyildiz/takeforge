/**
 * Which stage screen an action in the conversation belongs to, so its card can open that screen.
 * Owner: the conversation column. Invariant: keys are the tool titles recorded by the Rust side
 * (`tools.rs`); an unknown title simply gets no card.
 */
export type StepScreen = "topic" | "scenario" | "quality" | "cast" | "voice" | "clips" | "video";

const CARDS: Record<string, StepScreen> = {
  "Create a new video": "scenario",
  "Save the scenario": "scenario",
  "Write the scenario again": "scenario",
  "Change the style or language": "topic",
  "Change the narrator's voice": "voice",
  "Draw a clip": "clips",
  "Change the upload text": "video",
  "Draw the carousel slides": "video",
  "Check a video": "quality",
  "Approve the cast": "cast",
  "Read the cast": "cast",
  "Record the narration": "voice",
  "Import a clip": "clips",
  "Build the video": "video",
};

/** The screen an action opens, if it has one. */
export function cardFor(action: string): StepScreen | undefined {
  return CARDS[action];
}

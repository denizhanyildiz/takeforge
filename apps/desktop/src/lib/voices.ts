/** The narrator voices offered in the app: English voices of the Kokoro-82M model (Apache-2.0). */
export const VOICES = [
  { value: "af_bella", label: "Bella (American woman)" },
  { value: "af_heart", label: "Heart (American woman)" },
  { value: "bf_emma", label: "Emma (British woman)" },
  { value: "am_michael", label: "Michael (American man)" },
  { value: "am_fenrir", label: "Fenrir (American man)" },
  { value: "am_puck", label: "Puck (American man)" },
  { value: "bm_george", label: "George (British man)" },
];

/** The narrators of videos in other languages (Supertonic 3); the worker picks one by the voice above. */
const FOREIGN: Record<string, string> = { F1: "Supertonic (woman)", M1: "Supertonic (man)" };

/** The voice's name as shown to the user; an unlisted one keeps its own id. */
export const voiceName = (id: string) => VOICES.find((v) => v.value === id)?.label ?? FOREIGN[id] ?? id;

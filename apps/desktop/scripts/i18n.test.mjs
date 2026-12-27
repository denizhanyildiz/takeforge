/** What a text on screen becomes (`src/i18n/match.ts`); run by `npm run check`. */
import assert from "node:assert/strict";
import test from "node:test";
import { keepText, translator } from "../src/i18n/match.ts";

const t = translator({
  Clips: "Klipler",
  "Open {}": "{} aç",
  "Remove {}": "{} kaldır",
  "{} tokens": "{} token",
  "{} scenes and the outro": "{} sahne ve kapanış",
  "Could not save the scenario: {}": "Senaryo kaydedilemedi: {}",
  "The disk is full.": "Disk dolu.",
  "not started": "başlamadı",
  "action within ~{} s": "hareket ~{} sn içinde",
  "save as {}": "{} adıyla kaydet",
  "narration {} s": "seslendirme {} sn",
  "Clips are missing for: {}.": "Eksik klipler: {}.",
  Cinematic: "Sinematik",
  "Create a new video": "Yeni video oluştur",
  "{} (failed)": "{} (başarısız)",
});

test("texts, values and errors inside errors are translated", () => {
  assert.equal(t("Clips"), "Klipler");
  assert.equal(t(" 6 scenes and the outro "), " 6 sahne ve kapanış ");
  assert.equal(t("Could not save the scenario: The disk is full."), "Senaryo kaydedilemedi: Disk dolu.");
  assert.equal(t("Clips · 12 tokens · x"), "Klipler · 12 token · x");
  assert.equal(
    t("action within ~3.4 s · save as 1.mp4 · narration 4.2 s"),
    "hareket ~3.4 sn içinde · 1.mp4 adıyla kaydet · seslendirme 4.2 sn",
  );
  assert.equal(t("Clips are missing for: 1 · Hook, 2 · Outro."), "Eksik klipler: 1 · Hook, 2 · Outro.");
  assert.equal(t("· not started"), "· başlamadı");
});

test("a short pattern takes names and numbers, never the user's title", () => {
  assert.equal(t("Open Gemini"), "Gemini aç");
  for (const name of ["Runway", "Google Flow", "Google Flow (Veo)", "Sora", "Sora (ChatGPT)", "Luma Dream Machine", "Kling"]) {
    assert.equal(t(`Open ${name}`), `${name} aç`);
  }
  assert.equal(t("Create a new video (failed)"), "Yeni video oluştur (başarısız)");
  assert.equal(t("Cinematic"), "Sinematik");
  keepText("Cinematic");
  assert.equal(t("Cinematic"), "Cinematic");
  assert.equal(t("Remove 01.mp4"), "01.mp4 kaldır");
  for (const title of ["Remove a wine stain", "Open a coconut", "How to poach an egg", "constructor", "", "·"]) {
    assert.equal(t(title), title);
  }
});

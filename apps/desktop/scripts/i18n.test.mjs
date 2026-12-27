/** What a text on screen becomes (`src/i18n/match.ts`); run by `npm run check`. */
import assert from "node:assert/strict";
import test from "node:test";
import { translator } from "../src/i18n/match.ts";

const t = translator({
  Clips: "Klipler",
  "Open {}": "{} aç",
  "Remove {}": "{} kaldır",
  "{} tokens": "{} token",
  "{} scenes and the outro": "{} sahne ve kapanış",
  "Could not save the scenario: {}": "Senaryo kaydedilemedi: {}",
  "The disk is full.": "Disk dolu.",
  "not started": "başlamadı",
});

test("texts, values and errors inside errors are translated", () => {
  assert.equal(t("Clips"), "Klipler");
  assert.equal(t(" 6 scenes and the outro "), " 6 sahne ve kapanış ");
  assert.equal(t("Could not save the scenario: The disk is full."), "Senaryo kaydedilemedi: Disk dolu.");
  assert.equal(t("Clips · 12 tokens · x"), "Klipler · 12 token · x");
  assert.equal(t("· not started"), "· başlamadı");
});

test("a short pattern takes names and numbers, never the user's title", () => {
  assert.equal(t("Open Gemini"), "Gemini aç");
  assert.equal(t("Remove 01.mp4"), "01.mp4 kaldır");
  for (const title of ["Remove a wine stain", "Open a coconut", "How to poach an egg", "constructor", "", "·"]) {
    assert.equal(t(title), title);
  }
});

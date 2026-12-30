/**
 * The language of the app's own texts (TF-00184).
 *
 * **How:** the code is written in English and stays so. `jsx-runtime.ts` hands every text to
 * `t()` just before React draws it, so screens need no wrappers, and the messages of the Rust core
 * and the worker are translated by the same path. `<id>.json` maps the English text to the other
 * language, with `{}` for values; `scripts/i18n.mjs` (in `npm run check`) finds what is missing.
 * **Invariants:** a text without a translation is shown in English; an element with
 * `translate="no"` (what the user or a model wrote) is left alone; English loads nothing.
 */
import { translator } from "./match";

export { keepText } from "./match";

export const APP_LANGUAGES: [string, string][] = [
  ["en", "English"],
  ["tr", "Türkçe"],
  ["es", "Español"],
  ["fr", "Français"],
  ["ru", "Русский"],
];

const KEY = "takeforge.appLanguage";
const FILES = import.meta.glob<Record<string, string>>("./*.json", { import: "default" });

let translate: ((text: string) => string) | null = null;

/** The chosen language, or the computer's when nothing was chosen; English when it has no file. */
export function appLanguage(): string {
  const want = localStorage.getItem(KEY) ?? navigator.language.slice(0, 2);
  return APP_LANGUAGES.some(([id]) => id === want) ? want : "en";
}

/** For dates and numbers: the chosen language; the computer's own way while the app is in English. */
export const dateLocale = () => (appLanguage() === "en" ? undefined : appLanguage());

/** Keep the choice and draw the whole window again in it. */
export function setAppLanguage(id: string) {
  localStorage.setItem(KEY, id);
  location.reload();
}

/** Load the language before the first draw. */
export async function loadLanguage() {
  const id = appLanguage();
  document.documentElement.lang = id;
  const load = FILES[`./${id}.json`];
  if (load) translate = translator(await load());
}

export const translating = () => translate !== null;

/** `text` in the app's language; as it is when there is no translation. */
export const t = (text: string) => (translate ? translate(text) : text);

/** For comparing: small letters without accents, so "gorunus" finds "Görünüş". */
export const plain = (text: string) =>
  text.toLocaleLowerCase(appLanguage()).normalize("NFD").replace(/\p{M}/gu, "").replaceAll("ı", "i");

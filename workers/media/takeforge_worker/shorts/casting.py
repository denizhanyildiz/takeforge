"""Casting: every visible thing in a video gets a fixed look that the USER has approved.

Whatever a prompt leaves open, the video model invents, and it invents differently in every
clip: a man's hand then a woman's, a red apple then a green one, a black dog then a brown
one. For a product nothing visible may be left to chance, so before any clip is generated:

1. The scenario's `visual_bible` must describe EVERY visible entity the prompts mention
   (people, hands, animals, produce, food, vessels, tools, appliances). `uncovered()` finds
   entities that appear in a veo_prompt but have no bible entry.
2. Each category has the attributes that must be decided (a person: age, gender, skin,
   hair, clothes...; an animal: species/breed, size, coat colour...; an apple: variety,
   colour, ripeness...). `questions()` turns them into a question list for the user.
3. The user approves the cast (the manager asks in chat, the answers go into
   `visual_bible`), and the scenario gets `"casting_confirmed": true`. `prepare` / `brief`
   refuse to produce prompts until then.

To support a new kind of thing, add it to CATEGORIES (words + attributes to ask).
"""

import json
import re

# category -> words that signal it in a prompt, attributes the user must decide,
# ask_always = never let the writer pick silently (living beings).
CATEGORIES = {
    "person": {
        "ask_always": True,
        "words": [
            "woman",
            "man",
            "person",
            "people",
            "child",
            "kid",
            "boy",
            "girl",
            "baby",
            "chef",
            "grandmother",
            "grandfather",
            "mother",
            "father",
            "teenager",
            "customer",
            "friend",
        ],
        "attributes": [
            "age",
            "gender",
            "skin tone",
            "hair colour / length / style",
            "build",
            "clothing (type and colour)",
            "jewellery / accessories",
            "expression and mood",
            "is the face shown or kept out of frame",
        ],
    },
    "hands": {
        "ask_always": True,
        "words": ["hand", "finger", "fingertip", "thumb", "palm"],
        "attributes": [
            "whose hands (age, gender)",
            "skin tone",
            "nails (length, polish)",
            "rings / watch / jewellery",
            "sleeves (garment and colour)",
        ],
    },
    "animal": {
        "ask_always": True,
        "words": [
            "dog",
            "puppy",
            "cat",
            "kitten",
            "bird",
            "parrot",
            "budgie",
            "rabbit",
            "hamster",
            "guinea pig",
            "fish",
            "goldfish",
            "turtle",
            "horse",
            "cow",
            "goat",
            "sheep",
            "duck",
            "hen",
            "rooster",
            "pet",
        ],
        "attributes": [
            "species and breed",
            "size",
            "coat / feather colour and pattern",
            "coat length and texture",
            "age (young / adult / old)",
            "collar, harness or accessories",
            "behaviour and mood",
        ],
    },
    "produce": {
        "ask_always": False,
        "words": [
            "apple",
            "tomato",
            "pomegranate",
            "banana",
            "lemon",
            "lime",
            "orange",
            "avocado",
            "onion",
            "garlic",
            "potato",
            "carrot",
            "pepper",
            "cucumber",
            "strawberry",
            "blueberry",
            "berries",
            "grape",
            "pear",
            "peach",
            "mango",
            "pineapple",
            "watermelon",
            "melon",
            "parsley",
            "basil",
            "rosemary",
            "thyme",
            "mint",
            "cilantro",
            "chives",
            "lettuce",
            "spinach",
            "mushroom",
        ],
        "attributes": [
            "variety",
            "colour",
            "ripeness",
            "size",
            "count",
            "state (whole / cut / peeled)",
        ],
    },
    "food": {
        "ask_always": False,
        "words": [
            "egg",
            "milk",
            "coffee",
            "tea leaves",
            "butter",
            "cheese",
            "bread",
            "toast",
            "pancake",
            "batter",
            "beef",
            "patty",
            "burger",
            "bun",
            "oats",
            "yogurt",
            "syrup",
            "flour",
            "sugar",
            "honey",
            "rice",
            "pasta",
            "chocolate",
            "cream",
            "meat",
            "chicken breast",
            "fish fillet",
            "latte",
            "seeds",
            "curds",
        ],
        "attributes": [
            "type / variety",
            "colour",
            "texture",
            "amount or count",
            "state (raw / cooked / melted...)",
        ],
    },
    "vessel": {
        "ask_always": False,
        "words": [
            "jar",
            "mug",
            "cup",
            "teacup",
            "bowl",
            "ramekin",
            "plate",
            "drinking glass",
            "teapot",
            "kettle",
            "frying pan",
            "pan",
            "skillet",
            "saucepan",
            "pot",
            "french press",
            "pitcher",
            "bottle",
            "carton",
            "tray",
            "saucer",
            "container",
            "measuring cup",
        ],
        "attributes": [
            "material",
            "colour",
            "shape",
            "size",
            "plain / unlabeled",
            "state (empty / full / open / closed)",
        ],
    },
    "tool": {
        "ask_always": False,
        "words": [
            "butter knife",
            "paring knife",
            "knife",
            "spoon",
            "fork",
            "whisk",
            "spatula",
            "scissors",
            "peeler",
            "ladle",
            "tongs",
            "honing rod",
            "whetstone",
            "strainer",
            "scoop",
            "towel",
            "paper towel",
            "cutting board",
            "board",
            "infuser",
            "lid",
            "plunger",
            "screwdriver",
            "rubber band",
            "brush",
            "rolling pin",
            "grater",
            "bag",
        ],
        "attributes": ["material", "colour", "size", "handle colour / finish"],
    },
    "appliance": {
        "ask_always": False,
        "words": [
            "microwave",
            "stove",
            "stovetop",
            "oven",
            "fridge",
            "refrigerator",
            "kitchen sink",
            "toaster",
            "blender",
            "burner",
        ],
        "attributes": ["colour / finish", "style", "no visible brand"],
    },
}

# Words that never need casting (substances/effects described by the physics/style guards).
_IGNORE = {"water", "steam", "smoke", "light", "air", "bubbles", "foam", "juice", "frame"}


def _word_re(w):
    return re.compile(rf"\b{re.escape(w)}(?:e?s)?\b", re.I)


_LEXICON = sorted(
    ((w, cat) for cat, c in CATEGORIES.items() for w in c["words"]), key=lambda x: -len(x[0])
)  # multi-word phrases first


def entities_in(text):
    """{word: category} for every castable entity mentioned in a text."""
    t = (text or "").lower()
    found = {}
    for w, cat in _LEXICON:
        rx = _word_re(w)
        if w in _IGNORE or not rx.search(t):
            continue
        found[w] = cat
        t = rx.sub(" ", t)  # 'paper towel' must not also count as 'towel'
    return found


def _bible_text(bible):
    parts = []
    for k, v in (bible or {}).items():
        parts.append(k)
        parts.append(v if isinstance(v, str) else json.dumps(v))
    return " ".join(parts).lower()


def _scene_prompts(data):
    out = [
        (f"scene {i}", s.get("veo_prompt") or "") for i, s in enumerate(data.get("scenes", []), 1)
    ]
    if data.get("outro"):
        out.append(("outro", data["outro"].get("veo_prompt") or ""))
    return out


def uncovered(data, hands_default=""):
    """Entities that appear in the prompts but have no visual_bible description.
    Returns {word: {"category": c, "scenes": [...]}}."""
    bible = data.get("visual_bible") or {}
    covered = _bible_text(bible)
    # "The hands of a young woman" does not say how a woman in the scene looks.
    without_hands = _bible_text({k: v for k, v in bible.items() if k.lower() != "hands"})
    miss = {}
    for label, prompt in _scene_prompts(data):
        for w, cat in entities_in(prompt).items():
            if cat == "hands" and hands_default:
                continue  # channel presenter hands (hands_description)
            if _word_re(w).search(covered if cat == "hands" else without_hands):
                continue
            miss.setdefault(w, {"category": cat, "scenes": []})["scenes"].append(label)
    return miss


def cast_list(data, hands_default=""):
    """Every visible entity with its category, current description and the attributes the
    user must approve. Used for the question sheet."""
    bible = data.get("visual_bible") or {}
    rows, seen = [], set()
    for key, desc in bible.items():
        if key.lower() == "setting":
            rows.append(
                {
                    "entity": "setting",
                    "category": "setting",
                    "description": desc,
                    "attributes": [
                        "room",
                        "surfaces and materials",
                        "backdrop",
                        "light direction and time of day",
                    ],
                    "ask_always": False,
                }
            )
            continue
        cats = entities_in(f"{key} {desc if isinstance(desc, str) else ''}")
        cat = next(iter(cats.values()), "other")
        rows.append(
            {
                "entity": key,
                "category": cat,
                "description": desc,
                "attributes": CATEGORIES.get(cat, {}).get("attributes", ["look"]),
                "ask_always": CATEGORIES.get(cat, {}).get("ask_always", False),
            }
        )
        seen.add(key.lower())
    if hands_default and any("hands" in entities_in(p).values() for _, p in _scene_prompts(data)):
        rows.insert(
            0,
            {
                "entity": "hands (channel default)",
                "category": "hands",
                "description": hands_default,
                "attributes": CATEGORIES["hands"]["attributes"],
                "ask_always": True,
            },
        )
    for w, info in uncovered(data, hands_default).items():
        rows.append(
            {
                "entity": w,
                "category": info["category"],
                "description": None,
                "scenes": info["scenes"],
                "attributes": CATEGORIES[info["category"]]["attributes"],
                "ask_always": CATEGORIES[info["category"]]["ask_always"],
            }
        )
    return rows


def casting_status(data, hands_default=""):
    """(ok, problems) - ok only when nothing is uncovered and the user approved the cast."""
    problems = []
    miss = uncovered(data, hands_default)
    if miss:
        problems.append(
            "not described in visual_bible: "
            + ", ".join(f"{w} ({v['category']}, {', '.join(v['scenes'])})" for w, v in miss.items())
        )
    if not data.get("casting_confirmed"):
        problems.append("cast not approved by the user yet (casting_confirmed is not true)")
    return (not problems), problems


def questions_markdown(data, hands_default=""):
    """Question sheet for the user (written as cast_questions.md in the job folder)."""
    L = [
        f"# Cast questions — {data.get('title', '')}",
        "",
        "Every visible thing must have a fixed look the user approved. Answer / correct each",
        "item; the manager writes the answers into `visual_bible` and sets",
        "`casting_confirmed: true`. Items marked ASK are living beings: never decided silently.",
        "",
    ]
    for r in cast_list(data, hands_default):
        flag = " — **ASK**" if r["ask_always"] else ""
        L.append(f"## {r['entity']} ({r['category']}){flag}")
        if r.get("scenes"):
            L.append(f"- appears in: {', '.join(r['scenes'])}")
        L.append(f"- current: {r['description'] if r['description'] else '**MISSING**'}")
        L.append(f"- decide: {', '.join(r['attributes'])}")
        L.append("")
    return "\n".join(L) + "\n"

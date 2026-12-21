"""Fixture for topics.similar: the bridge's `similar_topics` (difflib ratio). Run: python3 tools/golden/golden_similar.py"""
import json, difflib
from common import write_json

def norm(text):
    return " ".join(text.lower().replace("how to", " ").split())

def ratio(a, b):
    return round(difflib.SequenceMatcher(None, norm(a), norm(b)).ratio(), 3)

words = ["How to peel garlic fast", "how to peel garlic", "How to Boil an Egg", "boil eggs perfectly", "", "   ", "How to descale a kettle",
         "descale kettle with vinegar", "How to tie a tie", "tie a necktie", "aaaa", "aaab", "abcabcabc", "cabcabcab",
         "Çay nasıl demlenir", "çay demleme", "How to HOW TO how to", "x", "How to clean a cast iron pan", "cleaning cast-iron pans"]
pairs = [[a, b, ratio(a, b)] for a in words for b in words]
write_json("similar.json", {"pairs": pairs})

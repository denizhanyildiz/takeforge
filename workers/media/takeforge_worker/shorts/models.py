"""Pydantic schemas for the scenario JSON.

The scenario is now written by the MANAGER (Claude), not a local LLM (Qwen); these schemas
validate Claude's `scenario.json` before assembly (catching a broken/missing field with a
clear error). Each scene carries a `veo_prompt` for the clip Veo will generate."""

import re

from pydantic import BaseModel, Field, field_validator


class Steps(BaseModel):
    """Verified method steps (inside scenario.json as `verified_steps`)."""

    method: str = ""
    steps: list[str]
    tip: str = ""
    changes: list[str] = Field(default_factory=list)

    @field_validator("steps")
    @classmethod
    def at_least_two_steps(cls, v):
        v = [s.strip() for s in v if isinstance(s, str) and s.strip()]
        if len(v) < 2:
            raise ValueError("Not enough steps (>=2)")
        return v


class Scene(BaseModel):
    """One scene: narration (read by Kokoro) + a visual/motion prompt for Veo."""

    narration: str
    veo_prompt: str | None = None  # the visual + motion description handed to Flow/Veo
    model_config = {"extra": "allow"}  # allow extra keys such as _outro, image_prompt (legacy)

    @field_validator("narration")
    @classmethod
    def not_empty(cls, v):
        if not v or not v.strip():
            raise ValueError("Empty narration")
        return v.strip()


class Outro(BaseModel):
    narration: str = ""
    veo_prompt: str = ""
    model_config = {"extra": "allow"}


class Scenario(BaseModel):
    """The full scenario (Claude writes it, the code validates it)."""

    title: str = ""
    title_hashtags: list[str] = Field(default_factory=list)
    description: str = ""
    hashtags: list[str] = Field(default_factory=list)
    thumbnail_hook: list[str] = Field(default_factory=list)
    visual_bible: dict[str, str] = Field(default_factory=dict)  # recurring object -> fixed look
    scenes: list[Scene]
    outro: Outro | None = None
    model_config = {"extra": "allow"}

    @field_validator("scenes")
    @classmethod
    def at_least_three_scenes(cls, v):
        if len(v) < 3:
            raise ValueError("Not enough scenes (>=3)")
        # A CTA (like/subscribe/follow) belongs ONLY in the separate 'outro' field, never in a scene.
        for s in v:
            if re.search(r"\b(subscribe|follow(ing|ers)?|the channel)\b", s.narration, re.I):
                raise ValueError(
                    "Scene contains a CTA (subscribe/follow); CTA must live only in the outro"
                )
        return v


# Note: the outro's CTA is not hard-rejected here; it is guaranteed in build_outro (render.py).
# Banned hype is not rejected here either; script.sanitize_hype() cleans it.

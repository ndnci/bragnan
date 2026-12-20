#!/usr/bin/env python3
"""Writes crates/providers/src/media/models.json: the models of the services that create images,
videos and sounds and that publish no list of them (ADR-0086).

The fields of each model come from the public API descriptions of Runway, ElevenLabs and Black
Forest Labs, read without a key. Those of the other services are written here, from their
documentation (the address is next to each).

    python3 scripts/media-models.py            # reads the descriptions online
    python3 scripts/media-models.py <folder>   # reads runway.json, eleven.json and bfl.json there
"""

import json
import pathlib
import re
import sys
import urllib.request

OUT = pathlib.Path(__file__).resolve().parent.parent / "crates/providers/src/media/models.json"
SPECS = {
    "runway": "https://docs.dev.runwayml.com/openapi.json",
    "eleven": "https://api.elevenlabs.io/openapi.json",
    "bfl": "https://api.bfl.ai/openapi.json",
}
# What a request of the assistant can fill in (crates/providers/src/media/fit.rs).
KNOWN = re.compile(
    r"^(prompt|promptText|text|lyrics(_text)?|duration(_secs|_seconds)?|music_length_ms"
    r"|aspect_ratio|ratio|size|width|height|outputCount|n|num_images|background"
    r"|images|referenceImages|promptImage|start_frame|input_image(_\d)?"
    r"|instrumental|force_instrumental)$"
)
KEPT = ("type", "enum", "const", "minimum", "maximum", "maxItems", "maxLength", "default")


def spec(name):
    if len(sys.argv) > 1:
        return json.loads((pathlib.Path(sys.argv[1]) / f"{name}.json").read_text())
    with urllib.request.urlopen(SPECS[name], timeout=60) as answer:
        return json.load(answer)


def follow(node, root):
    while isinstance(node, dict) and "$ref" in node:
        ref, node = node["$ref"], root
        for step in ref.split("/")[1:]:
            node = node[step]
    return node


def slim(prop, root, deep=True):
    prop = follow(prop, root)
    out = {k: prop[k] for k in KEPT if prop.get(k) is not None}
    if not deep:
        return {k: out[k] for k in ("type",) if k in out}
    if "items" in prop:
        out["items"] = slim(prop["items"], root, deep=False)
    choices = [slim(p, root) for p in prop.get("anyOf", prop.get("oneOf", []))]
    choices = [c for c in choices if c.get("type") != "null"]
    # Several forms of a picture's address are one text.
    unique = [c for i, c in enumerate(choices) if c not in choices[:i]]
    if len(unique) == 1:
        out |= unique[0]
    elif unique:
        out["anyOf"] = unique
    return out


def fields(schema, root, fixed=("model", "model_id")):
    schema = follow(schema, root)
    required = [r for r in schema.get("required", []) if r not in fixed]
    props = {
        k: slim(v, root)
        for k, v in schema["properties"].items()
        if k not in fixed and (KNOWN.match(k) or k in required)
    }
    return {"required": required, "properties": props}


def body(root, path):
    return follow(root["paths"][path]["post"]["requestBody"]["content"]["application/json"]["schema"], root)


def variants(root, path, name):
    schema = body(root, path)
    for one in schema.get("oneOf") or schema.get("anyOf") or [schema]:
        one = follow(one, root)
        model = follow(one["properties"][name], root)
        yield model.get("const") or model["enum"][0], fields(one, root)


def entry(service, model, uses, path, what, start=None):
    out = {"service": service, "model": model, "uses": uses, "path": path, "fields": what}
    if start:
        # The same model, starting from a picture, at another address.
        out["from"] = {"path": start[0], "fields": start[1]}
    return out


def runway():
    root = spec("runway")
    # Layers and drawings in SVG are not pictures; editing models need one to work at all.
    skip = re.compile(r"_layers$|vector|_edit_")
    for model, what in variants(root, "/v1/text_to_image", "model"):
        if not skip.search(model):
            yield entry("runway", model, ["image"], "v1/text_to_image", what)
    start = dict(variants(root, "/v1/image_to_video", "model"))
    for model, what in variants(root, "/v1/text_to_video", "model"):
        also = start.get(model)
        yield entry("runway", model, ["video"], "v1/text_to_video", what, also and ("v1/image_to_video", also))
    for model, what in variants(root, "/v1/text_to_music", "model"):
        yield entry("runway", model, ["music"], "v1/text_to_music", what)
    for model, what in variants(root, "/v1/sound_effect", "model"):
        yield entry("runway", model, ["sound"], "v1/sound_effect", what)


def elevenlabs():
    root = spec("eleven")
    for use in ("image", "video"):
        for model, what in variants(root, f"/v1/flows/{use}", "model_id"):
            if "aurora" not in model:  # avatars: they need a voice
                yield entry("elevenlabs", model, [use], f"v1/flows/{use}", what)
    music = fields(body(root, "/v1/music"), root)
    music["required"] = ["prompt"]
    for model in ("music_v2_5", "music_v2"):
        yield entry("elevenlabs", model, ["music"], "v1/music", music)
    sound = fields(body(root, "/v1/sound-generation"), root)
    # Its limits are in the text of the description only.
    sound["properties"]["duration_seconds"] |= {"minimum": 0.5, "maximum": 30}
    yield entry("elevenlabs", "eleven_text_to_sound_v3", ["sound"], "v1/sound-generation", sound)


def bfl():
    root = spec("bfl")
    images = [
        "flux-3.1-image", "flux-3-image", "flux-3-image-klein", "flux-2-max", "flux-2-pro", "flux-2-flex",
        "flux-2-klein-9b", "flux-2-klein-4b", "flux-kontext-max", "flux-kontext-pro",
    ]  # fmt: skip
    for use, models in (("image", images), ("video", ["flux-3.1-video"])):
        for model in models:
            yield entry("bfl", model, [use], f"v1/{model}", fields(body(root, f"/v1/{model}"), root))


def text(limit=None):
    return {"type": "string"} | ({"maxLength": limit} if limit else {})


def whole(low, high):
    return {"type": "integer", "minimum": low, "maximum": high}


def among(*values):
    return {"type": "string", "enum": list(values)}


def written():
    # https://docs.stability.ai/api-reference/stable-audio/text-to-audio.md
    for model, path, longest in (
        ("stable-audio-3", "stable-audio", 380),
        ("stable-audio-2.5", "stable-audio-2", 190),
    ):
        what = {
            "required": ["prompt"],
            "properties": {"prompt": text(10000), "duration": whole(1, longest)},
        }
        yield entry("stability", model, ["music", "sound"], f"v2beta/audio/{path}/text-to-audio", what)
    # https://docs.agents.lumalabs.ai/api/resources/generations/methods/create/index.md
    for model in ("uni-1", "uni-1-max"):
        what = {
            "required": ["prompt"],
            "properties": {
                "prompt": text(),
                "aspect_ratio": among("3:1", "2:1", "16:9", "3:2", "1:1", "2:3", "9:16", "1:2", "1:3"),
                "image_ref": {"type": "array", "maxItems": 9, "items": {"type": "object"}},
            },
        }
        yield entry("luma", model, ["image"], "generations", what)
    what = {
        "required": ["prompt"],
        "properties": {
            "prompt": text(),
            "aspect_ratio": among("9:16", "3:4", "1:1", "4:3", "16:9", "21:9"),
            "duration": among("5s", "10s"),
            "start_frame": {"type": "object"},
        },
    }
    yield entry("luma", "ray-3.2", ["video"], "generations", what)
    # https://developer.ideogram.ai/v2/api-reference/images/generate/ideogram-4-6.md
    what = {
        "required": ["prompt"],
        "properties": {
            "prompt": text(),
            "size": among("2048x2048", "2496x1664", "1664x2496", "2688x1504", "1504x2688"),
            "num_images": whole(1, 4),
            "background": among("auto", "transparent", "opaque"),
            "images": {"type": "array", "maxItems": 5, "items": {"type": "string"}},
        },
    }
    yield entry("ideogram", "ideogram-4-6", ["image"], "v2/image/generate/ideogram-4-6", what)
    # https://developer.ideogram.ai/v2/ideogram-api/video.md (and /models.md for the lengths)
    for model, low, high in (
        ("seedance-2-6", 4, 30),
        ("kling-4", 3, 30),
        ("minimax-h3", 5, 15),
        ("muse-video-2", 4, 30),
    ):
        what = {
            "required": ["prompt"],
            "properties": {
                "prompt": text(),
                "duration": whole(low, high),
                "aspect_ratio": among("16x9", "9x16", "1x1"),
                "image": {"type": "string"},
            },
        }
        yield entry("ideogram", model, ["video"], f"v2/video/generate/{model}", what)
    # https://www.recraft.ai/docs/api-reference/appendix.md
    ratios = among("1:1", "2:1", "1:2", "3:2", "2:3", "4:3", "3:4", "5:4", "4:5", "16:9", "9:16")
    for model in (
        "recraftv4_1", "recraftv4_1_pro", "recraftv4_1_utility", "recraftv4_1_utility_pro",
        "recraftv4_1_flash_v2", "recraftv4", "recraftv4_pro",
    ):  # fmt: skip
        what = {
            "required": ["prompt"],
            "properties": {"prompt": text(10000), "size": ratios, "n": whole(1, 6)},
        }
        start = {
            "required": ["prompt", "image_url"],
            "properties": {"prompt": text(10000), "image_url": {"type": "string"}, "n": whole(1, 6)},
        }
        yield entry("recraft", model, ["image"], "images/generations", what, ("images/imageToImage", start))
    # https://platform.minimax.io/docs/api-reference/video-generation-v2-create.md
    for model, low in (
        ("MiniMax-H3", 4),
        ("MiniMax-H3-Highspeed", 4),
        ("MiniMax-H3-Lite", 4),
        ("MiniMax-H3-Max", 5),
        ("MiniMax-H3-Max-Turbo", 5),
    ):
        what = {
            "required": ["prompt"],
            "properties": {
                "prompt": text(),
                "duration": whole(low, 15) | {"default": 5},
                "ratio": among("16:9", "9:16", "1:1"),
                "start_frame": {"type": "object"},
            },
        }
        yield entry("minimax", model, ["video"], "../v2/video_generation", what)
    # https://platform.minimax.io/docs/api-reference/image-generation-h3-generations.md
    for model in ("MiniMax-H3-Image", "MiniMax-H3-Image-Highspeed"):
        what = {
            "required": ["prompt"],
            "properties": {
                "prompt": text(),
                "n": whole(1, 10),
                "aspect_ratio": among("1:1", "3:2", "2:3", "16:9", "9:16"),
                "images": {"type": "array", "maxItems": 16, "items": {"type": "object"}},
            },
        }
        yield entry("minimax", model, ["image"], "images/generations", what)
    # https://docs.z.ai/api-reference/image/generate-image-async.md
    what = {
        "required": ["prompt"],
        "properties": {
            "prompt": text(),
            "size": among("1280x1280", "1568x1056", "1056x1568", "1728x960", "960x1728"),
        },
    }
    yield entry("zai", "glm-image", ["image"], "async/images/generations", what)
    # https://docs.z.ai/api-reference/video/generate-video.md
    what = {
        "required": ["prompt"],
        "properties": {
            "prompt": text(512),
            "size": among("1280x720", "720x1280", "1024x1024"),
            "duration": {"type": "integer", "enum": [5, 10]},
            "image_url": {"type": "array", "maxItems": 1, "items": {"type": "string"}},
        },
    }
    yield entry("zai", "cogvideox-3", ["video"], "videos/generations", what)


entries = [*runway(), *elevenlabs(), *bfl(), *written()]
lines = ",\n".join(json.dumps(e, ensure_ascii=False, separators=(",", ":")) for e in entries)
OUT.write_text(f"[\n{lines}\n]\n")
print(f"{len(entries)} models in {OUT.relative_to(OUT.parents[4])}")

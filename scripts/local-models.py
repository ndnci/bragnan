#!/usr/bin/env python3
# cspell:ignore stablediffusion sglang rfdetr longcat kimodocpp whisperx voxcpm usecases timestral starcoder soundgeneration silero sentencetransformers rfilename rerankers polyform parler nvfp nemo mmproj localvqe kokoros gemxcpp dreamshaper devstral avatarforcing audioldm amlr ablit
"""Writes crates/local-models/catalog.json: the models the optional local models service can run
(ADR-0087), from the model index of the LocalAI version the install uses.

The size of each file is asked of Hugging Face (its public API, no key; about 10 minutes the first
time, because it limits how often it answers) and kept in a cache, so a second run is immediate.
Nothing else is downloaded. Needs PyYAML.

    python3 scripts/local-models.py                  # the version of crates/local-models/localai.txt
    python3 scripts/local-models.py --cache <file>   # keeps the sizes there between runs
"""

import argparse
import concurrent.futures
import json
import pathlib
import re
import sys
import time
import urllib.error
import urllib.request
from urllib.parse import quote, unquote, urljoin

import yaml

HOME = pathlib.Path(__file__).resolve().parent.parent / "crates/local-models"
AGENT = {"User-Agent": "model-catalog/1.0"}

# The uses Bragnan has (crates/providers/src/media/uses), from those LocalAI names.
USES = {
    "chat": "chat",
    "completion": "chat",
    "vision": "vision",
    "embeddings": "embedding",
    "tts": "speech",
    "transcript": "transcription",
    "image": "image",
    "video": "video",
}
# What each shared configuration of the index is for, when the entry itself does not say.
TEMPLATES = {
    "speech": ("piper", "kokoro", "kokoros", "sherpa-onnx-tts", "supertonic", "pocket-tts", "parler-tts"),
    "transcription": ("whisper-base", "sherpa-onnx-asr"),
    "image": ("flux", "flux-ggml", "sd-ggml", "qwen-image", "dreamshaper", "stablediffusion3", "z-image-ggml"),
    "video": ("ltx-ggml", "wan-ggml"),
    "sound": ("audioldm2",),
    "embedding": ("sentencetransformers", "bge-m3-colbert"),
    # Nothing in Bragnan uses these.
    None: ("kimodocpp", "ced", "trellis2cpp", "sherpa-onnx-vad", "rerankers"),
}
# Engines for something Bragnan has no use for: detection, depth, motion, forecasts, faces...
UNUSED = {
    "depth-anything", "kimodocpp", "timestral-cpp", "localvqe", "silero-vad", "rfdetr", "rfdetr-cpp",
    "insightface", "face-detect", "voice-detect", "speaker-recognition", "privacy-filter", "sam3-cpp",
    "locate-anything-cpp", "pattern", "trellis2cpp", "avatarforcing-cpp",
}  # fmt: skip
NEEDS_GPU = {"vllm", "vllm-omni", "vllm-cpp", "sglang", "strata", "longcat-video", "gemxcpp"}
# Engines that come with Python and its libraries: gigabytes instead of megabytes.
HEAVY = {
    "diffusers", "vllm", "vllm-omni", "sglang", "transformers", "longcat-video", "nemo", "chatterbox",
    "fish-speech", "kokoro", "kitten-tts", "qwen-asr", "voxcpm", "whisperx", "moonshine",
}  # fmt: skip
NONCOMMERCIAL = re.compile(r"(^|[-_ ])nc([-_ ]|$)|non-?commercial|research|polyform-strict|flux-?1-dev|amlr", re.I)
UNFILTERED = re.compile(r"uncensored|ablit|heretic|unfiltered|nsfw|derestricted", re.I)
QUANT = re.compile(r"(?<![a-z0-9])((?:i?q[2-8](?:_[0-9a-z]+){0,2})|nvfp4|bf16|f16|f32|fp16|fp8|int8|int4|exl3)(?![a-z0-9])", re.I)
PARAMS = re.compile(r"(?<![a-z0-9.])(\d+x)?(\d+(?:\.\d+)?)b(?![a-z0-9])", re.I)


def fetch(url, data=None, method=None):
    request = urllib.request.Request(url, data=data, headers=AGENT, method=method)
    if data:
        request.add_header("Content-Type", "application/json")
    return urllib.request.urlopen(request, timeout=60)


def on_hub(uri):
    """(repository, path, version) of a file on Hugging Face."""
    if m := re.match(r"huggingface://([^/]+/[^/]+)/(.+?)(?:@([^/]*))?$", uri):
        return m[1], unquote(m[2]), m[3] or "main"
    if m := re.match(r"https://huggingface\.co/([^/]+/[^/]+)/resolve/([^/]+)/([^?]+)", uri):
        return m[1], unquote(m[3]), m[2]
    return None


def patient(call):
    """The answer of `call`, waiting when the service says it is asked too often."""
    for _ in range(8):
        try:
            return call()
        except urllib.error.HTTPError as e:
            if e.code != 429:
                return {"!": e.code}
            # It says in how many seconds it answers again.
            left = re.search(r"t=(\d+)", e.headers.get("RateLimit") or "")
            time.sleep(int(left[1]) + 1 if left else 60)
        except (OSError, ValueError):
            time.sleep(3)
    return None


def listed(repo, version, paths):
    """The sizes of files at one version of a repository, wherever it was renamed to."""
    url = f"https://huggingface.co/api/models/{repo}/paths-info/{version}"
    body = json.dumps({"paths": sorted(paths)}).encode()
    try:
        answer = fetch(url, body)
    except urllib.error.HTTPError as e:
        # A request with a body is not sent again by itself.
        if e.code not in (307, 308):
            raise
        answer = fetch(urljoin(url, e.headers["Location"]), body)
    with answer:
        return {f["path"]: f["size"] for f in json.load(answer)}


def repo_sizes(repo, paths):
    """`paths`: the version each file is asked at. One question does for most: the current one."""
    found = listed(repo, "main", paths)
    for version in {v for p, v in paths.items() if p not in found and v != "main"}:
        found |= listed(repo, version, [p for p, v in paths.items() if v == version])
    return found


def whole_repo(repo):
    """What a model made of a whole repository downloads: its weights in one format, and the rest."""
    with fetch(f"https://huggingface.co/api/models/{quote(repo)}?blobs=true") as answer:
        files = {f["rfilename"]: f.get("size") or 0 for f in json.load(answer)["siblings"]}
    if any(n.endswith(".safetensors") for n in files):
        files = {n: s for n, s in files.items() if not re.search(r"\.(bin|pt|pth|onnx|gguf|msgpack|h5|ckpt)$", n)}
    return {"*": sum(files.values())}


def linked(uri):
    with fetch(uri, method="HEAD") as answer:
        return {"*": int(answer.headers.get("Content-Length") or 0)}


def read_sizes(models, cache_path):
    cache = json.loads(cache_path.read_text()) if cache_path and cache_path.exists() else {}
    asked = {}
    for m in models:
        for f in m.get("files") or []:
            where = on_hub(f["uri"])
            if where:
                asked.setdefault(where[0], {})[where[1]] = where[2]
            else:
                asked.setdefault(f["uri"], None)
        if not m.get("files") and (repo := whole(m)):
            asked.setdefault(f"repo:{repo}", None)

    def one(key):
        paths = asked[key]
        if paths is not None:
            return patient(lambda: repo_sizes(key, paths))
        if key.startswith("repo:"):
            return patient(lambda: whole_repo(key[5:]))
        return patient(lambda: linked(key))

    missing = [k for k, paths in asked.items() if k not in cache or (paths and not paths.keys() <= cache[k].keys() and "!" not in cache[k])]
    print(f"{len(models)} models, {len(asked)} places, {len(missing)} to ask", file=sys.stderr)
    with concurrent.futures.ThreadPoolExecutor(4) as pool:
        for n, (key, sizes) in enumerate(zip(missing, pool.map(one, missing)), 1):
            if sizes is not None:
                cache[key] = sizes
            if cache_path and (n % 50 == 0 or n == len(missing)):
                cache_path.write_text(json.dumps(cache))
                print(f"  {n}/{len(missing)}", file=sys.stderr)
    return cache


def whole(m):
    """The repository of an entry without files: its engine downloads it by itself."""
    model = ((m.get("overrides") or {}).get("parameters") or {}).get("model") or ""
    model = model.removeprefix("huggingface://").removeprefix("https://huggingface.co/")
    return model if re.fullmatch(r"[\w.-]+/[\w.-]+", model) else None


def template(m):
    return (m.get("url") or "").split("/")[-1].split("@")[0].removesuffix(".yaml")


def engine_of(m):
    return (m.get("overrides") or {}).get("backend") or m.get("backend")


def uses_of(m):
    """What Bragnan can use it for; empty when nothing."""
    engine, tags, name = engine_of(m), {str(t).lower() for t in m.get("tags") or []}, m["name"].lower()
    said = (m.get("overrides") or {}).get("known_usecases") or []
    if engine in UNUSED or "rerank" in name:
        return []
    uses = {USES[u] for u in said if u in USES}
    if "sound_generation" in said:
        music = tags & {"music", "music-generation", "text-to-music"} or re.search(r"ace-?step|yue|music|song", name)
        uses.add("music" if music else "sound")
    if not said:
        for use, names in TEMPLATES.items():
            if template(m) in names:
                return [use] if use else []
        if tags & {"text-to-video", "image-to-video", "video-generation"}:
            uses.add("video")
        elif engine in {"stablediffusion-ggml", "diffusers"} or tags & {"text-to-image", "image-generation"}:
            uses.add("image")
        elif tags & {"embedding", "embeddings"} or "embed" in name:
            uses.add("embedding")
        elif tags & {"text-to-speech", "tts"}:
            uses.add("speech")
        elif tags & {"asr", "speech-recognition", "stt", "transcription"}:
            uses.add("transcription")
        else:
            uses.add("chat")
    if "chat" in uses:
        if tags & {"vision", "multimodal"}:
            uses.add("vision")
        if tags & {"code", "coding"} or re.search(r"coder|codestral|starcoder|codellama|devstral", name):
            uses.add("code")
    else:
        uses.discard("vision")
    order = ["chat", "code", "vision", "embedding", "transcription", "speech", "image", "video", "music", "sound"]
    return [u for u in order if u in uses]


def size_of(m, sizes):
    total = 0
    if not m.get("files"):
        repo = whole(m)
        return (sizes.get(f"repo:{repo}") or {}).get("*") if repo else None
    for f in m["files"]:
        where = on_hub(f["uri"])
        known = sizes.get(where[0] if where else f["uri"]) or {}
        size = known.get(where[1] if where else "*")
        if not size:
            return None
        total += size
    return total


def about(m):
    """The first sentence of its description, in the words of whoever published it."""
    if re.search(r"\[!Note\]|\|.*\||^\W*(Hugging Face|Model Card|License)", m.get("description") or "", re.I | re.M):
        return None  # a page pasted whole: its first words say nothing
    text = re.sub(r"\[([^\]]*)\]\([^)]*\)|[*_`#>]|<[^>]+>|https?://\S+", lambda x: x[1] or "", m.get("description") or "")
    text = " ".join(text.split())
    first = re.match(r".{30,}?[.!?](?=\s|$)", text)
    text = first[0] if first else text
    return text if len(text) <= 220 else text[:219].rsplit(" ", 1)[0].rstrip(",;:") + "…"


def entry(m, sizes):
    uses = uses_of(m)
    size = size_of(m, sizes) if uses else None
    # Less than 5 MB is the page of the files, not the files.
    if not uses or not size or size < 5_000_000:
        return None
    name, engine = m["name"], engine_of(m)
    tags = {str(t).lower() for t in m.get("tags") or []}
    weights = [f["filename"].split("/")[-1] for f in m.get("files") or []]
    files = " ".join(f for f in weights if not re.search(r"mmproj|vae|clip|t5|encoder|tokenizer", f, re.I))
    quant = QUANT.search(files) or QUANT.search(name)
    params = PARAMS.search(name) or PARAMS.search(files)
    heavy_use = {"image", "video", "music", "sound"} & set(uses)
    licence = str(m.get("license") or "").strip().lower()
    page = next((u for u in m.get("urls") or [] if str(u).startswith("https://")), None)
    if not page and (repo := next((on_hub(f["uri"])[0] for f in m.get("files") or [] if on_hub(f["uri"])), whole(m))):
        page = f"https://huggingface.co/{repo}"
    out = {
        "id": name,
        "uses": uses,
        "size": size,
        "params": (params[1] or "") + params[2] + "B" if params else None,
        "quant": quant[1].upper() if quant else None,
        "license": licence or None,
        "noncommercial": bool(licence and NONCOMMERCIAL.search(licence)),
        "unfiltered": bool(UNFILTERED.search(name) or UNFILTERED.search(" ".join(tags))),
        "gpu": engine in NEEDS_GPU or ("cpu" not in tags and bool(tags & {"gpu", "cuda"}) and bool(heavy_use)),
        "heavy": engine in HEAVY,
        "page": page,
        "about": about(m) or None,
    }
    return {k: v for k, v in out.items() if v not in (None, False)}


def main():
    args = argparse.ArgumentParser()
    args.add_argument("--cache", type=pathlib.Path)
    cache = args.parse_args().cache
    version = (HOME / "localai.txt").read_text().strip()
    with fetch(f"https://raw.githubusercontent.com/mudler/LocalAI/{version}/gallery/index.yaml") as answer:
        models = yaml.load(answer, Loader=getattr(yaml, "CSafeLoader", yaml.SafeLoader))
    usable = [m for m in models if uses_of(m)]
    sizes = read_sizes(usable, cache)
    out, left = {}, {"use": len(models) - len(usable), "size": []}
    for m in usable:
        if made := entry(m, sizes):
            out.setdefault(made["id"], made)
        else:
            left["size"].append(m["name"])
    lines = ",\n".join(json.dumps(out[k], ensure_ascii=False, separators=(",", ":")) for k in sorted(out, key=str.lower))
    (HOME / "catalog.json").write_text(f'{{"localai":"{version}","models":[\n{lines}\n]}}\n')
    print(f"{len(out)} models written; {left['use']} without a use here; files not there any more: {len(left['size'])}", file=sys.stderr)
    print("  " + ", ".join(left["size"][:60]), file=sys.stderr)


main()

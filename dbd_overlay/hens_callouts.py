from __future__ import annotations

from dataclasses import dataclass
import json
import logging
from pathlib import Path
import re
from typing import Callable
from urllib.parse import quote, urljoin
from urllib.request import Request, urlopen


CALLOUTS_URL = "https://hens333.com/callouts"
IMAGE_BASE = "https://hens333.com/img/dbd/callouts/"
USER_AGENT = "DBDCompanionOverlay/0.1 (+local map importer)"
MAP_NAME_CORRECTIONS = {
    "rancid abbatioar": "Rancid Abattoir",
    "rancid abbatoir": "Rancid Abattoir",
}


@dataclass(frozen=True)
class HensMap:
    realm: str
    names: list[str]
    image: str

    @property
    def display_name(self) -> str:
        return self.names[0]

    @property
    def aliases(self) -> list[str]:
        aliases = [*self.names]
        if self.realm not in aliases:
            aliases.append(self.realm)
        realm_map_name = f"{self.realm} - {self.display_name}"
        if self.realm != self.display_name and realm_map_name not in aliases:
            aliases.append(realm_map_name)
        return aliases


@dataclass(frozen=True)
class HensImportSummary:
    downloaded: int = 0
    skipped: int = 0
    total: int = 0


def _fetch_text(url: str, timeout: int = 20) -> str:
    request = Request(url, headers={"User-Agent": USER_AGENT})
    with urlopen(request, timeout=timeout) as response:
        return response.read().decode("utf-8", errors="replace")


def _fetch_bytes(url: str, timeout: int = 30) -> bytes:
    request = Request(url, headers={"User-Agent": USER_AGENT})
    with urlopen(request, timeout=timeout) as response:
        return response.read()


def _safe_filename(value: str) -> str:
    value = re.sub(r'[<>:"/\\|?*]+', " ", value)
    value = re.sub(r"\s+", " ", value).strip()
    return value or "map"


def _name_key(value: str) -> str:
    return re.sub(r"\s+", " ", value.strip().lower())


def _correct_map_names(names: list[str]) -> list[str]:
    corrected: list[str] = []
    for name in names:
        fixed = MAP_NAME_CORRECTIONS.get(_name_key(name), name)
        if fixed not in corrected:
            corrected.append(fixed)
        if name != fixed and name not in corrected:
            corrected.append(name)
    return corrected


def _corrected_aliases(names: list[str], display_name: str) -> list[str]:
    aliases: list[str] = []
    for name in names:
        if name == display_name:
            continue
        if MAP_NAME_CORRECTIONS.get(_name_key(name)) == display_name:
            aliases.append(name)
    return aliases


def _find_matching(text: str, start: int, opening: str, closing: str) -> int:
    depth = 0
    quote_char = ""
    escaped = False
    for index in range(start, len(text)):
        char = text[index]
        if quote_char:
            if escaped:
                escaped = False
            elif char == "\\":
                escaped = True
            elif char == quote_char:
                quote_char = ""
            continue
        if char in {'"', "'"}:
            quote_char = char
        elif char == opening:
            depth += 1
        elif char == closing:
            depth -= 1
            if depth == 0:
                return index
    return -1


def _parse_js_key(text: str, index: int) -> tuple[str, int] | None:
    while index < len(text) and text[index] in " \r\n\t,":
        index += 1
    if index >= len(text) or text[index] == "}":
        return None
    if text[index] == '"':
        end = index + 1
        escaped = False
        while end < len(text):
            char = text[end]
            if escaped:
                escaped = False
            elif char == "\\":
                escaped = True
            elif char == '"':
                break
            end += 1
        if end >= len(text):
            return None
        return json.loads(text[index : end + 1]), end + 1
    match = re.match(r"[A-Za-z_$][\w$]*", text[index:])
    if not match:
        return None
    return match.group(0), index + len(match.group(0))


def _parse_flat_hens_maps(js: str) -> list[HensMap]:
    pattern = re.compile(r'\{realm:"(?P<realm>.*?)",names:\[(?P<names>.*?)\],image:"(?P<image>.*?)"\}')
    maps: list[HensMap] = []
    for match in pattern.finditer(js):
        names = _correct_map_names(json.loads(f'[{match.group("names")}]'))
        image = match.group("image")
        maps.append(HensMap(realm=match.group("realm"), names=names, image=image))
    return maps


def _parse_grouped_hens_maps(js: str) -> list[HensMap]:
    object_match = re.search(r"const\s+\w+\s*=\s*\{", js)
    if not object_match:
        return []
    object_start = object_match.end() - 1
    object_end = _find_matching(js, object_start, "{", "}")
    if object_end < 0:
        return []

    body = js[object_start + 1 : object_end]
    item_pattern = re.compile(r'\{names:\[(?P<names>.*?)\],image:"(?P<image>.*?)"\}')
    maps: list[HensMap] = []
    index = 0
    while index < len(body):
        parsed = _parse_js_key(body, index)
        if not parsed:
            break
        realm, index = parsed
        while index < len(body) and body[index].isspace():
            index += 1
        if index >= len(body) or body[index] != ":":
            break
        index += 1
        while index < len(body) and body[index].isspace():
            index += 1
        if index >= len(body) or body[index] != "[":
            break
        array_end = _find_matching(body, index, "[", "]")
        if array_end < 0:
            break
        for match in item_pattern.finditer(body[index + 1 : array_end]):
            names = _correct_map_names(json.loads(f'[{match.group("names")}]'))
            maps.append(HensMap(realm=realm, names=names, image=match.group("image")))
        index = array_end + 1
    return maps


def _parse_hens_maps(js: str) -> list[HensMap]:
    maps: list[HensMap] = []
    seen: set[str] = set()
    for item in [*_parse_grouped_hens_maps(js), *_parse_flat_hens_maps(js)]:
        if item.image in seen:
            continue
        seen.add(item.image)
        maps.append(item)
    return maps


def fetch_manifest() -> list[HensMap]:
    page = _fetch_text(CALLOUTS_URL)
    script_match = re.search(r'href="\./(_app/immutable/nodes/4\.[^"]+\.js)"', page)
    if not script_match:
        script_match = re.search(r'import\("\./(_app/immutable/nodes/4\.[^"]+\.js)"\)', page)
    if not script_match:
        raise RuntimeError("Could not locate Hens callouts page bundle")
    script_url = urljoin(CALLOUTS_URL, script_match.group(1))
    maps = _parse_hens_maps(_fetch_text(script_url))
    if not maps:
        raise RuntimeError("Could not parse Hens callouts map manifest")
    return maps


def import_hens_callouts(
    maps_root: Path,
    logger: logging.Logger,
    progress: Callable[[str], None] | None = None,
    *,
    force: bool = False,
) -> HensImportSummary:
    manifest = fetch_manifest()
    target_root = maps_root / "Hens Callouts"
    target_root.mkdir(parents=True, exist_ok=True)

    downloaded = 0
    skipped = 0
    for item in manifest:
        source_url = urljoin(IMAGE_BASE, quote(item.image, safe="/"))
        suffix = Path(item.image).suffix or ".webp"
        target_dir = target_root / _safe_filename(item.realm)
        target_dir.mkdir(parents=True, exist_ok=True)
        target = target_dir / f"{_safe_filename(item.display_name)}{suffix}"
        metadata = target.with_name(f"{target.name}.json")
        legacy_targets = [
            target_dir / f"{_safe_filename(alias)}{suffix}"
            for alias in _corrected_aliases(item.names, item.display_name)
        ]
        if not target.exists():
            for legacy_target in legacy_targets:
                legacy_metadata = legacy_target.with_name(f"{legacy_target.name}.json")
                if legacy_target.exists():
                    legacy_target.replace(target)
                    if legacy_metadata.exists():
                        legacy_metadata.replace(metadata)
                    logger.info("Renamed cached Hens callout map: %s -> %s", legacy_target.stem, item.display_name)
                    break
        for legacy_target in legacy_targets:
            legacy_metadata = legacy_target.with_name(f"{legacy_target.name}.json")
            if legacy_target.exists() and legacy_target != target:
                legacy_target.unlink()
            if legacy_metadata.exists() and legacy_metadata != metadata:
                legacy_metadata.unlink()
        cached = target.exists() and metadata.exists() and not force

        if cached:
            skipped += 1
            if progress:
                progress(f"Cached {item.display_name}")
        else:
            if progress:
                progress(f"Downloading {item.display_name}")
            data = _fetch_bytes(source_url)
            target.write_bytes(data)
            downloaded += 1
            logger.info("Downloaded Hens callout map: %s", item.display_name)

        metadata.write_text(
            json.dumps(
                {
                    "name": item.display_name,
                    "aliases": item.aliases,
                    "realm": item.realm,
                    "source": CALLOUTS_URL,
                    "source_image": item.image,
                    "source_url": source_url,
                    "credit": "Images made by Lethia; Hens callouts page modified by Zexov from the original build by Broosley and Evo.",
                },
                indent=2,
                ensure_ascii=False,
            ),
            encoding="utf-8",
        )

    cache_path = target_root / "hens_manifest_cache.json"
    cache_path.write_text(
        json.dumps(
            {
                "source": CALLOUTS_URL,
                "image_base": IMAGE_BASE,
                "maps": [
                    {"realm": item.realm, "names": item.names, "image": item.image}
                    for item in manifest
                ],
            },
            indent=2,
            ensure_ascii=False,
        ),
        encoding="utf-8",
    )
    return HensImportSummary(downloaded=downloaded, skipped=skipped, total=len(manifest))


def main() -> int:
    import logging

    logging.basicConfig(level=logging.INFO, format="%(message)s")
    logger = logging.getLogger("hens_callouts_import")
    summary = import_hens_callouts(Path.cwd() / "Maps", logger, lambda message: logger.info(message))
    logger.info(
        "Hens callout cache update complete: %s downloaded, %s cached, %s total",
        summary.downloaded,
        summary.skipped,
        summary.total,
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

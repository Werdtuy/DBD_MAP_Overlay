from __future__ import annotations

from dataclasses import dataclass
from difflib import SequenceMatcher
import logging
from queue import Empty, Queue
import threading
import time
from typing import Callable
import unicodedata

from PIL import Image, ImageChops, ImageStat

from .config import AppConfig
from .focus import FocusGate
from .maps import MapAsset, MapLibrary
from .ocr_region import active_ocr_region

try:
    import mss
except Exception:  # pragma: no cover - optional dependency
    mss = None

try:
    import pytesseract
except Exception:  # pragma: no cover - optional dependency
    pytesseract = None


@dataclass
class DetectionResult:
    map_name: str
    confidence: float
    source: str
    raw_text: str = ""


def _clean(value: str) -> str:
    if "Ã" in value or "Â" in value:
        try:
            value = value.encode("latin1").decode("utf-8")
        except UnicodeError:
            pass
    value = unicodedata.normalize("NFKD", value)
    value = "".join(ch for ch in value if not unicodedata.combining(ch))
    value = value.replace("|", "I")
    tokens = "".join(ch.lower() for ch in value if ch.isalnum() or ch.isspace()).split()
    token_fixes = {"lrys": "lerys", "mem": "memorial"}
    tokens = [token_fixes.get(token, token) for token in tokens]
    return " ".join(tokens)


def _tokens(value: str) -> set[str]:
    return {token for token in _clean(value).split() if len(token) >= 3}


def _candidate_score(cleaned_text: str, candidate: str, asset_name: str) -> float:
    cleaned_candidate = _clean(candidate)
    cleaned_name = _clean(asset_name)
    if not cleaned_candidate:
        return 0.0

    if cleaned_candidate in cleaned_text:
        score = SequenceMatcher(None, cleaned_text, cleaned_candidate).ratio()
        if cleaned_candidate == cleaned_name:
            return max(score, 0.99)
        if cleaned_name and cleaned_name in cleaned_candidate:
            return max(score, 0.985)
        return max(score, 0.82)

    text_tokens = set(cleaned_text.split())
    candidate_tokens = _tokens(candidate)
    name_tokens = _tokens(asset_name)
    shared_tokens = text_tokens & candidate_tokens
    if not shared_tokens:
        return 0.0

    score = SequenceMatcher(None, cleaned_text, cleaned_candidate).ratio()
    if shared_tokens & name_tokens:
        return score
    return min(score, 0.7)


class DetectionWorker:
    def __init__(
        self,
        config: AppConfig,
        library: MapLibrary,
        focus_gate: FocusGate,
        logger: logging.Logger,
        on_detected: Callable[[DetectionResult], None],
    ) -> None:
        self.config = config
        self.library = library
        self.focus_gate = focus_gate
        self.logger = logger
        self.on_detected = on_detected
        self.results: Queue[DetectionResult] = Queue()
        self._stop = threading.Event()
        self._thread: threading.Thread | None = None
        self._last_name = ""
        self._missing_ocr_warned = False

    def start(self) -> None:
        if self._thread and self._thread.is_alive():
            return
        self._stop.clear()
        self._thread = threading.Thread(target=self._run, name="OCRDetectionWorker", daemon=True)
        self._thread.start()

    def stop(self) -> None:
        self._stop.set()
        if self._thread and self._thread.is_alive():
            self._thread.join(timeout=1.5)

    def poll(self) -> DetectionResult | None:
        try:
            return self.results.get_nowait()
        except Empty:
            return None

    def test_once(self, *, include_unmatched: bool = True) -> DetectionResult | None:
        if not mss:
            self.logger.warning("mss is not installed; OCR test unavailable")
            return None
        screenshot = self._capture_region()
        if screenshot is None:
            return None
        return self._detect_from_image(screenshot, include_unmatched=include_unmatched)

    def _run(self) -> None:
        if not mss:
            self.logger.warning("mss is not installed; automatic detection disabled")
            return
        self.logger.info("Detection worker started")
        while not self._stop.is_set():
            interval = max(100, self.config.detection.scan_interval_ms) / 1000
            if not self.config.detection.enabled:
                time.sleep(interval)
                continue
            if not self.focus_gate.is_game_focused():
                time.sleep(max(interval, 0.5))
                continue
            screenshot = self._capture_region()
            if screenshot:
                result = self._detect_from_image(screenshot, include_unmatched=False)
                if result and result.map_name and result.map_name != self._last_name:
                    self._last_name = result.map_name
                    self.results.put(result)
            time.sleep(interval if not self.config.detection.performance_mode else max(interval, 0.35))
        self.logger.info("Detection worker stopped")

    def _capture_region(self) -> Image.Image | None:
        left, top, width, height = active_ocr_region(self.config)
        try:
            with mss.mss() as sct:
                raw = sct.grab({"left": left, "top": top, "width": width, "height": height})
                return Image.frombytes("RGB", raw.size, raw.bgra, "raw", "BGRX")
        except Exception as exc:
            self.logger.debug("Screen capture failed: %s", exc)
            return None

    def _detect_from_image(self, image: Image.Image, *, include_unmatched: bool = False) -> DetectionResult | None:
        result = self._ocr_match(image, include_unmatched=include_unmatched)
        if result:
            return result
        if self.config.detection.fallback_template_matching:
            return self._template_match(image)
        return None

    def _ocr_match(self, image: Image.Image, *, include_unmatched: bool = False) -> DetectionResult | None:
        if not pytesseract:
            if not self._missing_ocr_warned:
                self.logger.warning("pytesseract is not installed; OCR unavailable")
                self._missing_ocr_warned = True
            return None
        if self.config.detection.tesseract_cmd:
            pytesseract.pytesseract.tesseract_cmd = self.config.detection.tesseract_cmd

        try:
            prepared = image.convert("L")
            raw_text = pytesseract.image_to_string(prepared, config="--psm 6").strip()
        except Exception as exc:
            self.logger.debug("OCR failed: %s", exc)
            return None

        cleaned = _clean(raw_text)
        if not cleaned:
            return None

        best_name = ""
        best_score = 0.0
        for asset in self.library.all_assets():
            candidates = asset.aliases or [asset.name]
            for candidate in candidates:
                score = _candidate_score(cleaned, candidate, asset.name)
                if score > best_score:
                    best_name = asset.name
                    best_score = score

        if best_score >= self.config.detection.confidence_threshold:
            self.logger.info("OCR detected %s (%.0f%%) from '%s'", best_name, best_score * 100, raw_text)
            return DetectionResult(best_name, best_score, "ocr", raw_text)
        self.logger.debug("OCR text below threshold: '%s' (%.0f%%)", raw_text, best_score * 100)
        if include_unmatched:
            return DetectionResult("", best_score, "ocr", raw_text)
        return None

    def _template_match(self, image: Image.Image) -> DetectionResult | None:
        best_asset: MapAsset | None = None
        best_score = 0.0
        probe = image.resize((96, 96)).convert("L")
        for asset in self.library.all_assets():
            try:
                candidate = Image.open(asset.path).resize((96, 96)).convert("L")
                diff = ImageChops.difference(probe, candidate)
                stat = ImageStat.Stat(diff)
                score = 1.0 - (stat.mean[0] / 255.0)
            except Exception:
                continue
            if score > best_score:
                best_asset = asset
                best_score = score

        if best_asset and best_score >= self.config.detection.template_threshold:
            self.logger.info("Template matched %s (%.0f%%)", best_asset.name, best_score * 100)
            return DetectionResult(best_asset.name, best_score, "template")
        return None

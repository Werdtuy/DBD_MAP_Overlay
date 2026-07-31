from __future__ import annotations

from .config import AppConfig
from .focus import Monitor, get_monitors


def _selected_monitor(config: AppConfig, monitors: list[Monitor]) -> Monitor:
    monitor_index = min(max(config.overlay.monitor_index, 0), len(monitors) - 1)
    return monitors[monitor_index]


def _monitor_containing_region(region: list[int], monitors: list[Monitor]) -> Monitor | None:
    left, top, width, height = region
    center_x = left + width // 2
    center_y = top + height // 2
    for monitor in monitors:
        if monitor.x <= center_x < monitor.x + monitor.width and monitor.y <= center_y < monitor.y + monitor.height:
            return monitor
    return None


def lock_region_to_selected_monitor(config: AppConfig, region: list[int]) -> list[int]:
    if len(region) < 4:
        return [0, 0, 1, 1]

    monitors = get_monitors()
    target = _selected_monitor(config, monitors)
    left, top, width, height = [int(value) for value in region[:4]]
    width = max(1, min(width, target.width))
    height = max(1, min(height, target.height))
    source = _monitor_containing_region([left, top, width, height], monitors)

    if source and source != target:
        rel_x = (left - source.x) / max(1, source.width - width)
        rel_y = (top - source.y) / max(1, source.height - height)
        left = target.x + round(rel_x * max(0, target.width - width))
        top = target.y + round(rel_y * max(0, target.height - height))

    left = max(target.x, min(left, target.x + target.width - width))
    top = max(target.y, min(top, target.y + target.height - height))
    return [left, top, width, height]


def compute_auto_ocr_region(config: AppConfig) -> list[int]:
    monitors = get_monitors()
    monitor = _selected_monitor(config, monitors)

    width = max(260, int(monitor.width * config.detection.auto_region_width_ratio))
    height = max(58, int(monitor.height * config.detection.auto_region_height_ratio))
    center_x = monitor.x + monitor.width // 2
    top = monitor.y + int(monitor.height * config.detection.auto_region_top_ratio)
    left = center_x - width // 2

    left = max(monitor.x, min(left, monitor.x + monitor.width - width))
    top = max(monitor.y, min(top, monitor.y + monitor.height - height))
    return [left, top, width, height]


def active_ocr_region(config: AppConfig) -> list[int]:
    if config.detection.auto_ocr_region:
        return compute_auto_ocr_region(config)
    if len(config.detection.ocr_region) < 4:
        return [0, 0, 1, 1]
    left, top, width, height = [int(value) for value in config.detection.ocr_region[:4]]
    return lock_region_to_selected_monitor(config, [left, top, max(1, width), max(1, height)])

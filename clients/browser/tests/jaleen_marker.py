"""Read the Jaleen marker from both native map projections at the same tick."""

from pathlib import Path
from tempfile import TemporaryDirectory

from original_assets import read_minimap, read_world_map
from original_bridge import LIBRARY, NEUTRAL, Native


def marker_phases(packages, menu_cache):
    def marker(view):
        row = next(row for row in view['entities'] if row['subject_entity_index'] == 86)
        return {key: row[key] for key in ('tick', 'subject_entity_index', 'x', 'y', 'visible', 'kind', 'help_selector')}

    with TemporaryDirectory() as profile:
        native = Native(LIBRARY, packages, Path(profile), start_at_title=True)
        try:
            native.open_campaign_map()
            native.campaign_menu('unlock_all_missions')
            native.campaign_menu('select_mission', 'level.magic_carpet_2.jaleen')
            native.campaign_menu('start_mission')
            native.open_pending()
            native.language_cache = menu_cache / 'language'
            native.bind_language(native.handle)
            native.identity_value = native.identity()

            phases = []
            for _ in range(12):
                _, generation, tick = native.counters()
                args = (native.lib, native.handle.value, generation, tick)
                _, _, full = read_world_map(*args)
                phases.append({'tick': tick, 'full': marker(full), 'corner': marker(read_minimap(*args))})
                native.step(NEUTRAL)
            return phases
        finally:
            native.close()

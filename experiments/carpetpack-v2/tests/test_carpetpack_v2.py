import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest

import numpy as np

HERE = Path(__file__).resolve().parents[1]
ROOT = HERE.parents[1]
spec = importlib.util.spec_from_file_location('carpetpack', HERE / 'build_carpetpack_v2.py')
builder = importlib.util.module_from_spec(spec)
spec.loader.exec_module(builder)


def validate(root):
    pack = json.loads((root / 'pack.json').read_text())
    assert set(pack) <= {'schema', 'id', 'name', 'version', 'author', 'game_id', 'banks', 'assets'}
    assert pack['schema'] == 'carpet-visual-pack/v2' and pack['id'].strip() and pack['name'].strip()
    names = {'terrain': {'BLOCK32', 'BL32N0-0', 'BL32F0-0', 'BL32C0-0'}, 'sky': {'SKYD0-0', 'SKYN0-0'}, 'tmap': {'TMAPS0-0', 'TMAPS1-0', 'TMAPS2-0'}, 'hud': None, 'menu': None}
    assert set(pack.get('banks', {})) <= set(names)
    for category, banks in pack.get('banks', {}).items():
        for name, layers in banks.items():
            assert name and (names[category] is None or name in names[category])
            assert set(layers) <= {'indexed', 'albedo', 'normal_height', 'pbr_emissive', 'emissive', 'voxels'}
            for kind, layer in layers.items():
                assert set(layer) == ({'path', 'sha256', 'tile_size'} if kind == 'indexed' else {'path', 'sha256'})
                if kind == 'indexed': assert layer['tile_size'] in (64, 128, 256)
                path = Path(layer['path']); assert not path.is_absolute() and all(x not in ('..', '.') for x in path.parts)
                assert hashlib.sha256((root / path).read_bytes()).hexdigest() == layer['sha256']
    for slot, path in pack.get('assets', {}).items():
        assert slot and (root / path).is_file() and not Path(path).is_absolute() and '..' not in Path(path).parts
    return pack


class VisualPackTests(unittest.TestCase):
    def test_scale2x_and_salt_roundtrip(self):
        image = np.array([[1, 2, 2], [1, 1, 2], [1, 1, 1]], dtype=np.uint8)
        self.assertEqual(builder.scale4(image).shape, (12, 12))
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            builder.build_salt_meadow(root)
            pack = validate(root)
            self.assertEqual(pack['game_id'], 'game.sample_authored_demo')
            self.assertIn('presentation.creature.goat.sprite', pack['assets'])

    def test_synthetic_mc2_roundtrip(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp); cache = base / 'cache'; out = base / 'pack'
            for n, (terrain, sky, tmap) in enumerate(builder.BANKS.values()):
                env = cache / 'campaign' / str(n) / 'environment'
                (env / 'materials').mkdir(parents=True)
                (env / 'atlas').write_bytes(bytes([n+1]) * (256*608))
                (env / 'palette').write_bytes(bytes(range(256))*3)
                (env / 'frame').write_bytes(b'\x00\x00\x02\x00\x02\x00\x01\x02\x03\x04')
                if sky: (env / 'sky').write_bytes(bytes([n+1])*65536)
                desc = {'profile': {'blocks': terrain}, 'blocks': {'tile_size': 32, 'tile_count': 152, 'width': 256, 'height': 608, 'atlas_path': 'atlas'},
                        'palette': {'rgb8_path': 'palette'}, 'sky': {'path': 'sky'} if sky else None,
                        'tmaps': {'textures': [{'index': 0, 'width': 2, 'height': 2, 'animated': False, 'frame_count': 1, 'decoded_payload_path': 'frame'}]}}
                (env / 'materials/descriptor.json').write_text(json.dumps(desc))
            builder.build(cache, out, 'upscaled', list(builder.BANKS), None)
            pack = validate(out)
            self.assertEqual(len(pack['banks']['terrain']), 4)
            self.assertEqual(len(pack['banks']['sky']), 2)
            self.assertEqual(len(pack['banks']['tmap']), 3)
            data = (out / pack['banks']['terrain']['BLOCK32']['indexed']['path']).read_bytes()
            self.assertEqual(len(data), 152*128*128)
            refs = base / 'refs'
            builder.build(cache, refs, 'references', ['day'], None)
            for path in refs.glob('*-ref.png'):
                (refs / path.name.replace('-ref.png', '-gen.png')).write_bytes(path.read_bytes())
            painted = base / 'painted'
            builder.build(cache, painted, 'repainted', ['day'], refs)
            result = validate(painted)
            layers = result['banks']['terrain']['BLOCK32']
            self.assertTrue({'indexed', 'albedo', 'normal_height', 'emissive'} <= set(layers))
            self.assertEqual(len((painted / layers['indexed']['path']).read_bytes()), 152*128*128)
            self.assertTrue((painted / 'qa.json').is_file())
            self.assertTrue({'indexed', 'albedo', 'normal_height', 'emissive'} <= set(result['banks']['tmap']['TMAPS0-0']))
            self.assertTrue((painted / 'tmap/TMAPS0-0/indexed.png').is_file())
            # Partial repaints (terrain + sky painted, sprite sheets absent) fall back cleanly to 4x Scale2x sprites.
            for sprite_gen in refs.glob('day-sprites-*-gen.png'):
                sprite_gen.unlink()
            partial = base / 'painted-partial'
            builder.build(cache, partial, 'repainted', ['day'], refs)
            partial_result = validate(partial)
            self.assertTrue({'indexed', 'albedo', 'normal_height', 'emissive'} <= set(partial_result['banks']['tmap']['TMAPS0-0']))
            damaged = painted / layers['indexed']['path']
            damaged.write_bytes(b'corrupt')
            with self.assertRaises(AssertionError): validate(painted)

    def test_installed_owner_caches(self):
        cache = ROOT / 'private/installed/mc2'
        if not cache.is_dir(): self.skipTest('installed owner cache unavailable')
        with tempfile.TemporaryDirectory(dir='/tmp') as tmp:
            root = Path(tmp)
            builder.build(cache, root, 'upscaled', list(builder.BANKS), None)
            pack = validate(root)
            self.assertEqual(set(pack['banks']['terrain']), {v[0] for v in builder.BANKS.values()})
            self.assertEqual(set(pack['banks']['sky']), {'SKYD0-0', 'SKYN0-0'})
            self.assertEqual(set(pack['banks']['tmap']), {'TMAPS0-0', 'TMAPS1-0', 'TMAPS2-0'})

if __name__ == '__main__': unittest.main()

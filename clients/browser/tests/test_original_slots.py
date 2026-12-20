"""Unit tests for 8-slot named campaign saves."""
from __future__ import annotations

import tempfile
import unittest
from pathlib import Path

from original_slots import MAX_NAME_LENGTH, SLOT_COUNT, NamedSaveSlots, sanitize_slot_name


class NamedSaveSlotsTest(unittest.TestCase):
    def test_save_list_load_and_overwrite_slots(self):
        with tempfile.TemporaryDirectory() as tmp:
            slots = NamedSaveSlots(Path(tmp) / 'slots')
            initial = slots.list_slots()
            self.assertEqual(len(initial), SLOT_COUNT)
            self.assertTrue(all(not row['occupied'] for row in initial))
            with self.assertRaises(ValueError):
                slots.load(0)

            entry = slots.save(2, '  Payahandra Vaults  ', b'{"save":1}', level_id='mc2.level2', phase='playing')
            self.assertEqual(entry['slot'], 2)
            self.assertEqual(entry['name'], 'Payahandra Vaults')
            self.assertTrue(entry['occupied'])
            self.assertEqual(slots.load(2), b'{"save":1}')

            listed = slots.list_slots()
            self.assertTrue(listed[2]['occupied'])
            self.assertEqual(listed[2]['name'], 'Payahandra Vaults')
            self.assertEqual(listed[2]['level_id'], 'mc2.level2')
            self.assertFalse(listed[0]['occupied'])

            # Empty name defaults to Slot N; overwrite replaces bytes atomically.
            slots.save(2, '   ', b'{"save":2}', level_id='mc2.level3', phase='mission_select')
            self.assertEqual(slots.load(2), b'{"save":2}')
            self.assertEqual(slots.list_slots()[2]['name'], 'Slot 3')

    def test_validation_rejects_bad_slot_names_and_indices(self):
        with tempfile.TemporaryDirectory() as tmp:
            slots = NamedSaveSlots(Path(tmp) / 'slots')
            for bad in (-1, SLOT_COUNT, '0', True, None):
                with self.assertRaises(ValueError):
                    slots.save(bad, 'Test', b'x')
                with self.assertRaises(ValueError):
                    slots.load(bad)
            with self.assertRaises(ValueError):
                slots.save(0, 'x' * (MAX_NAME_LENGTH + 1), b'x')
            with self.assertRaises(ValueError):
                slots.save(0, 'EmptyPayload', b'')
            self.assertEqual(sanitize_slot_name('Hi\x00\nThere', 0), 'HiThere')


if __name__ == '__main__':
    unittest.main()

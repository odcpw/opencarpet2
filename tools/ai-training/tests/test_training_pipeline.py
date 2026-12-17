import importlib.util
import os
from pathlib import Path
import unittest
import numpy as np

ROOT = Path(__file__).resolve().parents[3]
spec = importlib.util.spec_from_file_location('carpet_training', ROOT / 'tools/ai-training/train_carpet_ai.py')
training = importlib.util.module_from_spec(spec)
spec.loader.exec_module(training)


class TrainingPipelineTests(unittest.TestCase):
    def test_quantization_q16(self):
        weights = np.array([[1.0, -1.0], [0.5, 0.0]], dtype=np.float32)
        bias = np.array([0.25, -0.5], dtype=np.float32)
        result = training.quantize_layer(weights, bias, 1 / 127, 1 / 127)
        self.assertEqual(result['weights'], [127, -127, 64, 0])
        self.assertEqual(result['bias'], [4032, -8064])
        self.assertEqual(result['scale_q16'], round(65536 / 127))
        accumulator = 127 * 10 + (-127) * 2 + result['bias'][0]
        self.assertEqual((accumulator * result['scale_q16']) >> 16, 39)

    def test_server_binary_frames(self):
        server = Path(os.environ.get('SIM_ENV_SERVER', ROOT / 'target/debug/sim_env_server'))
        if not server.exists():
            self.skipTest('build with cargo build -p sim-env --bin sim_env_server --locked')
        client = training.EnvClient(str(server), 2, 2, 'aggressive-duelist', max_ticks=2)
        try:
            obs, mask = client.reset([(0, 11), (1, 12)])
            self.assertEqual(obs.shape, (2, 2, training.OBS))
            self.assertEqual(mask.shape, (2, 2, training.LOGITS))
            actions = client.teacher()
            self.assertEqual(actions.shape, (2, 2, 7))
            _, _, rewards, dones = client.step(actions)
            self.assertEqual(rewards.shape, (2, 2))
            self.assertTrue(np.all(dones == 1))
            reset, _ = client.reset([(0, 11)])
            np.testing.assert_array_equal(reset[0], obs[0])
        finally:
            client.close()


if __name__ == '__main__':
    unittest.main()

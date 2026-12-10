import importlib.util
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location("api_compat", Path(__file__).with_name("api-compat.py"))
api = importlib.util.module_from_spec(spec)
spec.loader.exec_module(api)

class Compatibility(unittest.TestCase):
    def test_removal(self):
        self.assertTrue(api.differences({"int": {"abs": None}}, {"int": {}}))

    def test_signature_change(self):
        self.assertTrue(api.differences({"int": {"abs": {"returns": "int"}}}, {"int": {"abs": {"returns": "float"}}}))

    def test_addition(self):
        self.assertEqual(api.differences({"int": {"abs": None}}, {"int": {"abs": {"returns": "int"}, "new": None}}), [])

if __name__ == "__main__":
    unittest.main()

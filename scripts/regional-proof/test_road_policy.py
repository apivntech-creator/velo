"""No network or map data required. Run with the importer dependency installed."""
import unittest
from build_roads import restriction_mask, roadpolicy


class Policies(unittest.TestCase):
    def test_vehicle_turns(self):
        relation = {"type": "restriction", "restriction": "no_left_turn"}
        self.assertEqual(restriction_mask(relation), 4)
        self.assertEqual(restriction_mask(dict(relation, except_="bicycle")), 4)
        self.assertEqual(restriction_mask({**relation, "except": "psv;bicycle"}), 0)
        self.assertEqual(restriction_mask({**relation, "except": "bicyle"}), 4)
        self.assertEqual(restriction_mask({**relation, "restriction:foot": "only_right_turn"}), 5)
        self.assertEqual(restriction_mask({"type": "restriction", "restriction:conditional": "no_left_turn @ (Mo)"}), 4)
        self.assertEqual(restriction_mask({"type": "restriction", "restriction:bicycle:conditional": "no_left_turn @ (Mo)"}), 5)

    def test_roads(self):
        basic = {"highway": "residential"}
        for extra in [{"access": "private"}, {"bicycle": "unknown"}, {"motorroad": "yes"},
                      {"access:conditional": "private @ (Mo)"}, {"foot:conditional": "yes @ (Tu)"}]:
            self.assertIsInstance(roadpolicy({**basic, **extra}), str)
        self.assertEqual(roadpolicy({**basic, "oneway": "yes"})[:2], (5, 1))
        self.assertEqual(roadpolicy({**basic, "oneway": "yes", "oneway:motorcycle": "no"})[:2], (5, 1))
        self.assertEqual(roadpolicy({**basic, "oneway": "yes", "oneway:bicycle": "no"})[:2], (5, 5))
        self.assertEqual(roadpolicy({**basic, "bicycle": "no", "motorcar:conditional": "yes @ (Mo)"})[:2], (1, 1))
        self.assertEqual(roadpolicy({"highway": "steps", "bicycle": "yes"})[:2], (1, 1))


if __name__ == "__main__":
    unittest.main()

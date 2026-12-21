import unittest

from updater import parse_release


class UpdateTests(unittest.TestCase):
    def test_windows_asset_requires_digest_and_official_location(self):
        payload = {"tag_name": "v2.0.0", "assets": [{"name": "Notype-Windows.exe", "size": 10,
                   "digest": "sha256:" + "a" * 64, "browser_download_url":
                   "https://github.com/nishant-Tiwari24/notype/releases/download/v2.0.0/Notype-Windows.exe"}]}
        release = parse_release(payload, "1.0.0")
        self.assertTrue(release.available)
        self.assertEqual(release.digest, "a" * 64)
        payload["assets"][0]["digest"] = ""
        self.assertFalse(parse_release(payload, "1.0.0").download)
        self.assertFalse(parse_release(payload, "2.0.0").available)


if __name__ == "__main__":
    unittest.main()

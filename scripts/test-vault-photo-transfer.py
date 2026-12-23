"""A retired automatic migration must leave staged media for explicit scans."""
import hashlib
import importlib.util
import os
from pathlib import Path
import time
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("photos", Path(__file__).with_name("test-photos.py"))
photos = importlib.util.module_from_spec(spec)
spec.loader.exec_module(photos)

class VaultPhoto(photos.Photos):
    def test_manual_staging(self):
        fixtures = Path(__file__).resolve().parents[1] / "tests" / "fixtures"
        photo = (fixtures / "photos-live.jpg").read_bytes()
        movie = (fixtures / "photos-live.mov").read_bytes()
        self.stop()
        data = self.core / "Data"
        control = data / (".vault-photos-" + hashlib.sha256(movie).hexdigest())
        staged = control / "batch-00001"
        staged.mkdir(parents=True)
        (staged / "a.jpg").write_bytes(photo)
        (staged / "b.mov").write_bytes(movie)
        (control / "batch-00001.ready").write_text("1")
        with patch.dict(os.environ, HEARTH_VAULT_PHOTO_IMPORT=control.name.removeprefix(".vault-photos-")):
            self.start()
            time.sleep(.25)
            self.assertTrue(staged.is_dir())
            self.assertFalse((control / "plan.json").exists())
            self.assertFalse(any(i["title"]=="Mobile Vault migration" for i in self.api("operations")["items"]))
            destination=data/"Photos"/"From Mobile Vault"
            destination.mkdir(parents=True)
            staged.rename(destination/"batch-00001")
            self.photos("scan",{"folder":"From Mobile Vault"})
            for _ in range(200):
                status=self.photos("scan-status")
                if not status.get("active"):break
                time.sleep(.05)
            self.assertEqual(status.get("added"),2,status)
            self.assertEqual(status.get("failed"),0,status)
            self.assertFalse(destination.exists())

if __name__ == "__main__":
    unittest.main()

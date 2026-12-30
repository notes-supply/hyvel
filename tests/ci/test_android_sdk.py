import tempfile
import unittest
from pathlib import Path

from tools.ci import android_sdk


class AndroidSdkTest(unittest.TestCase):
    def test_platform_job_never_requires_the_ndk_or_cmake(self):
        with tempfile.TemporaryDirectory() as folder:
            sdk = Path(folder)
            self.assertEqual(android_sdk.missing(sdk, False), list(android_sdk.PLATFORM))
            for package in android_sdk.PLATFORM:
                path = sdk.joinpath(*package.split(";"))
                path.mkdir(parents=True)
                (path / "source.properties").touch()
            self.assertEqual(android_sdk.missing(sdk, False), [])
            self.assertEqual(android_sdk.missing(sdk, True), list(android_sdk.NATIVE))

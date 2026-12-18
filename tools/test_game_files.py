"""Tests of game_files.py, run as it is used.

  uv run --no-project python -I tools/test_game_files.py"""
import hashlib
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

TOOL = Path(__file__).with_name("game_files.py")
BUILD = "2026-01-02-03-04-05"
GAME = {"launcher.exe": b"the game", "big": b"0123456789" * 5, "launcher_Data/a b/\u6587\u4ef6.txt": b"text", "launcher_Data/empty": b""}


class GameFiles(unittest.TestCase):
    def setUp(self) -> None:
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.game, self.out = Path(scratch.name, "game"), Path(scratch.name, "out")
        for path, data in GAME.items():
            self.put(path, data)

    def put(self, path: str, data: bytes = b"x") -> Path:
        at = self.game / path
        at.parent.mkdir(parents=True, exist_ok=True)
        at.write_bytes(data)
        return at

    def run_tool(self, *more: str, build: str = BUILD) -> subprocess.CompletedProcess[str]:
        command = [sys.executable, "-I", str(TOOL), str(self.game), build, str(self.out), *more]
        return subprocess.run(command, capture_output=True, text=True, encoding="utf-8")

    def assert_refused(self, why: str, **how: str) -> None:
        ran = self.run_tool(**how)
        self.assertNotEqual(ran.returncode, 0)
        self.assertIn(why, ran.stderr)
        self.assertFalse(self.out.exists())

    def written(self, size: int = 64 * 1024 * 1024) -> tuple[dict[str, bytes], list[bytes]]:
        """The files as the list and the chunks give them back, in order, and the chunks."""
        text = (self.out / BUILD / "files.txt").read_text(encoding="utf-8")
        first, *lines, last = text.splitlines()
        names = [line.removeprefix("chunk ") for line in lines if line.startswith("chunk ")]
        files = lines[:len(lines) - len(names)]
        self.assertEqual(first, f"bugfield-game 2 {BUILD} {size}")
        self.assertEqual(last, f"end {len(files)} {len(names)}")
        there = {p.name for p in (self.out / BUILD).iterdir()}
        self.assertEqual(there, {"files.txt", *(f"{n}.chunk" for n in names)})
        chunks = [(self.out / BUILD / f"{n}.chunk").read_bytes() for n in names]
        self.assertEqual([hashlib.sha256(c).hexdigest() for c in chunks], names)
        stream, found = b"".join(chunks), {}
        for line in files:
            digest, length, path = line.split(" ", 2)
            found[path], stream = stream[:int(length)], stream[int(length):]
            self.assertEqual(hashlib.sha256(found[path]).hexdigest(), digest)
        self.assertEqual(stream, b"", "nothing after the last file")
        return found, chunks

    def listed(self) -> set[str]:
        return set(self.written()[0])

    def test_the_chunks_give_every_file_back_with_the_executable_last(self) -> None:
        total = sum(len(d) for d in GAME.values())
        for size in (1, 7, 50, total - 1, total, total + 1):
            with self.subTest(size):
                ran = self.run_tool("--chunk-size", str(size))
                self.assertEqual(ran.returncode, 0, ran.stderr)
                files, chunks = self.written(size)
                self.assertEqual(files, GAME)
                self.assertEqual(list(files)[-1], "launcher.exe")
                self.assertEqual({len(c) for c in chunks[:-1]} | {size}, {size})
                self.assertEqual(len(chunks), -(-total // size))
                shutil.rmtree(self.out)

    def test_refuses_chunks_the_launcher_refuses(self) -> None:
        for size in ("0", "-1", str(512 * 1024 * 1024 + 1)):
            with self.subTest(size):
                ran = self.run_tool("--chunk-size", size)
                self.assertNotEqual(ran.returncode, 0)
                self.assertFalse(self.out.exists())

    def test_leaves_out_what_playing_and_the_launcher_made(self) -> None:
        made = (
            "launcher_Data/Quicksdk/qgpc_log.txt",
            "launcher_Data/yoo/DefaultPackage/CacheFiles/ab/__data",
            "launcher_Data/Plugins/Win/PCSDK_release/cache/Cookies",
            "launcher_Data/Plugins/Win/PCSDK_release/logs/lastError.log",
            ".bugfield-chunks/x",
            ".bugfield-lock",
            ".bugfield-install",
            "launcher_Data/x.bugfield-part",
            "launcher_Data/x.bugfield-tmp",
            "launcher_Data/x.bugfield-patched",
        )
        for path in made:
            self.put(path)
        kept = ("launcher_Data/Quicksdk/config.txt", "launcher_Data/yoo.txt")
        for path in kept:
            self.put(path)
        self.assertEqual(self.run_tool().returncode, 0)
        self.assertEqual(self.listed(), {*GAME, *kept})

    def test_refuses_names_the_launcher_refuses(self) -> None:
        for name, why in {
            "name.": "a character", "name ": "a character", "a?b": "a character", "a\\b": "a character",
            "a\tb": "a character", "a\x85b": "a character", "NUL.txt": "a device", "com1": "a device",
            "/".join(["x" * 99, "y" * 88, "z"]): "longer than",
        }.items():
            with self.subTest(name):
                at = self.put(f"launcher_Data/{name}")
                self.assert_refused(why)
                at.unlink()
        longest = "/".join(["x" * 99, "y" * 86])
        self.put(f"launcher_Data/{longest}")
        self.put("launcher_Data/console.txt")
        self.assertEqual(self.run_tool().returncode, 0)

    def test_refuses_two_names_windows_takes_for_one(self) -> None:
        self.put("launcher_Data/EMPTY")
        self.assert_refused("only in letter case")

    def test_refuses_a_link(self) -> None:
        (self.game / "link").symlink_to(self.game / "launcher.exe")
        self.assert_refused("a link")

    def test_refuses_a_copy_the_launcher_changed(self) -> None:
        self.put("launcher_Data/data.unity3d.bugfield-original")
        self.assert_refused("use a clean one")

    def test_refuses_a_folder_without_the_game(self) -> None:
        (self.game / "launcher.exe").unlink()
        self.assert_refused("launcher.exe is missing")

    def test_refuses_a_build_that_is_no_name(self) -> None:
        for build in ("../up", "a b", ""):
            with self.subTest(build):
                self.assert_refused("is no build", build=build)

    def test_names_alone_writes_nothing(self) -> None:
        ran = self.run_tool("--names")
        self.assertEqual(ran.returncode, 0, ran.stderr)
        self.assertIn("4 files", ran.stdout)
        self.assertFalse(self.out.exists())

    def test_keeps_a_list_made_before(self) -> None:
        self.assertEqual(self.run_tool().returncode, 0)
        before = (self.out / BUILD / "files.txt").read_bytes()
        self.put("launcher_Data/new")
        ran = self.run_tool()
        self.assertNotEqual(ran.returncode, 0)
        self.assertIn("there already", ran.stderr)
        self.assertEqual((self.out / BUILD / "files.txt").read_bytes(), before)


if __name__ == "__main__":
    unittest.main()

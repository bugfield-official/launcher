"""Make a game build's chunks and the list of its files, which players install the game from.

  uv run --no-project python -I tools/game_files.py <game folder> <build> <out folder> [--names]

<game folder> is a clean copy of the game (the folder with launcher.exe).

<out folder>/<build>/ gets files.txt (launcher-core's `install` module reads it) and the chunks, <sha256>.chunk: the files end to end in the list's order, cut every --chunk-size
bytes.  Upload that folder to <update host>/Game/<build>/, files.txt last.  --names only checks the
names and sizes and writes nothing.

Files the game or the launcher makes while it runs are left out (`SKIP`): among them the login
SDK's log, which holds the account of whoever played."""
import argparse
import hashlib
import re
import sys
import unicodedata
from collections.abc import Iterator
from pathlib import Path

GAME_EXE = "launcher.exe"
CHUNK_SIZE = 64 * 1024 * 1024
#: made by playing, or by the launcher: folders end in /
SKIP = (
    "launcher_Data/yoo/",                         # downloaded content: Install brings what is needed
    "launcher_Data/Quicksdk/qgpc_log.txt",        # the login SDK's log: accounts and tokens
    "launcher_Data/Plugins/Win/PCSDK_release/cache/",
    "launcher_Data/Plugins/Win/PCSDK_release/logs/",
    ".bugfield-chunks/",
    ".bugfield-lock",
    ".bugfield-install",
)
#: the launcher's files beside the game's
OURS = (".bugfield-original", ".bugfield-patched", ".bugfield-tmp", ".bugfield-part")
LONGEST = 200
DEVICES = {"con", "prn", "aux", "nul", *(f"{d}{n}" for d in ("com", "lpt") for n in range(1, 10))}
READ = 1024 * 1024


def skipped(path: str) -> bool:
    folders = tuple(s for s in SKIP if s.endswith("/"))
    return path.startswith(folders) or path in SKIP or path.endswith(OURS)


def refused(path: str) -> str | None:
    """Why the launcher would refuse the path (launcher-core's install::is_safe), or None."""
    if len(path.encode()) > LONGEST:
        return f"longer than {LONGEST} bytes"
    for part in path.split("/"):
        control = any(unicodedata.category(c) == "Cc" for c in part)
        if part.endswith((".", " ")) or control or re.search(r'[\\:*?"<>|]', part):
            return "a character Windows does not take"
        if part.split(".")[0].lower() in DEVICES:
            return "a name Windows keeps for a device"
    return None


def files_of(folder: Path) -> tuple[dict[str, Path], list[str]]:
    """The game's files, the executable last, and what is wrong with them."""
    paths = {p.relative_to(folder).as_posix(): p for p in sorted(folder.rglob("*")) if p.is_file()}
    taken = {n: p for n, p in paths.items() if not skipped(n)}
    bad = [f"{n}: {why}" for n in taken if (why := refused(n))]
    bad += [f"{n}: a link" for n, p in paths.items() if p.is_symlink()]
    seen: dict[str, str] = {}
    for n in taken:
        if (other := seen.setdefault(n.lower(), n)) != n:
            bad.append(f"{n}: differs from {other} only in letter case")
    if changed := [n for n in paths if n.endswith(OURS[0])]:
        bad.append(f"the launcher changed this copy ({changed[0]}): use a clean one")
    if GAME_EXE not in taken:
        bad.append(f"{GAME_EXE} is missing")
    else:
        taken[GAME_EXE] = taken.pop(GAME_EXE)
    return taken, bad


class Chunks:
    """Cuts the bytes it is given into chunk files named by their SHA-256."""

    def __init__(self, folder: Path, size: int) -> None:
        self.folder, self.size, self.names = folder, size, []
        self.part = folder / "chunk.part"
        self.begin()

    def begin(self) -> None:
        self.file, self.sum, self.room = open(self.part, "wb"), hashlib.sha256(), self.size

    def add(self, data: bytes) -> None:
        while data:
            now, data = data[:self.room], data[self.room:]
            self.file.write(now)
            self.sum.update(now)
            self.room -= len(now)
            if not self.room:
                self.end()
                self.begin()

    def end(self) -> None:
        self.file.close()
        if self.room == self.size:
            self.part.unlink()
            return
        self.names.append(self.sum.hexdigest())
        self.part.rename(self.folder / f"{self.names[-1]}.chunk")


def pieces(path: Path) -> Iterator[bytes]:
    with open(path, "rb") as f:
        while data := f.read(READ):
            yield data


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("game", type=Path)
    ap.add_argument("build")
    ap.add_argument("out", type=Path)
    ap.add_argument("--names", action="store_true")
    ap.add_argument("--chunk-size", type=int, default=CHUNK_SIZE)
    a = ap.parse_args()
    if not re.fullmatch(r"[A-Za-z0-9._-]{1,64}", a.build):
        sys.exit(f"{a.build!r} is no build")
    if not 0 < a.chunk_size <= 512 * 1024 * 1024:
        sys.exit(f"chunks of {a.chunk_size} bytes: 1 to 512 MB")
    taken, bad = files_of(a.game)
    if bad:
        sys.exit("nothing written:\n  " + "\n  ".join(bad[:20]))
    size = sum(p.stat().st_size for p in taken.values())
    print(f"{len(taken)} files, {size / 1e9:.2f} GB, {-(-size // a.chunk_size)} chunks")
    if a.names:
        return
    out = a.out / a.build
    if out.exists():
        sys.exit(f"{out} is there already")
    out.mkdir(parents=True)
    chunks = Chunks(out, a.chunk_size)
    lines = [f"bugfield-game 2 {a.build} {a.chunk_size}"]
    for name, path in taken.items():
        digest, size = hashlib.sha256(), 0
        for data in pieces(path):
            digest.update(data)
            size += len(data)
            chunks.add(data)
        lines.append(f"{digest.hexdigest()} {size} {name}")
    chunks.end()
    lines += [f"chunk {name}" for name in chunks.names] + [f"end {len(taken)} {len(chunks.names)}"]
    (out / "files.txt").write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    print(out)


if __name__ == "__main__":
    main()

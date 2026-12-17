#!/usr/bin/env python3
"""Writes the recipe of the ARM translator, which belongs to Google and is not part of Vertolis.

The translator is in the system image of Google's emulator, where its files are stored as they are. The
recipe says which blocks of this image make a small disk with only the translator, so that the desktop
program can download them from Google and write the disk. The recipe itself only holds names and places.

Needs root, erofs-utils and debugfs. Only run again for another version of the emulator image.
"""

import base64
import hashlib
import json
import os
import shutil
import struct
import sys
import zipfile
from pathlib import Path

import build

IMAGE = "x86_64-37.0_r08.zip"
IMAGE_SHA256 = "75ed072b88f9bb7edde0e3d22427deddbdad8be168b058a79269b55de40f6f25"
URL = f"https://dl.google.com/android/repository/sys-img/google_apis/{IMAGE}"
SYSTEM_IMAGE = "x86_64/system.img"
SUPER = "super"
SYSTEM = "system"
CONTEXTS = "/system/etc/selinux/plat_file_contexts"
FILES = {
    "/system/bin": ("arm64", "ndk_translation_program_runner_binfmt_misc_arm64"),
    "/system/etc": ("ld.config.arm64.txt",),
    "/system/etc/binfmt_misc": ("arm64_dyn", "arm64_exe"),
    "/system/etc/init": ("berberis_arm_or_arm64.rc",),
    "/system/lib64": ("arm64", "libberberis_exec_region.so", "libndk_translation.so", "libproxy_arm64_to_x86_64_*.so"),
}
BLOCK = 4096
LOCAL_HEADER = 30


def list_directory(disk, directory):
    lines = build.run("debugfs", "-R", f"ls -p {directory}", disk).splitlines()
    return [line.split("/")[5] for line in lines if line.startswith("/")]


def extract(disk, tree):
    for directory, patterns in FILES.items():
        target = tree / Path(directory).relative_to("/system")
        target.mkdir(parents=True, exist_ok=True)
        names = list_directory(disk, directory)
        for pattern in patterns:
            matches = [name for name in names if Path(name).match(pattern)]
            if not matches:
                sys.exit(f"{directory}/{pattern} is missing, the emulator image changed")
            for name in matches:
                build.run("debugfs", "-R", f"rdump {directory}/{name} {target}", disk)


def partition(image, name):
    """The first byte of a partition of the emulator disk."""
    image.seek(build.SECTOR * 2)
    for _ in range(128):
        entry = image.read(128)
        if entry[56:].decode("utf-16-le").rstrip("\0") == name:
            return struct.unpack_from("<Q", entry, 32)[0] * build.SECTOR
    sys.exit(f"{name} is missing from the emulator disk")


def places(image, wanted):
    """Where each wanted block first appears in the image."""
    found = {}
    image.seek(0)
    place = 0
    while len(found) < len(wanted) and (block := image.read(BLOCK)):
        if block in wanted and block not in found:
            found[block] = place
        place += 1
    return found


def write_recipe(disk, source, start, target):
    data = disk.read_bytes()
    blocks = [data[at : at + BLOCK] for at in range(0, len(data), BLOCK)]
    empty = bytes(BLOCK)
    # The first blocks describe the files and come from mkfs, not from Google.
    found = places(source, set(blocks) - {empty})
    runs, literals = [], {}
    for index, block in enumerate(blocks):
        if block == empty:
            continue
        if block not in found:
            literals[index] = base64.b64encode(block).decode()
        elif runs and (index, found[block]) == (runs[-1][0] + runs[-1][2], runs[-1][1] + runs[-1][2]):
            runs[-1][2] += 1
        else:
            runs.append([index, found[block], 1])
    runs.sort(key=lambda run: run[1])
    recipe = {
        "url": URL,
        "start": start,
        "size": len(data),
        "sha256": hashlib.sha256(data).hexdigest(),
        "runs": runs,
        "literals": literals,
    }
    target.write_text(json.dumps(recipe, separators=(",", ":")) + "\n")
    print(f"{len(runs)} runs, {len(literals)} blocks of description, {len(data) >> 20} MB")


def main():
    if os.geteuid() != 0:
        sys.exit("run as root, file owners would be lost otherwise")
    build.SHA256[IMAGE] = IMAGE_SHA256
    build.CACHE.mkdir(exist_ok=True)
    archive = build.download(IMAGE, lambda: URL)
    work = build.HERE / "out/arm"
    shutil.rmtree(work, ignore_errors=True)
    work.mkdir(parents=True)
    with zipfile.ZipFile(archive) as images:
        entry = images.getinfo(SYSTEM_IMAGE)
        images.extract(entry, work)
    with open(archive, "rb") as source:
        source.seek(entry.header_offset)
        name, extra = struct.unpack_from("<HH", source.read(LOCAL_HEADER), 26)
    start = entry.header_offset + LOCAL_HEADER + name + extra

    with open(work / SYSTEM_IMAGE, "rb") as image:
        logical = build.SuperImage(None, work)
        logical.read(image, partition(image, SUPER))
        tree = work / "tree"
        extract(logical.path(SYSTEM), tree)
        shutil.copy(build.HERE / "arm.rc", tree / "etc/init/vertolis-arm.rc")
        contexts = work / "file_contexts"
        build.run("debugfs", "-R", f"dump {CONTEXTS} {contexts}", logical.path(SYSTEM))
        disk = work / "arm.img"
        build.run("mkfs.erofs", f"-T{build.BUILD_TIME}", "-Enoinline_data", "-U", "clear", "--all-root",
                  "--mount-point=/system", f"--file-contexts={contexts}", disk, tree)
        write_recipe(disk, image, start, build.HERE / "arm.recipe")
    shutil.copyfile(disk, build.HERE / "out/arm.img")
    shutil.rmtree(work)


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Builds the Vertolis Android image from Google's prebuilt Android 17 virtual device.

Needs root (to keep file owners), erofs-utils, debugfs, keytool and the Android SDK build tools.
"""

import argparse
import hashlib
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import urllib.request
import uuid
import zipfile
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent
CACHE = HERE / "cache"

ANDROID_BUILD = "17174557"
ANDROID_TARGET = "aosp_cf_x86_64_only_phone-userdebug"
DEVICE_IMAGES = f"aosp_cf_x86_64_only_phone-img-{ANDROID_BUILD}.zip"
HOST_TOOLS = "cvd-host_package.tar.gz"
EMULATOR_IMAGE = "x86_64-37.0_r06.zip"
EMULATOR_URL = f"https://dl.google.com/android/repository/sys-img/android/{EMULATOR_IMAGE}"
SHA256 = {
    DEVICE_IMAGES: "08fb01061d87741336e027e1e46cfb3c5244a484b62e07aa0550687937923d74",
    HOST_TOOLS: "d8e5dfa563ff838e4ab42240f79dd20d3bb3a6740be9b3e8dded56f91aca4d51",
    EMULATOR_IMAGE: "a80ad9f0f8b487df146df1c1412ee4744ba95dde471b601843b8039616be28d2",
}

MIB = 1 << 20
SECTOR = 512
LINUX_DATA = uuid.UUID("0FC63DAF-8483-4772-8E79-3D69D8477DE4")
BUILD_TIME = "1230768000"

SLOT_IMAGES = (
    "boot",
    "init_boot",
    "vendor_boot",
    "vbmeta",
    "vbmeta_system",
    "vbmeta_vendor_dlkm",
    "vbmeta_system_dlkm",
)
VBMETA_IMAGES = [name for name in SLOT_IMAGES if name.startswith("vbmeta")]
VBMETA_HEADER_SIZE = 256
VBMETA_FLAGS_OFFSET = 120
VBMETA_VERIFICATION_DISABLED = 3

# The sensors service waits forever for a simulator that only Google's launcher provides.
REMOVED_FROM_VENDOR = (
    "etc/init/android.hardware.sensors-service-multihal.rc",
    "etc/vintf/manifest/android.hardware.sensors-multihal.xml",
    "etc/permissions/android.hardware.sensor.*.xml",
)
GPU_DRIVER = ("lib64/hw/vulkan.ranchu.so", "lib64/libzstd.so")
# Every app loads the driver in its own process, SELinux allows that for this label only.
GPU_DRIVER_LABEL = "u:object_r:same_process_hal_file:s0"

BOOT_CONFIG = {
    "slot_suffix": "_a",
    "force_normal_boot": "1",
    "serialno": "VERTOLIS",
    "lcd_density": "160",
    "verifiedbootstate": "orange",
    "vbmeta.avb_version": "1.1",
    "vbmeta.device_state": "unlocked",
    "vbmeta.hash_alg": "sha256",
    "setupwizard_mode": "DISABLED",
    "enable_confirmationui": "0",
    "fstab_suffix": "cf.f2fs.hctr2",
    "wifi_impl": "virt_wifi",
    "wifi_mac_prefix": "5554",
    "cuttlefish_service_bluetooth_checker": "false",
    "hypervisor.version": "vertolis",
    "hypervisor.vm.supported": "0",
    "hypervisor.protected_vm.supported": "0",
    "cpuvulkan.version": "0",
    "opengles.version": "196609",
    "hardware.egl": "angle",
    "hardware.vulkan": "ranchu",
    "hardware.gltransport": "virtio-gpu-asg",
    "hardware.gralloc": "minigbm",
    "hardware.hwcomposer": "ranchu",
    "hardware.hwcomposer.display_finder_mode": "drm",
    "hardware.hwcomposer.display_framebuffer_format": "rgba",
    "vendor.apex.com.android.hardware.graphics.composer": "com.android.hardware.graphics.composer.ranchu",
    "vendor.apex.com.android.hardware.keymint": "com.android.hardware.keymint.rust_nonsecure",
    "vendor.apex.com.android.hardware.gatekeeper": "com.android.hardware.gatekeeper.nonsecure",
    "vendor.apex.com.android.hardware.secure_element": "com.android.hardware.secure_element",
    "vendor.apex.com.google.emulated.camera.provider.hal": "com.google.emulated.camera.provider.hal",
    "vendor.apex.com.android.hardware.strongbox": "none",
    "vendor.apex.com.android.hardware.threadnetwork": "none",
    "vendor.apex.com.android.hardware.weaver": "none",
    "vendor.apex.com.google.cf.light": "none",
    "vendor.apex.com.google.cf.rild": "none",
    "vendor.apex.com.google.cf.vulkan": "none",
}


def run(*command):
    result = subprocess.run([str(part) for part in command], capture_output=True, text=True)
    if result.returncode != 0:
        sys.exit(f"{command[0]} failed:\n{result.stdout}{result.stderr}")
    return result.stdout


def file_sha256(path):
    with open(path, "rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def android_build_url(name):
    page = f"https://ci.android.com/builds/submitted/{ANDROID_BUILD}/{ANDROID_TARGET}/latest/view/{name}"
    with urllib.request.urlopen(page) as response:
        variables = re.search(r"JSVariables\s*=\s*({.*?});", response.read().decode(), re.S)
    return json.loads(variables[1])["artifactUrl"]


def download(name, url):
    """Returns the verified local copy of a pinned file."""
    path = CACHE / name
    if not path.exists():
        print(f"downloading {name}")
        partial = path.with_suffix(".part")
        with urllib.request.urlopen(url()) as response, open(partial, "wb") as target:
            shutil.copyfileobj(response, target, MIB)
        partial.rename(path)
    if file_sha256(path) != SHA256[name]:
        sys.exit(f"{path} does not match its pinned checksum, delete it and try again")
    return path


class SuperImage:
    """The logical partitions inside super.img."""

    METADATA_OFFSET = 4096 * 3
    METADATA_MAGIC = 0x414C5030

    def __init__(self, tools, directory):
        self.tools = tools
        self.directory = directory
        self.partitions = []
        self.groups = []
        self.size = 0

    def unpack(self, sparse_image):
        raw = self.directory / "super.raw"
        run(self.tools / "simg2img", sparse_image, raw)
        self.size = raw.stat().st_size
        with open(raw, "rb") as image:
            self._read(image)
        raw.unlink()

    def _read(self, image):
        image.seek(self.METADATA_OFFSET)
        header = image.read(128)
        magic, _, header_size = struct.unpack_from("<III", header)
        if magic != self.METADATA_MAGIC:
            sys.exit("super.img has no logical partition metadata")
        image.seek(self.METADATA_OFFSET + header_size)
        tables = image.read(struct.unpack_from("<I", header, 44)[0])

        def entries(table):
            offset, count, size = struct.unpack_from("<III", header, 80 + 12 * table)
            return [tables[offset + size * i :][:size] for i in range(count)]

        def name(entry):
            return entry[:36].rstrip(b"\0").decode()

        extents = [struct.unpack("<QIQI", entry) for entry in entries(1)]
        self.groups = [(name(entry), struct.unpack_from("<Q", entry, 40)[0]) for entry in entries(2)]
        for entry in entries(0):
            _, first, count, group = struct.unpack_from("<IIII", entry, 36)
            self.partitions.append((name(entry), self.groups[group][0]))
            if count:
                with open(self.path(name(entry)), "wb") as target:
                    for sectors, _, start, _ in extents[first : first + count]:
                        image.seek(start * SECTOR)
                        target.write(image.read(sectors * SECTOR))

    def path(self, partition):
        return self.directory / f"{partition}.img"

    def pack(self, target):
        command = [self.tools / "lpmake", "--metadata-size", 65536, "--metadata-slots", 3]
        command += ["--super-name", "super", "--virtual-ab", "--device", f"super:{self.size}"]
        for name, size in self.groups:
            if name != "default":
                command += ["--group", f"{name}:{size}"]
        for name, group in self.partitions:
            image = self.path(name)
            size = image.stat().st_size if image.exists() else 0
            command += ["--partition", f"{name}:readonly:{size}:{group}"]
            if size:
                command += ["--image", f"{name}={image}"]
        run(*command, "--output", target)


def extract_gpu_driver(archive, work):
    """Takes the guest side of gfxstream from the emulator image, the device images lack it."""
    disk = work / "emulator_vendor.img"
    with zipfile.ZipFile(archive) as images, images.open("x86_64/vendor.img") as source:
        data = source.read()
    first, last = struct.unpack_from("<QQ", data, 2 * SECTOR + 32)
    disk.write_bytes(data[first * SECTOR : (last + 1) * SECTOR])
    files = {}
    for name in GPU_DRIVER:
        target = work / Path(name).name
        run("debugfs", "-R", f"dump /{name} {target}", disk)
        if not target.exists() or target.stat().st_size == 0:
            sys.exit(f"{name} is missing from the emulator image")
        files[name] = target
    return files


def build_overlay(build_tools, framework, work):
    """Compiles and signs the resource overlay, with a key that never leaves the cache."""
    key = CACHE / "overlay.jks"
    password = "vertolis-dev"
    if not key.exists():
        run("keytool", "-genkeypair", "-keystore", key, "-storepass", password, "-alias", "overlay",
            "-keyalg", "RSA", "-validity", 9999, "-dname", "CN=Vertolis development")
    compiled, linked, aligned, signed = (
        work / name for name in ("overlay.zip", "linked.apk", "aligned.apk", "VertolisFramework.apk")
    )
    run(build_tools / "aapt2", "compile", "--dir", HERE / "overlay/res", "-o", compiled)
    run(build_tools / "aapt2", "link", "-o", linked, "--manifest", HERE / "overlay/AndroidManifest.xml",
        "-I", framework, "--min-sdk-version", 37, "--target-sdk-version", 37,
        "--no-resource-deduping", compiled)
    run(build_tools / "zipalign", "-f", 4, linked, aligned)
    run(build_tools / "apksigner", "sign", "--ks", key, "--ks-pass", f"pass:{password}",
        "--v4-signing-enabled", "false", "--out", signed, aligned)
    return signed


def customize_vendor(partitions, gpu_driver, build_tools, work):
    system, vendor = work / "system", work / "vendor"
    run("fsck.erofs", f"--extract={system}", "--no-preserve", partitions.path("system_a"))
    run("fsck.erofs", f"--extract={vendor}", "--preserve", partitions.path("vendor_a"))

    for pattern in REMOVED_FROM_VENDOR:
        matches = list(vendor.glob(pattern))
        if not matches:
            sys.exit(f"nothing to remove for {pattern}, the base image changed")
        for path in matches:
            path.unlink()
    overlay = build_overlay(build_tools, system / "system/framework/framework-res.apk", work)
    for name, source in {**gpu_driver, f"overlay/{overlay.name}": overlay}.items():
        shutil.copyfile(source, vendor / name)
        os.chown(vendor / name, 0, 0)
        os.chmod(vendor / name, 0o644)
    with open(vendor / "build.prop", "a") as properties:
        # Keeps the network card under the name that Android's Ethernet service looks for.
        properties.write("ro.vendor.disable_rename_eth0=1\n")

    contexts = work / "file_contexts"
    contexts.write_text(
        (system / "system/etc/selinux/plat_file_contexts").read_text()
        + (vendor / "etc/selinux/vendor_file_contexts").read_text()
        + "".join(f"/vendor/{re.escape(name)} {GPU_DRIVER_LABEL}\n" for name in gpu_driver)
    )
    partitions.path("vendor_a").unlink()
    run("mkfs.erofs", "-zlz4hc", f"-T{BUILD_TIME}", "--mount-point=/vendor",
        f"--file-contexts={contexts}", partitions.path("vendor_a"), vendor)


def disable_verification(vbmeta):
    """Lets Android accept the changed vendor partition. Must go once images are signed."""
    with open(vbmeta, "r+b") as image:
        image.seek(VBMETA_FLAGS_OFFSET)
        image.write(struct.pack(">I", VBMETA_VERIFICATION_DISABLED))


def write_disk(path, partitions):
    """Writes a sparse GPT disk. Partitions are (name, size, source or None)."""
    entries, plan, sector = b"", [], 2048
    for name, size, source in partitions:
        count = -(-size // MIB) * (MIB // SECTOR)
        entries += LINUX_DATA.bytes_le + uuid.uuid4().bytes_le
        entries += struct.pack("<QQQ", sector, sector + count - 1, 0)
        entries += name.encode("utf-16-le").ljust(72, b"\0")
        plan.append((sector * SECTOR, source))
        sector += count
    total = sector + 2048
    entries = entries.ljust(128 * 128, b"\0")
    disk_id = uuid.uuid4().bytes_le

    def header(current, backup, table):
        data = struct.pack("<8sIIIIQQQQ16sQIII", b"EFI PART", 0x10000, 92, 0, 0, current, backup, 34,
                           total - 34, disk_id, table, 128, 128, zlib.crc32(entries))
        return data[:16] + struct.pack("<I", zlib.crc32(data)) + data[20:]

    with open(path, "wb") as disk:
        disk.truncate(total * SECTOR)
        disk.seek(446)
        disk.write(struct.pack("<B3sB3sII", 0, b"\0\2\0", 0xEE, b"\xff" * 3, 1, min(total - 1, 0xFFFFFFFF)))
        disk.seek(510)
        disk.write(b"\x55\xaa" + header(1, total - 1, 2))
        disk.seek(2 * SECTOR)
        disk.write(entries)
        disk.seek((total - 33) * SECTOR)
        disk.write(entries + header(total - 1, 1, total - 33))
        for offset, source in plan:
            if source is None:
                continue
            with open(source, "rb") as image:
                while block := image.read(MIB):
                    if block.count(0) != len(block):
                        disk.seek(offset)
                        disk.write(block)
                    offset += len(block)


def vbmeta_properties(images, tools):
    size = 0
    for name in VBMETA_IMAGES:
        with open(images / f"{name}.img", "rb") as image:
            header = image.read(VBMETA_HEADER_SIZE)
        size += VBMETA_HEADER_SIZE + sum(struct.unpack_from(">QQ", header, 12))
    digest = run(sys.executable, tools / "avbtool.py", "calculate_vbmeta_digest", "--image", images / "vbmeta.img")
    return {"vbmeta.size": size, "vbmeta.digest": digest.strip()}


def write_boot_files(images, tools, boot_config, work, output):
    for name in ("boot", "init_boot", "vendor_boot"):
        run(sys.executable, tools / "unpack_bootimg.py", "--boot_img", images / f"{name}.img", "--out", work / name)
    shutil.copyfile(work / "boot/kernel", output / "kernel")

    ramdisk = (work / "vendor_boot/vendor_ramdisk00").read_bytes() + (work / "init_boot/ramdisk").read_bytes()
    lines = [(work / "vendor_boot/bootconfig").read_text().strip()]
    lines += [f'androidboot.{key}="{value}"' for key, value in boot_config.items()]
    config = "\n".join(lines).encode() + b"\n\0"
    config += b"\0" * (-(len(ramdisk) + len(config)) % 4)
    trailer = struct.pack("<II", len(config), sum(config) & 0xFFFFFFFF) + b"#BOOTCONFIG\n"
    (output / "initrd.img").write_bytes(ramdisk + config + trailer)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--output", type=Path, default=HERE / "out")
    parser.add_argument("--build-tools", type=Path, required=True, help="Android SDK build-tools/<version> directory")
    parser.add_argument("--data-size", type=int, default=128, help="space offered to apps in GiB, used as it fills")
    parser.add_argument("--disk-address", default="00:01.0", help="PCI address of the disk in the virtual machine")
    parser.add_argument("--debug", action="store_true", help="open a root console on hvc1")
    options = parser.parse_args()
    if os.geteuid() != 0:
        sys.exit("run as root, file owners would be lost otherwise")

    CACHE.mkdir(exist_ok=True)
    device_images = download(DEVICE_IMAGES, lambda: android_build_url(DEVICE_IMAGES))
    host_tools = download(HOST_TOOLS, lambda: android_build_url(HOST_TOOLS))
    emulator = download(EMULATOR_IMAGE, lambda: EMULATOR_URL)

    output = options.output.resolve()
    work = output / "work"
    shutil.rmtree(work, ignore_errors=True)
    images, host, logical = work / "images", work / "host", work / "logical"
    for directory in (images, host, logical):
        directory.mkdir(parents=True)
    with zipfile.ZipFile(device_images) as archive:
        archive.extractall(images)
    run("tar", "-xzf", host_tools, "-C", host)
    tools = host / "bin"

    print("customizing Android")
    partitions = SuperImage(tools, logical)
    partitions.unpack(images / "super.img")
    customize_vendor(partitions, extract_gpu_driver(emulator, work), options.build_tools, work)
    partitions.pack(work / "super.raw")
    disable_verification(images / "vbmeta.img")

    print("writing the disk")
    disk = [("misc", MIB, None), ("frp", MIB, None)]
    for slot in "ab":
        for name in SLOT_IMAGES:
            image = images / f"{name}.img"
            disk.append((f"{name}_{slot}", image.stat().st_size, image))
    disk.append(("super", (work / "super.raw").stat().st_size, work / "super.raw"))
    disk += [("metadata", 64 * MIB, None), ("userdata", options.data_size << 30, None)]
    write_disk(output / "disk.img", disk)

    boot_config = BOOT_CONFIG | vbmeta_properties(images, tools)
    boot_config["boot_devices"] = f"pci0000:00/0000:{options.disk_address}"
    boot_config["serialconsole"] = "0"
    if options.debug:
        boot_config |= {"console": "hvc1", "serialconsole": "1"}
    write_boot_files(images, tools, boot_config, work, output)
    shutil.rmtree(work)
    print(f"done: {output}")


if __name__ == "__main__":
    main()

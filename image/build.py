#!/usr/bin/env python3
"""Builds the Vertolis Android image from Google's prebuilt Android 17 virtual device.

The result has a system disk, replaced by updates, and the partition table of the data disk, which
the desktop program creates once on each computer.

Needs root (to keep file owners), erofs-utils, debugfs, a JDK, and the Android SDK build tools and
platform.
"""

import argparse
import hashlib
import json
import os
import re
import shutil
import stat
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
# Root for those who ask for it, managed by its own app.
KERNELSU_URL = "https://github.com/tiann/KernelSU/releases/download/v3.3.2"
KERNELSU_APP = "KernelSU_v3.3.2_32767-release.apk"
KERNELSU_TOOL = "ksud-x86_64-unknown-linux-musl"
KERNELSU_INIT = "ksuinit-x86_64"
KERNELSU_MODULE = "lkm-x86_64-android17-6.18_kernelsu.ko"
# Tells Android that it runs with root access, see hosts.rc.
ROOT_BOOT_CONFIG = {"vertolis.root": "1"}
SHA256 = {
    KERNELSU_APP: "6ec8cf9be90b88328e9298702b43be42c1d12f8843c34dddf8de6bee38115790",
    KERNELSU_TOOL: "a9c4fffe1750e13e7f354fa68f59b70ca6c63c3e2c507a6e335fa5658a775b28",
    KERNELSU_INIT: "4a5256b5207893dbc88be26fca0f53a41e7c19f029a636b791a049b65e24c764",
    KERNELSU_MODULE: "0215881139228e39e191d52a0133edc6d5535671f21a52a962646f2a901b1c3a",
    DEVICE_IMAGES: "08fb01061d87741336e027e1e46cfb3c5244a484b62e07aa0550687937923d74",
    HOST_TOOLS: "d8e5dfa563ff838e4ab42240f79dd20d3bb3a6740be9b3e8dded56f91aca4d51",
    EMULATOR_IMAGE: "a80ad9f0f8b487df146df1c1412ee4744ba95dde471b601843b8039616be28d2",
    "smali-3.0.10.jar": "b54c34f7a1b769b1e637f8a26909c68f399c273f3e5cde3e308e91107c135305",
    "smali-baksmali-3.0.10.jar": "7d6578dfe5c44f1984b64268e91834432b0942d49e08186a501039dd92b58213",
    "smali-dexlib2-3.0.10.jar": "688dee6a46962a4dd1774b64be926534b0b6504bfd5d5c9f89c0f5af284f50c1",
    "smali-util-3.0.10.jar": "cc2ef8349765644e4b15371f2c9f77d69b5412a094a38fe5fd992a124b7322fe",
    "antlr-runtime-3.5.2.jar": "ce3fc8ecb10f39e9a3cddcbb2ce350d272d9cd3d0b1e18e6fe73c3b9389c8734",
    "antlr-2.7.7.jar": "88fbda4b912596b9f56e8e12e580cc954bacfb51776ecfddd3e18fc1cf56dc4c",
    "stringtemplate-3.2.1.jar": "f66ce72e965e5301cb0f020e54d2ba6ad76feb91b3cbfc30dbbf00c06a6df6d7",
    "guava-31.1-android.jar": "32ac2ed709d96d278b5d2e3e5cea178fa4939939c525fb647532f013308db309",
    "jcommander-1.85.jar": "fa7552d2831a2b20778d86851d093edca68fbc0a77f792b6223110e4fae67a70",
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
REMOVED_FROM_SYSTEM_EXT = ("priv-app/ThreadNetworkDemoApp",)
REMOVED_FROM_PRODUCT = (
    # The agent is the only input method, so that no virtual keyboard can ever appear.
    "app/LatinIME",
    # The agent opens links in the browser of the desktop.
    "app/Browser2",
    # Nothing to search with, and no telephone.
    "app/QuickSearchBox",
    "app/messaging",
    "priv-app/Dialer",
)

# Google's image announces ARM apps without the translator that they need.
UNSUPPORTED_PROCESSOR = ",arm64-v8a"

# Android prefers its own value for one of these screens to the general one of an overlay.
SCREENS = ("land", "sw600dp", "sw720dp", "sw900dp", "sw1500dp-110dpi", "sw1900dp-90dpi")
OVERLAYS = ("framework", "launcher", "settings", "systemui")
# These are turned on and off by the agent, depending on what the desktop shows. They have a partition of
# their own, as these settings replace the ones that the overlays of a partition have by themselves.
SWITCHED_OVERLAYS = ("bare", "buttonless")
SWITCHED_OVERLAY_SETTINGS = "<config>\n{}</config>\n".format("".join(
    f'    <overlay package="org.vertolis.overlay.{name}" mutable="true" enabled="true" />\n'
    for name in SWITCHED_OVERLAYS
))

# The base image is made for developers: anybody who reaches it through adb is root.
PRODUCT_PROPERTIES = """\
ro.debuggable=0
ro.adb.secure=1
persist.sys.usb.config=none
"""
# Only the agent connects to adb, for the desktop.
ADB_PORT_PROPERTY = r"^persist\.adb\.tcp\.port=.*$"
ADB_ADDRESS_PROPERTY = "service.adb.listen_addrs=tcp:localhost:5555"
SUPERUSER = "system/xbin/su"
SUPERUSER_MODE = stat.S_IFREG | stat.S_ISUID | 0o750

# Turn the code of Android into text and back, to add the classes of services/ to its package manager.
GOOGLE_MAVEN = "https://dl.google.com/android/maven2"
MAVEN_CENTRAL = "https://repo1.maven.org/maven2"
SMALI_TOOLS = {
    **{
        f"{tool}-3.0.10.jar": f"{GOOGLE_MAVEN}/com/android/tools/smali/{tool}/3.0.10/{tool}-3.0.10.jar"
        for tool in ("smali", "smali-baksmali", "smali-dexlib2", "smali-util")
    },
    "antlr-runtime-3.5.2.jar": f"{MAVEN_CENTRAL}/org/antlr/antlr-runtime/3.5.2/antlr-runtime-3.5.2.jar",
    "antlr-2.7.7.jar": f"{MAVEN_CENTRAL}/antlr/antlr/2.7.7/antlr-2.7.7.jar",
    "stringtemplate-3.2.1.jar": f"{MAVEN_CENTRAL}/org/antlr/stringtemplate/3.2.1/stringtemplate-3.2.1.jar",
    "guava-31.1-android.jar": f"{MAVEN_CENTRAL}/com/google/guava/guava/31.1-android/guava-31.1-android.jar",
    "jcommander-1.85.jar": f"{MAVEN_CENTRAL}/org/jcommander/jcommander/1.85/jcommander-1.85.jar",
}
PLATFORM = "android-37.0"
SERVICES = HERE / "services"
PACKAGE_MANAGER = "com/android/server/pm"
# Each class of services/, then the code of Android that calls it: the file, where the call goes, which is
# between these two parts, and the call.
SERVICES_CALLS = {
    # Lets microG pass for the services of Google in each description of a package that Android gives out,
    # as LineageOS does.
    "MicroGSignature": (
        "ComputerEngine",
        """\
    invoke-virtual {v2, v0}, Landroid/content/pm/PackageInfo;->setIsAppMetadataVerified(Z)V

    :cond_cd
""",
        "    return-object v2\n",
        """\
    move-object/from16 v3, p1

    invoke-static {v2, v3}, Lcom/android/server/pm/MicroGSignature;->apply(Landroid/content/pm/PackageInfo;Lcom/android/server/pm/pkg/PackageState;)V

""",
    ),
    # Unpacks the libraries of ARM apps, once Android has found the processor that a package is made for.
    "ArmLibraries": (
        "PackageAbiHelperImpl",
        "    invoke-direct {v0, v3, v1}, Landroid/util/Pair;-><init>(Ljava/lang/Object;Ljava/lang/Object;)V\n\n",
        "    return-object v0\n",
        """\
    move-object/from16 v1, p1

    invoke-static {v1, v0}, Lcom/android/server/pm/ArmLibraries;->unpack(Lcom/android/server/pm/pkg/AndroidPackage;Landroid/util/Pair;)V

""",
    ),
}
# Compiled before the change, Android compiles it again at the first start.
SERVICES_COMPILED = ("oat/x86_64/services.art", "oat/x86_64/services.odex", "oat/x86_64/services.vdex")

AGENT = HERE.parent / "agent"
AGENT_APK = AGENT / "build/outputs/apk/release/agent-release-unsigned.apk"
SERVER_APK = AGENT / "server/build/outputs/apk/release/server-release-unsigned.apk"
# Apps signed with the platform key may open the vsock connection to the desktop program, and see which
# ports the apps listen on.
AGENT_POLICY = (
    "(allow platform_app self (vsock_socket (create connect read write getattr getopt setopt shutdown)))\n"
    "(allow platform_app proc_net_tcp_udp (file (getattr open read)))\n"
    "(allow platform_app proc_diskstats (file (getattr open read)))\n"
)

# The desktop program names the table of disks to use. The second one adds the ARM translator, see arm.py.
DISKS = "fstab.cf.f2fs.hctr2"
ARM_DISKS = "fstab.vertolis_arm"
ARM_PROPERTIES = "import /odm/etc/build_${ro.boot.fstab_suffix}.prop\n"
ARM_MOUNT_POINT = "arm"

# Android looks for a layout named after the keyboard of the engine before the generic one.
GENERIC_KEYS = "system/usr/keylayout/Generic.kl"
ENGINE_KEYS = "usr/keylayout/Crosvm_Virtio_Keyboard_0.kl"

WALLPAPER = "media/wallpaper.webp"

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
    METADATA_SPACE = 4 * MIB

    def __init__(self, tools, directory):
        self.tools = tools
        self.directory = directory
        self.partitions = []
        self.groups = []

    def unpack(self, sparse_image):
        raw = self.directory / "super.raw"
        run(self.tools / "simg2img", sparse_image, raw)
        with open(raw, "rb") as image:
            self.read(image)
        raw.unlink()

    def read(self, image, start=0):
        """Copies out the partitions of a raw image that starts at this byte."""
        image.seek(start + self.METADATA_OFFSET)
        header = image.read(128)
        magic, _, header_size = struct.unpack_from("<III", header)
        if magic != self.METADATA_MAGIC:
            sys.exit("super.img has no logical partition metadata")
        image.seek(start + self.METADATA_OFFSET + header_size)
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
                    for sectors, _, first_sector, _ in extents[first : first + count]:
                        image.seek(start + first_sector * SECTOR)
                        target.write(image.read(sectors * SECTOR))

    def path(self, partition):
        return self.directory / f"{partition}.img"

    def pack(self, target):
        """Nothing is ever updated in place, so the image has no room to spare."""
        contents = [image.stat().st_size for name, _ in self.partitions if (image := self.path(name)).exists()]
        device_size = self.METADATA_SPACE + sum(-(-size // MIB) * MIB for size in contents)
        command = [self.tools / "lpmake", "--metadata-size", 65536, "--metadata-slots", 3]
        command += ["--super-name", "super", "--virtual-ab", "--device", f"super:{device_size}"]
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


def sign(build_tools, unsigned, signed):
    aligned = signed.with_suffix(".aligned")
    run(build_tools / "zipalign", "-f", 4, unsigned, aligned)
    run(build_tools / "apksigner", "sign", "--key", HERE / "signing/platform.pk8",
        "--cert", HERE / "signing/platform.x509.pem", "--v4-signing-enabled", "false",
        "--out", signed, aligned)
    return signed


def fallbacks(resources, screen):
    """Where the files of a screen come from when the overlay has none of its own for it: the closest
    smaller width, as Android would choose, then the general ones."""
    width = re.match(r"sw(\d+)dp", screen)
    smaller = sorted(
        (int(found.group(1)), folder)
        for folder in resources.glob("values-sw*dp*")
        if (found := re.match(r"values-sw(\d+)dp", folder.name)) and width and int(found.group(1)) < int(width.group(1))
    )
    return [folder for _, folder in reversed(smaller)] + [resources / "values"]


def build_overlay(build_tools, framework, name, work):
    source, compiled, linked = work / f"{name}-overlay", work / f"{name}.zip", work / f"{name}.apk"
    shutil.copytree(HERE / "overlays" / name, source)
    for screen in SCREENS:
        target = source / f"res/values-{screen}"
        target.mkdir(exist_ok=True)
        for folder in fallbacks(source / "res", screen):
            for values in folder.glob("*.xml"):
                if not (target / values.name).exists():
                    shutil.copy(values, target)
    run(build_tools / "aapt2", "compile", "--dir", source / "res", "-o", compiled)
    run(build_tools / "aapt2", "link", "-o", linked, "--manifest", source / "AndroidManifest.xml",
        "-I", framework, "--min-sdk-version", 37, "--target-sdk-version", 37,
        "--no-resource-deduping", compiled)
    return sign(build_tools, linked, work / f"{name}_overlay.apk")


def mark_as_new_build(properties, added):
    """Android looks at its built-in apps again only when the fingerprint changes."""
    digest = hashlib.sha256(Path(__file__).read_bytes())
    for source in added.values():
        digest.update(source.read_bytes())
    text, count = re.subn(
        rf"^(ro\.vendor\.build\.fingerprint=.*/{ANDROID_BUILD})",
        rf"\1.{digest.hexdigest()[:8]}",
        properties.read_text(),
        flags=re.M,
    )
    if count != 1:
        sys.exit("the vendor build has no fingerprint, the base image changed")
    properties.write_text(text)


def refuse_arm_apps(*property_files):
    for path in property_files:
        text = path.read_text()
        if UNSUPPORTED_PROCESSOR not in text:
            sys.exit(f"{path.name} does not announce ARM apps any more, the base image changed")
        path.write_text(text.replace(UNSUPPORTED_PROCESSOR, ""))


def write_keys(generic, target):
    """Makes Escape go back, as there is no navigation bar. Recent apps ignore it as a mere fallback."""
    text, count = re.subn(r"^(key 1\s+)ESCAPE$", r"\1BACK", generic.read_text(), flags=re.M)
    if count != 1:
        sys.exit("the generic key layout changed, Escape was not found")
    target.write_text(text)
    return target


def write_arm_disks(table, work):
    target = work / ARM_DISKS
    target.write_text(table.read_text() + (HERE / "arm.fstab").read_text())
    return target


def unpack(partitions, name, work):
    tree = work / name
    run("fsck.erofs", f"--extract={tree}", "--preserve", partitions.path(f"{name}_a"))
    return tree


def repack(partitions, name, tree, contexts):
    image = partitions.path(f"{name}_a")
    image.unlink()
    # The system partition holds the root of the files, the others are mounted in it.
    mount_point = "/" if name == "system" else f"/{name}"
    run("mkfs.erofs", "-zlz4hc", f"-T{BUILD_TIME}", f"--mount-point={mount_point}",
        f"--file-contexts={contexts}", image, tree)


def remove(tree, patterns):
    for pattern in patterns:
        matches = list(tree.glob(pattern))
        if not matches:
            sys.exit(f"nothing to remove for {pattern}, the base image changed")
        for path in matches:
            shutil.rmtree(path) if path.is_dir() else path.unlink()


def add_files(tree, files):
    for name, source in files.items():
        (tree / name).parent.mkdir(mode=0o755, parents=True, exist_ok=True)
        shutil.copyfile(source, tree / name)
        os.chown(tree / name, 0, 0)
        os.chmod(tree / name, 0o644)


def forbid(tree, path, mode):
    """Takes every permission from a file."""
    target = tree / path
    if not target.exists() or target.lstat().st_mode != mode:
        sys.exit(f"{path} is not what was expected, the base image changed")
    target.chmod(0)


def smali(tool, *arguments):
    tools = [download(name, lambda url=url: url) for name, url in SMALI_TOOLS.items()]
    return run("java", "-cp", ":".join(map(str, tools)), f"com.android.tools.smali.{tool}.Main", *arguments)


def change_package_manager(system, build_tools, work):
    """Adds the classes of services/ to the package manager of Android, with their calls."""
    framework = system / "system/framework"
    services = framework / "services.jar"
    work = work / "services"
    original, split, helper, code = (work / name for name in ("original", "split", "helper", "code"))
    for directory in (original, split, helper):
        directory.mkdir(parents=True)
    with zipfile.ZipFile(services) as jar:
        entries = jar.infolist()
        dexes = [entry.filename for entry in entries if entry.filename.endswith(".dex")]
        jar.extractall(original, dexes)
    # The tools above read one dex file at a time, Android puts them all in one since version 16.
    run(build_tools / "d8", "--min-api", 36, "--release", "--output", split, *(original / name for name in dexes))

    platform = build_tools.parents[1] / "platforms" / PLATFORM / "android.jar"
    run("javac", "--release", 17, "-d", helper, "-cp", platform, *sorted(SERVICES.rglob("*.java")))
    run(build_tools / "d8", "--min-api", 36, "--release", "--lib", platform, "--classpath", helper,
        "--output", helper, *(helper / PACKAGE_MANAGER / f"{name}.class" for name in SERVICES_CALLS))

    target = next(dex for dex in sorted(split.glob("*.dex")) if "Lcom/android/server/pm/ComputerEngine;"
                  in smali("baksmali", "list", "classes", dex).split())
    smali("baksmali", "disassemble", target, "-o", code)
    smali("baksmali", "disassemble", helper / "classes.dex", "-o", code)
    for caller, before, after, call in SERVICES_CALLS.values():
        path = code / PACKAGE_MANAGER / f"{caller}.smali"
        text = path.read_text()
        if text.count(before + after) != 1:
            sys.exit(f"{caller} is not what was expected, the base image changed")
        path.write_text(text.replace(before + after, before + call + after))
    # Newer versions of the format come out broken, Android reads this one as well.
    smali("smali", "assemble", code, "--api", 34, "-o", target)

    unaligned = work / "services.jar"
    with zipfile.ZipFile(services) as source, zipfile.ZipFile(unaligned, "w") as jar:
        for entry in entries:
            if entry.filename not in dexes:
                jar.writestr(entry, source.read(entry))
        # Android maps the code of the system in place, which needs it uncompressed.
        for dex in sorted(split.glob("*.dex")):
            jar.write(dex, dex.name, zipfile.ZIP_STORED)
    run(build_tools / "zipalign", "-f", "-p", 4, unaligned, services)
    for name in SERVICES_COMPILED:
        for path in (framework / name, framework / f"{name}.fsv_meta"):
            path.unlink()
    (framework / "services.jar.fsv_meta").unlink()
    add_files(system, {"system/etc/microg.xml": SERVICES / "microg.xml"})


def customize(partitions, gpu_driver, build_tools, debug, work):
    system, system_ext, product, vendor, odm = (
        unpack(partitions, name, work) for name in ("system", "system_ext", "product", "vendor", "odm")
    )
    change_package_manager(system, build_tools, work)
    # The ARM translator shows it to ARM apps as /proc/cpuinfo, empty otherwise: the games made with Unity
    # then see no processor and never end loading. It lists as many as the engine gives at most.
    add_files(system, {"system/etc/berberis/cpuinfo.arm64.txt": HERE / "cpuinfo.arm64.txt"})
    remove(vendor, REMOVED_FROM_VENDOR)
    remove(system_ext, REMOVED_FROM_SYSTEM_EXT)
    remove(product, REMOVED_FROM_PRODUCT)
    framework = system / "system/framework/framework-res.apk"
    overlay_settings = work / "overlays.xml"
    overlay_settings.write_text(SWITCHED_OVERLAY_SETTINGS)
    added_to_odm = {
        "overlay/config/config.xml": overlay_settings,
        **{
            f"overlay/Vertolis-{name}.apk": build_overlay(build_tools, framework, name, work)
            for name in SWITCHED_OVERLAYS
        },
        "etc/build_vertolis_arm.prop": HERE / "arm.prop",
    }
    added = {
        **gpu_driver,
        **{
            f"overlay/Vertolis-{name}.apk": build_overlay(build_tools, framework, name, work)
            for name in OVERLAYS
        },
        "app/VertolisAgent/VertolisAgent.apk": sign(build_tools, AGENT_APK, work / "VertolisAgent.apk"),
        "app/VertolisServer/VertolisServer.apk": sign(build_tools, SERVER_APK, work / "VertolisServer.apk"),
        f"etc/{ARM_DISKS}": write_arm_disks(vendor / "etc" / DISKS, work),
        ENGINE_KEYS: write_keys(system / GENERIC_KEYS, work / "keyboard.kl"),
        "etc/init/vertolis-hosts.rc": HERE / "hosts.rc",
        "etc/vertolis-hosts.sh": HERE / "hosts.sh",
    }
    add_files(vendor, added)
    add_files(odm, added_to_odm)
    add_files(product, {WALLPAPER: HERE / "wallpaper.webp"})
    properties, count = re.subn(
        ADB_PORT_PROPERTY, ADB_ADDRESS_PROPERTY, (product / "etc/build.prop").read_text(), flags=re.M
    )
    if count != 1:
        sys.exit("the port of adb was not found, the base image changed")
    properties = re.sub(r"^(ro\.product\.product\.(?:manufacturer|model))=.*$", r"\1=Vertolis", properties, flags=re.M)
    properties += f"ro.config.wallpaper=/product/{WALLPAPER}\n"
    if not debug:
        properties += PRODUCT_PROPERTIES
        forbid(system, SUPERUSER, SUPERUSER_MODE)
    (product / "etc/build.prop").write_text(properties)
    refuse_arm_apps(vendor / "build.prop", odm / "etc/build.prop")
    (vendor / ARM_MOUNT_POINT).mkdir(mode=0o755)
    with open(odm / "etc/build.prop", "a") as properties:
        properties.write(ARM_PROPERTIES)
    mark_as_new_build(vendor / "build.prop", added | added_to_odm)
    with open(vendor / "build.prop", "a") as properties:
        # Keeps the network card under the name that Android's Ethernet service looks for.
        properties.write("ro.vendor.disable_rename_eth0=1\n")
    with open(vendor / "etc/selinux/vendor_sepolicy.cil", "a") as policy:
        policy.write(AGENT_POLICY)
    # Android would keep using this copy, which lacks the rule above. It now compiles its own.
    (odm / "etc/selinux/precompiled_sepolicy").unlink()

    contexts = work / "file_contexts"
    contexts.write_text(
        (system / "system/etc/selinux/plat_file_contexts").read_text()
        + (system_ext / "etc/selinux/system_ext_file_contexts").read_text()
        + (product / "etc/selinux/product_file_contexts").read_text()
        + (vendor / "etc/selinux/vendor_file_contexts").read_text()
        + (odm / "etc/selinux/odm_file_contexts").read_text()
        + "".join(f"/vendor/{re.escape(name)} {GPU_DRIVER_LABEL}\n" for name in gpu_driver)
    )
    repack(partitions, "system", system, contexts)
    repack(partitions, "system_ext", system_ext, contexts)
    repack(partitions, "product", product, contexts)
    repack(partitions, "vendor", vendor, contexts)
    repack(partitions, "odm", odm, contexts)


def disable_verification(vbmeta):
    """Lets Android accept the changed vendor partition. Must go once images are signed."""
    with open(vbmeta, "r+b") as image:
        image.seek(VBMETA_FLAGS_OFFSET)
        image.write(struct.pack(">I", VBMETA_VERIFICATION_DISABLED))


def partition_table(partitions):
    """Returns the primary GPT, the backup GPT, the disk size and the offset of each partition.

    Partitions are (name, size).
    """
    entries, plan, sector = b"", [], 2048
    for name, size in partitions:
        count = -(-size // MIB) * (MIB // SECTOR)
        entries += LINUX_DATA.bytes_le + uuid.uuid4().bytes_le
        entries += struct.pack("<QQQ", sector, sector + count - 1, 0)
        entries += name.encode("utf-16-le").ljust(72, b"\0")
        plan.append(sector * SECTOR)
        sector += count
    total = sector + 2048
    entries = entries.ljust(128 * 128, b"\0")
    disk_id = uuid.uuid4().bytes_le

    def header(current, backup, table):
        data = struct.pack("<8sIIIIQQQQ16sQIII", b"EFI PART", 0x10000, 92, 0, 0, current, backup, 34,
                           total - 34, disk_id, table, 128, 128, zlib.crc32(entries))
        return data[:16] + struct.pack("<I", zlib.crc32(data)) + data[20:]

    protective = struct.pack("<B3sB3sII", 0, b"\0\2\0", 0xEE, b"\xff" * 3, 1, min(total - 1, 0xFFFFFFFF))
    boot_sector = (b"\0" * 446 + protective).ljust(510, b"\0") + b"\x55\xaa"
    primary = boot_sector + header(1, total - 1, 2).ljust(SECTOR, b"\0") + entries
    backup = entries + header(total - 1, 1, total - 33).ljust(SECTOR, b"\0")
    return primary, backup, total * SECTOR, plan


def write_system_disk(path, images, super_image):
    sources = [(f"{name}_{slot}", images / f"{name}.img") for slot in "ab" for name in SLOT_IMAGES]
    sources.append(("super", super_image))
    primary, backup, size, offsets = partition_table([(name, image.stat().st_size) for name, image in sources])
    with open(path, "wb") as disk:
        disk.truncate(size)
        disk.write(primary)
        for (_, source), offset in zip(sources, offsets):
            with open(source, "rb") as image:
                while block := image.read(MIB):
                    if block.count(0) != len(block):
                        disk.seek(offset)
                        disk.write(block)
                    offset += len(block)
        disk.seek(size - len(backup))
        disk.write(backup)


def write_data_disk_header(path, gibibytes):
    """Saves the table only. The disk itself starts empty and Android formats it."""
    partitions = [("misc", MIB), ("frp", MIB), ("metadata", 64 * MIB), ("userdata", gibibytes << 30)]
    path.write_bytes(partition_table(partitions)[0])


def vbmeta_properties(images, tools):
    size = 0
    for name in VBMETA_IMAGES:
        with open(images / f"{name}.img", "rb") as image:
            header = image.read(VBMETA_HEADER_SIZE)
        size += VBMETA_HEADER_SIZE + sum(struct.unpack_from(">QQ", header, 12))
    digest = run(sys.executable, tools / "avbtool.py", "calculate_vbmeta_digest", "--image", images / "vbmeta.img")
    return {"vbmeta.size": size, "vbmeta.digest": digest.strip()}


def add_root(init_boot, kernelsu, work):
    """Returns a copy of the image that loads KernelSU before the rest of Android."""
    tool = work / KERNELSU_TOOL
    shutil.copyfile(kernelsu[KERNELSU_TOOL], tool)
    tool.chmod(0o755)
    run(tool, "boot-patch", "--boot", init_boot, "--init", kernelsu[KERNELSU_INIT],
        "--module", kernelsu[KERNELSU_MODULE], "--out", work, "--out-name", "init_boot_root.img")
    return work / "init_boot_root.img"


def write_boot_files(images, tools, kernelsu, boot_config, work, output):
    sources = {name: images / f"{name}.img" for name in ("boot", "init_boot", "vendor_boot")}
    sources["init_boot_root"] = add_root(sources["init_boot"], kernelsu, work)
    for name, image in sources.items():
        run(sys.executable, tools / "unpack_bootimg.py", "--boot_img", image, "--out", work / name)
    shutil.copyfile(work / "boot/kernel", output / "kernel")
    write_ramdisk(work, "init_boot", boot_config, output / "initrd.img")
    write_ramdisk(work, "init_boot_root", boot_config | ROOT_BOOT_CONFIG, output / "initrd-root.img")
    shutil.copyfile(kernelsu[KERNELSU_APP], output / "kernelsu.apk")
    shutil.copyfile(HERE / "arm.recipe", output / "arm.recipe")


def pack_arm_disks(work):
    """Returns a small ramdisk with the other table of disks, which Android reads before its partitions."""
    tree = work / "arm-ramdisk"
    directory = tree / "first_stage_ramdisk/system/etc"
    directory.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(work / ARM_DISKS, directory / ARM_DISKS)
    names = "\n".join(str(path.relative_to(tree)) for path in sorted(tree.rglob("*")))
    packed = subprocess.run(["cpio", "-o", "-H", "newc", "--owner=0:0", "--quiet"],
                            cwd=tree, input=names.encode(), capture_output=True, check=True)
    return packed.stdout


def write_ramdisk(work, init_boot, boot_config, target):
    # Only the first of several ramdisks may be uncompressed.
    ramdisk = (
        pack_arm_disks(work)
        + (work / "vendor_boot/vendor_ramdisk00").read_bytes()
        + (work / init_boot / "ramdisk").read_bytes()
    )
    lines = [(work / "vendor_boot/bootconfig").read_text().strip()]
    for key, value in boot_config.items():
        values = value if isinstance(value, (list, tuple)) else [value]
        lines.append(f"androidboot.{key}=" + ",".join(f'"{item}"' for item in values))
    config = "\n".join(lines).encode() + b"\n\0"
    config += b"\0" * (-(len(ramdisk) + len(config)) % 4)
    trailer = struct.pack("<II", len(config), sum(config) & 0xFFFFFFFF) + b"#BOOTCONFIG\n"
    target.write_bytes(ramdisk + config + trailer)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--output", type=Path, default=HERE / "out")
    parser.add_argument("--build-tools", type=Path, required=True, help="Android SDK build-tools/<version> directory")
    parser.add_argument("--data-size", type=int, default=128, help="space offered to apps in GiB, used as it fills")
    parser.add_argument("--disk-addresses", nargs=2, default=("00:01.0", "00:02.0"), metavar=("SYSTEM", "DATA"),
                        help="PCI addresses of the disks in the virtual machine")
    parser.add_argument("--debug", action="store_true", help="open a root console on hvc1, never for users")
    options = parser.parse_args()
    if not AGENT_APK.exists():
        sys.exit("build the agent first: cd agent && ./gradlew assembleRelease")
    if os.geteuid() != 0:
        sys.exit("run as root, file owners would be lost otherwise")

    CACHE.mkdir(exist_ok=True)
    device_images = download(DEVICE_IMAGES, lambda: android_build_url(DEVICE_IMAGES))
    host_tools = download(HOST_TOOLS, lambda: android_build_url(HOST_TOOLS))
    emulator = download(EMULATOR_IMAGE, lambda: EMULATOR_URL)
    kernelsu = {
        name: download(name, lambda: f"{KERNELSU_URL}/{name}")
        for name in (KERNELSU_APP, KERNELSU_TOOL, KERNELSU_INIT, KERNELSU_MODULE)
    }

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
    customize(partitions, extract_gpu_driver(emulator, work), options.build_tools, options.debug, work)
    partitions.pack(work / "super.raw")
    disable_verification(images / "vbmeta.img")

    print("writing the disks")
    write_system_disk(output / "system.img", images, work / "super.raw")
    write_data_disk_header(output / "data.gpt", options.data_size)

    boot_config = BOOT_CONFIG | vbmeta_properties(images, tools)
    boot_config["boot_devices"] = [f"pci0000:00/0000:{address}" for address in options.disk_addresses]
    boot_config["serialconsole"] = "0"
    if options.debug:
        boot_config |= {"console": "hvc1", "serialconsole": "1"}
    write_boot_files(images, tools, kernelsu, boot_config, work, output)
    shutil.rmtree(work)
    print(f"done: {output}")


if __name__ == "__main__":
    main()

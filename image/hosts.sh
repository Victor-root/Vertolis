# Gives the hosts file of Android a copy that the apps with root access may change, as a "systemless
# hosts" module of a root manager does: the system partition cannot be written. Ad blockers find the
# copy in the module and write it, the other apps read it in place of the original.
module=/data/adb/modules/vertolis_hosts
hosts=$module/system/etc/hosts
if [ ! -f "$hosts" ]; then
    mkdir -p "$module/system/etc"
    cp /system/etc/hosts "$hosts"
    cat > "$module/module.prop" <<PROPERTIES
id=vertolis_hosts
name=Systemless hosts
version=1
versionCode=1
author=Vertolis
description=Lets the apps with root access change the hosts file without touching the system partition.
PROPERTIES
    # Vertolis mounts it itself, before any root manager.
    touch "$module/skip_mount"
fi
if [ -e "$module/disable" ] || [ -e "$module/remove" ]; then
    exit 0
fi
chown 0:0 "$hosts"
chmod 644 "$hosts"
chcon u:object_r:system_file:s0 "$hosts"
mount -o bind "$hosts" /system/etc/hosts
